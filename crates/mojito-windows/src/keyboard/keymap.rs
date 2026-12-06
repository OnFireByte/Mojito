//! Windows key identity.
//!
//! The engine's canonical numbering is Apple virtual keycodes (see
//! `mojito_core::key`), because physical position is what the shortcut model
//! is built on and saved configs must survive a platform move. A low-level
//! hook delivers a virtual-key code plus the hardware scan code; the scan
//! code is the layout-independent physical position, so printable keys are
//! translated through it and never through the character the layout would
//! produce. Special keys come from their well-known virtual-key codes.

use mojito_core::PhysicalKey;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

use mojito_core::ModifierFlags;

use crate::keyboard::caps::META_KEY;

/// A key that can be injected with `SendInput`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinKey {
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
    /// Use the scan code (physical position) instead of the virtual key.
    pub scan_inject: bool,
}

pub fn is_modifier(vk: u16) -> bool {
    matches!(
        vk,
        VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
            | VK_LWIN
            | VK_RWIN
            | VK_SHIFT
            | VK_CONTROL
            | VK_MENU
    )
}

/// The engine flag a modifier key controls. Alt maps to the engine's CMD
/// (the system-chord modifier) so Alt+Tab can be taken over and Alt+letter
/// passes through; AltGr maps to OPT. Windows maps to CMD too, so Win+key
/// chords pass during a Caps hold and Win+Tab opens the switcher.
pub fn modifier_flag(vk: u16, extended: bool) -> Option<ModifierFlags> {
    Some(match vk {
        VK_LSHIFT | VK_RSHIFT | VK_SHIFT => ModifierFlags::SHIFT,
        VK_LCONTROL | VK_RCONTROL | VK_CONTROL => ModifierFlags::CTRL,
        VK_LMENU | VK_MENU => ModifierFlags::CMD,
        VK_RMENU if extended => ModifierFlags::OPT,
        VK_RMENU => ModifierFlags::CMD,
        VK_LWIN | VK_RWIN => ModifierFlags::CMD,
        _ => return None,
    })
}

/// The physical key for a hardware event, or None for keys the engine has no
/// position for (media keys, IME toggles, unknown function keys).
pub fn physical(vk: u16, scan: u16, extended: bool) -> Option<PhysicalKey> {
    if vk == VK_CAPITAL {
        return Some(META_KEY);
    }
    special(vk, extended).or_else(|| printable(scan))
}

fn special(vk: u16, extended: bool) -> Option<PhysicalKey> {
    let code = match vk {
        0x1B => 0x35, // VK_ESCAPE
        0x0D => {
            if extended {
                0x4C // numpad enter
            } else {
                0x24
            }
        }
        0x08 => 0x33, // VK_BACK
        0x09 => 0x30, // VK_TAB
        0x20 => 0x31, // VK_SPACE
        0x25 => 0x7B, // VK_LEFT
        0x27 => 0x7C, // VK_RIGHT
        0x28 => 0x7D, // VK_DOWN
        0x26 => 0x7E, // VK_UP
        0x24 => 0x73, // VK_HOME
        0x23 => 0x77, // VK_END
        0x21 => 0x74, // VK_PRIOR
        0x22 => 0x79, // VK_NEXT
        0x2D => 0x72, // VK_INSERT -> kVK_Help
        0x2E => 0x75, // VK_DELETE
        0x6A => 0x43, // VK_MULTIPLY
        0x6B => 0x45, // VK_ADD
        0x6D => 0x4E, // VK_SUBTRACT
        0x6E => 0x41, // VK_DECIMAL
        0x6F => 0x4B, // VK_DIVIDE
        0x60 => 0x52, // VK_NUMPAD0
        0x61 => 0x53,
        0x62 => 0x54,
        0x63 => 0x55,
        0x64 => 0x56,
        0x65 => 0x57,
        0x66 => 0x58,
        0x67 => 0x59,
        0x68 => 0x5B,
        0x69 => 0x5C,
        // Function keys, in Apple's numbering.
        0x70 => 0x7A, // F1
        0x71 => 0x78, // F2
        0x72 => 0x63, // F3
        0x73 => 0x76, // F4
        0x74 => 0x60, // F5
        0x75 => 0x61, // F6
        0x76 => 0x62, // F7
        0x77 => 0x64, // F8
        0x78 => 0x65, // F9
        0x79 => 0x6D, // F10
        0x7A => 0x67, // F11
        0x7B => 0x6F, // F12
        0x7C => 0x69, // F13
        0x7D => 0x6B, // F14
        0x7E => 0x71, // F15
        0x7F => 0x6A, // F16
        0x80 => 0x40, // F17
        0x81 => 0x4F, // F18 (also the canonical META position)
        0x82 => 0x50, // F19
        0x83 => 0x5A, // F20
        0x84 => 0x6F, // F21 (no distinct Apple position; near F12)
        0x85 => 0x6F,
        0x86 => 0x6F,
        0x87 => 0x6F,
        _ => return None,
    };
    Some(PhysicalKey(code))
}

/// Scan-code set 1 positions, independent of layout and of the character a
/// key would type. Only positions an engine table or label may use.
fn printable(scan: u16) -> Option<PhysicalKey> {
    let code = match scan {
        0x02 => 0x12, // 1
        0x03 => 0x13, // 2
        0x04 => 0x14, // 3
        0x05 => 0x15, // 4
        0x06 => 0x17, // 5
        0x07 => 0x16, // 6
        0x08 => 0x1A, // 7
        0x09 => 0x1C, // 8
        0x0A => 0x19, // 9
        0x0B => 0x1D, // 0
        0x0C => 0x1B, // -
        0x0D => 0x18, // =
        0x10 => 0x0C, // Q
        0x11 => 0x0D, // W
        0x12 => 0x0E, // E
        0x13 => 0x0F, // R
        0x14 => 0x11, // T
        0x15 => 0x10, // Y
        0x16 => 0x20, // U
        0x17 => 0x22, // I
        0x18 => 0x1F, // O
        0x19 => 0x23, // P
        0x1A => 0x21, // [
        0x1B => 0x1E, // ]
        0x1E => 0x00, // A
        0x1F => 0x01, // S
        0x20 => 0x02, // D
        0x21 => 0x03, // F
        0x22 => 0x05, // G
        0x23 => 0x04, // H
        0x24 => 0x26, // J
        0x25 => 0x28, // K
        0x26 => 0x25, // L
        0x27 => 0x29, // ;
        0x28 => 0x27, // '
        0x29 => 0x32, // `
        0x2B => 0x2A, // backslash
        0x2C => 0x06, // Z
        0x2D => 0x07, // X
        0x2E => 0x08, // C
        0x2F => 0x09, // V
        0x30 => 0x0B, // B
        0x31 => 0x2D, // N
        0x32 => 0x2E, // M
        0x33 => 0x2B, // ,
        0x34 => 0x2F, // .
        0x35 => 0x2C, // /
        0x39 => 0x31, // space
        _ => return None,
    };
    Some(PhysicalKey(code))
}

/// The injection shape of an engine key. Printable positions inject by scan
/// code so the user's layout does not change the physical key reached.
pub fn win_key(key: PhysicalKey) -> Option<WinKey> {
    let scan = scan_of(key);
    let special = special_key(key);
    match (scan, special) {
        (Some(scan), _) => Some(WinKey {
            vk: 0,
            scan,
            extended: false,
            scan_inject: true,
        }),
        (None, Some((vk, extended))) => Some(WinKey {
            vk,
            scan: 0,
            extended,
            scan_inject: false,
        }),
        (None, None) => None,
    }
}

fn scan_of(key: PhysicalKey) -> Option<u16> {
    Some(match key.0 {
        0x00 => 0x1E,
        0x01 => 0x1F,
        0x02 => 0x20,
        0x03 => 0x21,
        0x04 => 0x23,
        0x05 => 0x22,
        0x06 => 0x2C,
        0x07 => 0x2D,
        0x08 => 0x2E,
        0x09 => 0x2F,
        0x0B => 0x30,
        0x0C => 0x10,
        0x0D => 0x11,
        0x0E => 0x12,
        0x0F => 0x13,
        0x10 => 0x15,
        0x11 => 0x14,
        0x12 => 0x02,
        0x13 => 0x03,
        0x14 => 0x04,
        0x15 => 0x05,
        0x16 => 0x07,
        0x17 => 0x06,
        0x18 => 0x0D,
        0x19 => 0x0A,
        0x1A => 0x08,
        0x1B => 0x0C,
        0x1C => 0x09,
        0x1D => 0x0B,
        0x1E => 0x1B,
        0x1F => 0x18,
        0x20 => 0x16,
        0x21 => 0x1A,
        0x22 => 0x17,
        0x23 => 0x19,
        0x24 => 0x1C,
        0x25 => 0x26,
        0x26 => 0x24,
        0x27 => 0x28,
        0x28 => 0x25,
        0x29 => 0x27,
        0x2A => 0x2B,
        0x2B => 0x33,
        0x2C => 0x35,
        0x2D => 0x31,
        0x2E => 0x32,
        0x2F => 0x34,
        0x30 => 0x0F,
        0x31 => 0x39,
        0x32 => 0x29,
        0x33 => 0x0E,
        _ => return None,
    })
}

fn special_key(key: PhysicalKey) -> Option<(u16, bool)> {
    Some(match key.0 {
        0x35 => (0x1B, false), // Escape
        0x24 => (0x0D, false), // Return
        0x4C => (0x0D, true),  // numpad Enter
        0x7B => (0x25, true),  // Left
        0x7C => (0x27, true),  // Right
        0x7D => (0x28, true),  // Down
        0x7E => (0x26, true),  // Up
        0x73 => (0x24, true),  // Home
        0x77 => (0x23, true),  // End
        0x74 => (0x21, true),  // Page Up
        0x79 => (0x22, true),  // Page Down
        0x75 => (0x2E, true),  // Forward Delete
        0x72 => (0x2D, true),  // Insert/Help
        0x52 => (0x60, false), // numpad 0
        0x53 => (0x61, false),
        0x54 => (0x62, false),
        0x55 => (0x63, false),
        0x56 => (0x64, false),
        0x57 => (0x65, false),
        0x58 => (0x66, false),
        0x59 => (0x67, false),
        0x5B => (0x68, false),
        0x5C => (0x69, false),
        0x41 => (0x6E, false), // numpad decimal
        0x43 => (0x6A, false), // numpad multiply
        0x45 => (0x6B, false), // numpad add
        0x4B => (0x6F, false), // numpad divide
        0x4E => (0x6D, false), // numpad subtract
        0x7A => (0x70, false), // F1
        0x78 => (0x71, false),
        0x63 => (0x72, false),
        0x76 => (0x73, false),
        0x60 => (0x74, false),
        0x61 => (0x75, false),
        0x62 => (0x76, false),
        0x64 => (0x77, false),
        0x65 => (0x78, false),
        0x6D => (0x79, false),
        0x67 => (0x7A, false),
        0x6F => (0x7B, false),
        0x69 => (0x7C, false), // F13
        0x6B => (0x7D, false),
        0x71 => (0x7E, false),
        0x6A => (0x7F, false),
        0x40 => (0x80, false),
        0x4F => (0x81, false),
        0x50 => (0x82, false),
        0x5A => (0x83, false),
        _ => return None,
    })
}

impl WinKey {
    /// `KEYBDINPUT` fields for this key.
    pub fn input(self, down: bool) -> (u16, u16, u32) {
        let mut flags = 0;
        if self.scan_inject {
            flags |= KEYEVENTF_SCANCODE;
        }
        if self.extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        (self.vk, self.scan, flags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mojito_core::key::{ARROW_LEFT, ESC, RETURN, TAB};

    #[test]
    fn printable_positions_are_layout_independent_scan_codes() {
        assert_eq!(physical(0x41, 0x1E, false), Some(PhysicalKey(0x00))); // A
        assert_eq!(physical(0x48, 0x23, false), Some(PhysicalKey(0x04))); // H
        assert_eq!(physical(0x4A, 0x26, false), Some(PhysicalKey(0x25))); // L
        assert_eq!(physical(0x51, 0x10, false), Some(PhysicalKey(0x0C))); // Q
    }

    #[test]
    fn specials_use_their_virtual_keys() {
        assert_eq!(physical(0x1B, 0x01, false), Some(ESC));
        assert_eq!(physical(0x09, 0x0F, false), Some(TAB));
        assert_eq!(physical(0x25, 0x4B, true), Some(ARROW_LEFT));
        assert_eq!(physical(0x0D, 0x1C, false), Some(RETURN));
    }

    #[test]
    fn every_label_priority_key_round_trips() {
        for key in mojito_core::labels::LABEL_PRIORITY {
            let mapped = win_key(key).expect("label key has an injection shape");
            if mapped.scan_inject {
                let back = printable(mapped.scan).expect("scan maps back");
                assert_eq!(back, key);
            }
        }
    }

    #[test]
    fn modifiers_map_to_engine_flags() {
        assert_eq!(modifier_flag(VK_LSHIFT, false), Some(ModifierFlags::SHIFT));
        assert_eq!(modifier_flag(VK_LCONTROL, false), Some(ModifierFlags::CTRL));
        assert_eq!(modifier_flag(VK_LMENU, false), Some(ModifierFlags::CMD));
        assert_eq!(modifier_flag(VK_RMENU, true), Some(ModifierFlags::OPT));
        assert_eq!(modifier_flag(VK_LWIN, true), Some(ModifierFlags::CMD));
    }
}
