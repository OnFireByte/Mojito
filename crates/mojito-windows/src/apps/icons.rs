//! App icons, rendered by the shell once per executable and cached as HICONs.
//! A miss is cached too, so a background helper never triggers another shell
//! lookup on every reveal.

use std::collections::HashMap;
use std::ptr;

use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, PrivateExtractIconsW};

use crate::util;

/// The shell's large icon is 32 px, which turns visibly blocky when the
/// overlay draws it on a high-DPI display. Extract a 64 px source instead and
/// let GDI's halftone stretch do the downscale; the tray icon stays 16 px.
const SOURCE_PIXELS: i32 = 64;

#[derive(Default)]
pub struct IconCache {
    icons: HashMap<String, Option<HICON>>,
}

impl IconCache {
    pub fn get(&mut self, path: &str) -> Option<HICON> {
        let key = path.to_lowercase();
        match self.icons.get(&key) {
            Some(icon) => *icon,
            None => {
                let icon = load_icon(path);
                self.icons.insert(key, icon);
                icon
            }
        }
    }
}

impl Drop for IconCache {
    fn drop(&mut self) {
        for icon in self.icons.values().flatten() {
            // SAFETY: every cached HICON was returned by one of the extraction
            // APIs and is destroyed exactly once here.
            unsafe {
                DestroyIcon(*icon);
            }
        }
    }
}

fn load_icon(path: &str) -> Option<HICON> {
    let wide = util::wide(path);
    let mut icon: HICON = ptr::null_mut();
    // SAFETY: a NUL-terminated file name and a valid out-pointer; one icon is
    // requested at a size large enough for the overlay's DPI-scaled tile.
    let extracted = unsafe {
        PrivateExtractIconsW(
            wide.as_ptr(),
            0,
            SOURCE_PIXELS,
            SOURCE_PIXELS,
            &mut icon,
            ptr::null_mut(),
            1,
            0,
        )
    };
    if extracted > 0 && !icon.is_null() {
        return Some(icon);
    }

    let mut info = SHFILEINFOW::default();
    // SAFETY: `wide` is NUL-terminated and `info` is a sized out-structure.
    let result = unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if result == 0 || info.hIcon.is_null() {
        None
    } else {
        Some(info.hIcon)
    }
}
