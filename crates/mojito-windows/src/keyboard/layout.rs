//! Display glyphs for trigger badges and switcher hints.
//!
//! Shortcuts are physical positions, so a hint glyph must be the character the
//! user's layout puts on that position, not the QWERTY letter. Windows exposes
//! that through `MapVirtualKeyExW` with the active HKL, and the settings picker
//! can pin a specific installed layout. A built-in Colemak-DH table covers the
//! common case where the layout is implemented by firmware or a remapper and
//! Windows itself still reports US QWERTY.

use std::ptr;
use std::sync::Mutex;

use mojito_core::PhysicalKey;
use windows_sys::Win32::Globalization::{GetLocaleInfoW, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayout, GetKeyboardLayoutList, GetKeyboardLayoutNameW, HKL,
    MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, KL_NAMELENGTH,
};

use crate::keyboard::keymap;

/// Built-in hint layout: the recommended Colemak-DH letter map on a matrix or
/// standard board. Only letters and the semicolon position differ from QWERTY
/// in a way the label pool can see.
pub const COLEMAK_DH_ID: &str = "colemak-dh";

#[derive(Clone, Debug)]
pub struct LayoutInfo {
    pub id: String,
    pub name: String,
}

static DISPLAY: Mutex<Option<String>> = Mutex::new(None);

pub fn snapshot() {}

pub fn set_display_layout(id: Option<String>) {
    *DISPLAY.lock().unwrap_or_else(|e| e.into_inner()) = id;
}

pub fn glyph(key: PhysicalKey) -> Option<char> {
    let selected = DISPLAY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if selected.as_deref() == Some(COLEMAK_DH_ID) {
        return colemak_dh(key).or_else(|| fallback(key));
    }
    let hkl = selected
        .as_deref()
        .and_then(parse_hkl)
        .filter(|hkl| !hkl.is_null())
        .unwrap_or_else(current_hkl);
    if !hkl.is_null()
        && let Some(ch) = layout_char(key, hkl)
    {
        return Some(ch);
    }
    fallback(key)
}

fn fallback(key: PhysicalKey) -> Option<char> {
    Some(mojito_core::key::glyph(key))
}

fn current_hkl() -> HKL {
    // SAFETY: ordinary window/thread queries; null foreground means "use the
    // calling thread's layout".
    unsafe {
        let foreground = GetForegroundWindow();
        let thread = if foreground.is_null() {
            0
        } else {
            GetWindowThreadProcessId(foreground, ptr::null_mut())
        };
        GetKeyboardLayout(thread)
    }
}

fn parse_hkl(id: &str) -> Option<HKL> {
    let digits = id
        .trim()
        .strip_prefix("0x")
        .or_else(|| id.trim().strip_prefix("0X"))
        .unwrap_or(id.trim());
    usize::from_str_radix(digits, 16)
        .ok()
        .map(|value| value as HKL)
}

/// The character a physical position produces under `hkl`, without modifiers.
fn layout_char(key: PhysicalKey, hkl: HKL) -> Option<char> {
    let win = keymap::win_key(key)?;
    let vk = if win.scan_inject {
        // SAFETY: pure translation table lookup for a live layout handle.
        let derived = unsafe { MapVirtualKeyExW(win.scan as u32, MAPVK_VSC_TO_VK_EX, hkl) };
        if derived == 0 {
            return None;
        }
        derived
    } else {
        win.vk as u32
    };
    // SAFETY: as above; VK_TO_CHAR returns the unshifted character in the low
    // word and sets bit 31 for dead keys.
    let value = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl) };
    if value == 0 || value & 0x8000_0000 != 0 {
        return None;
    }
    let code = value & 0xFFFF;
    let ch = char::from_u32(code)?;
    Some(ch.to_uppercase().next().unwrap_or(ch))
}

/// Installed layouts for the settings picker, plus the built-in Colemak-DH
/// table. Names include the KLID so two variants of one language stay
/// distinguishable.
pub fn installed() -> Vec<LayoutInfo> {
    let mut layouts = vec![LayoutInfo {
        id: COLEMAK_DH_ID.into(),
        name: "Colemak-DH".into(),
    }];
    let handles = layout_list();
    // Switching the calling thread's layout briefly is the only public way to
    // ask an HKL for its KLID string. Restore the original immediately.
    // SAFETY: every handle comes from the system list, and the original layout
    // is restored before returning.
    unsafe {
        let previous = GetKeyboardLayout(0);
        for hkl in handles {
            ActivateKeyboardLayout(hkl, 0);
            let mut klid = [0u16; KL_NAMELENGTH as usize];
            let klid = if GetKeyboardLayoutNameW(klid.as_mut_ptr()) != 0 {
                crate::util::from_wide(&klid)
            } else {
                String::new()
            };
            let lang = (hkl as usize & 0xFFFF) as u32;
            let mut name = [0u16; 128];
            let len = GetLocaleInfoW(
                lang,
                LOCALE_SLOCALIZEDDISPLAYNAME,
                name.as_mut_ptr(),
                name.len() as i32,
            );
            let locale = if len > 0 {
                crate::util::from_wide(&name[..len as usize - 1])
            } else {
                format!("Keyboard {:#x}", hkl as usize)
            };
            let name = if klid.is_empty() {
                locale
            } else {
                format!("{locale} ({klid})")
            };
            layouts.push(LayoutInfo {
                id: format!("{:#x}", hkl as usize),
                name,
            });
        }
        ActivateKeyboardLayout(previous, 0);
    }
    layouts
}

fn layout_list() -> Vec<HKL> {
    // SAFETY: a null list asks for the count; the second call fills a buffer of
    // exactly that size.
    unsafe {
        let count = GetKeyboardLayoutList(0, ptr::null_mut());
        if count <= 0 {
            return Vec::new();
        }
        let mut list = vec![ptr::null_mut(); count as usize];
        let written = GetKeyboardLayoutList(count, list.as_mut_ptr());
        list.truncate(written.max(0) as usize);
        list
    }
}

fn colemak_dh(key: PhysicalKey) -> Option<char> {
    let ch = match key.0 {
        0x00 => 'a',
        0x01 => 'r',
        0x02 => 's',
        0x03 => 't',
        0x04 => 'm',
        0x05 => 'g',
        0x06 => 'z',
        0x07 => 'x',
        0x08 => 'c',
        0x09 => 'd',
        0x0B => 'v',
        0x0C => 'q',
        0x0D => 'w',
        0x0E => 'f',
        0x0F => 'p',
        0x10 => 'j',
        0x11 => 'b',
        0x1F => 'y',
        0x20 => 'l',
        0x22 => 'u',
        0x23 => ';',
        0x25 => 'i',
        0x26 => 'n',
        0x28 => 'e',
        0x29 => 'o',
        0x2D => 'k',
        0x2E => 'h',
        0x2B => ',',
        0x2C => '/',
        0x2F => '.',
        _ => return None,
    };
    Some(ch.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colemak_dh_places_the_moved_letters() {
        // Physical QWERTY positions from the core glyph table.
        assert_eq!(colemak_dh(PhysicalKey(0x09)), Some('D')); // V position
        assert_eq!(colemak_dh(PhysicalKey(0x2E)), Some('H')); // M position
        assert_eq!(colemak_dh(PhysicalKey(0x04)), Some('M')); // H position
        assert_eq!(colemak_dh(PhysicalKey(0x05)), Some('G')); // G position
        assert_eq!(colemak_dh(PhysicalKey(0x11)), Some('B')); // T position
        assert_eq!(colemak_dh(PhysicalKey(0x29)), Some('O')); // ; position
    }

    #[test]
    fn parse_hkl_accepts_prefixed_and_bare_hex() {
        assert_eq!(parse_hkl("0x4090409"), Some(0x0409_0409 as HKL));
        assert_eq!(parse_hkl("4090409"), Some(0x0409_0409 as HKL));
        assert_eq!(parse_hkl("com.apple.keylayout.US"), None);
    }
}
