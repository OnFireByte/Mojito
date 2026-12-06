//! Windows key identity. Printable positions translate through the hardware
//! scan code, so shortcuts stay physical; special keys use their virtual key.

use mojito_core::{ModifierFlags, PhysicalKey};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const META: PhysicalKey = mojito_core::key::META;

// (scan code -> Apple virtual keycode). QWERTY positions, layout independent.
const PRINT: &[(u16, u16)] = &[
    (0x02, 0x12),
    (0x03, 0x13),
    (0x04, 0x14),
    (0x05, 0x15),
    (0x06, 0x17),
    (0x07, 0x16),
    (0x08, 0x1A),
    (0x09, 0x1C),
    (0x0A, 0x19),
    (0x0B, 0x1D),
    (0x0C, 0x1B),
    (0x0D, 0x18),
    (0x10, 0x0C),
    (0x11, 0x0D),
    (0x12, 0x0E),
    (0x13, 0x0F),
    (0x14, 0x11),
    (0x15, 0x10),
    (0x16, 0x20),
    (0x17, 0x22),
    (0x18, 0x1F),
    (0x19, 0x23),
    (0x1A, 0x21),
    (0x1B, 0x1E),
    (0x1E, 0x00),
    (0x1F, 0x01),
    (0x20, 0x02),
    (0x21, 0x03),
    (0x22, 0x05),
    (0x23, 0x04),
    (0x24, 0x26),
    (0x25, 0x28),
    (0x26, 0x25),
    (0x27, 0x29),
    (0x28, 0x27),
    (0x29, 0x32),
    (0x2B, 0x2A),
    (0x2C, 0x06),
    (0x2D, 0x07),
    (0x2E, 0x08),
    (0x2F, 0x09),
    (0x30, 0x0B),
    (0x31, 0x2D),
    (0x32, 0x2E),
    (0x33, 0x2B),
    (0x34, 0x2F),
    (0x35, 0x2C),
    (0x39, 0x31),
];

// (virtual key, Apple virtual keycode, extended).
const SPECIAL: &[(u16, u16, bool)] = &[
    (0x1B, 0x35, false),
    (0x0D, 0x24, false),
    (0x0D, 0x4C, true),
    (0x08, 0x33, false),
    (0x09, 0x30, false),
    (0x20, 0x31, false),
    (0x25, 0x7B, true),
    (0x27, 0x7C, true),
    (0x28, 0x7D, true),
    (0x26, 0x7E, true),
    (0x24, 0x73, true),
    (0x23, 0x77, true),
    (0x21, 0x74, true),
    (0x22, 0x79, true),
    (0x2D, 0x72, true),
    (0x2E, 0x75, true),
    (0x60, 0x52, false),
    (0x61, 0x53, false),
    (0x62, 0x54, false),
    (0x63, 0x55, false),
    (0x64, 0x56, false),
    (0x65, 0x57, false),
    (0x66, 0x58, false),
    (0x67, 0x59, false),
    (0x68, 0x5B, false),
    (0x69, 0x5C, false),
    (0x6A, 0x43, false),
    (0x6B, 0x45, false),
    (0x6D, 0x4E, false),
    (0x6E, 0x41, false),
    (0x6F, 0x4B, false),
    (0x70, 0x7A, false),
    (0x71, 0x78, false),
    (0x72, 0x63, false),
    (0x73, 0x76, false),
    (0x74, 0x60, false),
    (0x75, 0x61, false),
    (0x76, 0x62, false),
    (0x77, 0x64, false),
    (0x78, 0x65, false),
    (0x79, 0x6D, false),
    (0x7A, 0x67, false),
    (0x7B, 0x6F, false),
    (0x7C, 0x69, false),
    (0x7D, 0x6B, false),
    (0x7E, 0x71, false),
    (0x7F, 0x6A, false),
    (0x80, 0x40, false),
    (0x81, 0x4F, false),
    (0x82, 0x50, false),
    (0x83, 0x5A, false),
];

#[derive(Clone, Copy, Debug)]
pub struct WinKey {
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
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

pub fn physical(vk: u16, scan: u16, extended: bool) -> Option<PhysicalKey> {
    if vk == VK_CAPITAL {
        return Some(META);
    }
    if let Some((_, code, _)) = SPECIAL.iter().find(|(v, _, e)| *v == vk && *e == extended) {
        return Some(PhysicalKey(*code));
    }
    PRINT
        .iter()
        .find(|(s, _)| *s == scan)
        .map(|(_, code)| PhysicalKey(*code))
}

pub fn win_key(key: PhysicalKey) -> Option<WinKey> {
    if let Some((vk, _, extended)) = SPECIAL.iter().find(|(_, code, _)| *code == key.0) {
        return Some(WinKey {
            vk: *vk,
            scan: 0,
            extended: *extended,
            scan_inject: false,
        });
    }
    PRINT
        .iter()
        .find(|(_, code)| *code == key.0)
        .map(|(scan, _)| WinKey {
            vk: 0,
            scan: *scan,
            extended: false,
            scan_inject: true,
        })
}

impl WinKey {
    pub fn input(self, down: bool) -> (u16, u16, u32) {
        let mut flags = if self.scan_inject {
            KEYEVENTF_SCANCODE
        } else {
            0
        };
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
    use mojito_core::labels::LABEL_PRIORITY;

    #[test]
    fn printable_positions_use_hardware_scan_codes() {
        assert_eq!(physical(0x41, 0x1E, false), Some(PhysicalKey(0x00))); // A
        assert_eq!(physical(0x48, 0x23, false), Some(PhysicalKey(0x04))); // H
        assert_eq!(physical(0x51, 0x10, false), Some(PhysicalKey(0x0C))); // Q
        assert_eq!(physical(VK_CAPITAL, 0x3A, false), Some(META));
    }

    #[test]
    fn alt_takes_tab_and_altgr_does_not() {
        assert_eq!(modifier_flag(VK_LMENU, false), Some(ModifierFlags::CMD));
        assert_eq!(modifier_flag(VK_RMENU, true), Some(ModifierFlags::OPT));
        assert_eq!(modifier_flag(VK_LCONTROL, false), Some(ModifierFlags::CTRL));
        assert_eq!(modifier_flag(VK_LSHIFT, false), Some(ModifierFlags::SHIFT));
    }

    #[test]
    fn every_label_key_has_a_physical_injection() {
        for key in LABEL_PRIORITY {
            let mapped = win_key(key).expect("label key must be injectable");
            assert!(mapped.scan_inject, "label keys are printable positions");
            assert_eq!(physical(0, mapped.scan, false), Some(key));
        }
    }

    #[test]
    fn extended_positions_stay_extended() {
        assert_eq!(physical(0x0D, 0x1C, true), Some(PhysicalKey(0x4C)));
        assert_eq!(physical(0x25, 0x4B, true), Some(PhysicalKey(0x7B)));
        assert_eq!(win_key(PhysicalKey(0x7B)).map(|k| k.extended), Some(true));
    }
}
