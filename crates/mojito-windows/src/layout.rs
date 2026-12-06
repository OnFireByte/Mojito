//! Hint glyphs for physical positions. "Follow current layout" uses the
//! foreground HKL; a built-in Colemak-DH table covers firmware/remapper users.

use std::ptr;
use std::sync::Mutex;

use mojito_core::PhysicalKey;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, HKL, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::keymap;

pub const COLEMAK_DH: &str = "colemak-dh";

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
    if selected.as_deref() == Some(COLEMAK_DH) {
        return colemak(key).or_else(|| fallback(key));
    }
    let hkl = selected
        .as_deref()
        .and_then(parse_hkl)
        .filter(|hkl| !hkl.is_null())
        .unwrap_or_else(current_hkl);
    (!hkl.is_null())
        .then(|| layout_char(key, hkl))
        .flatten()
        .or_else(|| fallback(key))
}

fn fallback(key: PhysicalKey) -> Option<char> {
    Some(mojito_core::key::glyph(key))
}

fn current_hkl() -> HKL {
    sys! {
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
    let id = id.trim();
    let digits = id
        .strip_prefix("0x")
        .or_else(|| id.strip_prefix("0X"))
        .unwrap_or(id);
    usize::from_str_radix(digits, 16)
        .ok()
        .map(|value| value as HKL)
}

fn layout_char(key: PhysicalKey, hkl: HKL) -> Option<char> {
    let win_key = keymap::win_key(key)?;
    let vk = if win_key.scan_inject {
        sys! { MapVirtualKeyExW(win_key.scan as u32, MAPVK_VSC_TO_VK_EX, hkl) }
    } else {
        win_key.vk as u32
    };
    if vk == 0 {
        return None;
    }
    let value = sys! { MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl) };
    if value == 0 || value & 0x8000_0000 != 0 {
        return None;
    }
    let ch = char::from_u32(value & 0xFFFF)?;
    Some(ch.to_uppercase().next().unwrap_or(ch))
}

// QWERTY position -> Colemak-DH letter. Unlisted positions fall back to QWERTY.
const COLEMAK: &[(u16, char)] = &[
    (0x00, 'A'),
    (0x01, 'R'),
    (0x02, 'S'),
    (0x03, 'T'),
    (0x04, 'M'),
    (0x05, 'G'),
    (0x06, 'Z'),
    (0x07, 'X'),
    (0x08, 'C'),
    (0x09, 'D'),
    (0x0B, 'V'),
    (0x0C, 'Q'),
    (0x0D, 'W'),
    (0x0E, 'F'),
    (0x0F, 'P'),
    (0x10, 'J'),
    (0x11, 'B'),
    (0x1F, 'Y'),
    (0x20, 'L'),
    (0x22, 'U'),
    (0x23, ';'),
    (0x25, 'I'),
    (0x26, 'N'),
    (0x28, 'E'),
    (0x29, 'O'),
    (0x2B, ','),
    (0x2C, '/'),
    (0x2D, 'K'),
    (0x2E, 'H'),
    (0x2F, '.'),
];

fn colemak(key: PhysicalKey) -> Option<char> {
    COLEMAK
        .iter()
        .find(|(code, _)| *code == key.0)
        .map(|(_, ch)| *ch)
}

pub fn installed() -> Vec<LayoutInfo> {
    vec![LayoutInfo {
        id: COLEMAK_DH.into(),
        name: "Colemak-DH".into(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colemak_dh_places_the_moved_letters() {
        assert_eq!(colemak(PhysicalKey(0x09)), Some('D')); // V position
        assert_eq!(colemak(PhysicalKey(0x2E)), Some('H')); // M position
        assert_eq!(colemak(PhysicalKey(0x04)), Some('M')); // H position
        assert_eq!(colemak(PhysicalKey(0x11)), Some('B')); // T position
        assert_eq!(colemak(PhysicalKey(0x2D)), Some('K')); // N position
        assert_eq!(colemak(PhysicalKey(0x29)), Some('O')); // ; position
    }

    #[test]
    fn choosing_colemak_changes_the_reported_glyph() {
        set_display_layout(Some(COLEMAK_DH.into()));
        assert_eq!(glyph(PhysicalKey(0x09)), Some('D'));
        set_display_layout(None);
    }

    #[test]
    fn mac_input_source_ids_fall_back_instead_of_parsing() {
        assert_eq!(parse_hkl("com.apple.keylayout.US"), None);
        assert_eq!(
            parse_hkl("4090409").map(|hkl| hkl as usize),
            Some(0x0409_0409)
        );
    }
}
