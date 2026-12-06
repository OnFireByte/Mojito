//! Status-surface parity with the macOS backend.
//!
//! There is no menu-bar item on Windows; the notification-area icon carries
//! the same "needs attention" read-out, and the settings process brings its
//! own window to the foreground once it exists.
use crate::util;
use crate::win32::*;

use std::ptr;





pub fn set_needs_attention(flag: bool) {
    crate::shell::tray::set_attention(flag);
}

/// Give a window the Mojito icon embedded by `build.rs`. The settings window is
/// rune/winit, which registers its own window class with no icon, so the
/// taskbar button otherwise falls back to a generic one. `hwnd` is the native
/// handle from winit's raw window handle.
pub fn set_window_icon(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let hwnd = hwnd as HWND;
    // SAFETY: `hwnd` comes from the live window; the icon resource id is the
    // one winresource assigns to the executable's first icon.
    {
        let module = GetModuleHandleW(ptr::null());
        let resource = ptr::without_provenance::<u16>(1);
        let big = LoadImageW(
            module,
            resource,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_SHARED,
        );
        let small = LoadImageW(
            module,
            resource,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        if !big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
        }
        if !small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        }
    }
}

/// Bring the settings process's first visible window to the front. A process
/// started by the hub gets no activation ceremony of its own.
pub fn activate_self() {
    let pid = std::process::id();
    let hwnd = crate::win32::enum_windows()
        .into_iter()
        .find(|hwnd| util::window_pid(*hwnd) == pid && IsWindowVisible(*hwnd) != 0);
    if let Some(hwnd) = hwnd {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}
