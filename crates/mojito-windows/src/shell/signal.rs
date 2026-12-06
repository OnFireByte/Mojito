//! Cross-process signals through the hub's hidden window. The settings process
//! writes the config itself, then asks the running hub to re-read it; if the
//! hub is not running the message is simply dropped.

use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

use super::messages::{MAIN_CLASS, WM_MOJITO_CAPTURE, WM_MOJITO_RELOAD};
use crate::util;

pub fn hub_window() -> HWND {
    let class = util::wide(MAIN_CLASS);
    // SAFETY: a NUL-terminated class name; no title filter.
    unsafe { FindWindowW(class.as_ptr(), ptr::null()) }
}

pub fn reload() {
    let hwnd = hub_window();
    if hwnd.is_null() {
        return;
    }
    // SAFETY: posting a private message to a live window of this user's app.
    unsafe {
        PostMessageW(hwnd, WM_MOJITO_RELOAD, 0, 0);
    }
}

pub fn set_capture(enabled: bool) {
    let hwnd = hub_window();
    if hwnd.is_null() {
        return;
    }
    // SAFETY: as above; wparam carries the boolean.
    unsafe {
        PostMessageW(hwnd, WM_MOJITO_CAPTURE, usize::from(enabled), 0);
    }
}

/// A second launch should not create a second hub; the caller exits after
/// asking the existing one to show its settings.
pub fn activate_existing() -> bool {
    let hwnd = hub_window();
    if hwnd.is_null() {
        return false;
    }
    // SAFETY: as above.
    unsafe {
        PostMessageW(hwnd, crate::shell::messages::WM_MOJITO_SETTINGS, 0, 0);
    }
    true
}
