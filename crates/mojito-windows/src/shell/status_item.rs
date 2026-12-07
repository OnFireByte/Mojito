//! Status-surface parity with the macOS backend.
//!
//! There is no menu-bar item on Windows; the notification-area icon carries
//! the same "needs attention" read-out, and the settings process brings its
//! own window to the foreground once it exists.
use crate::util;
use crate::win32::*;






pub fn set_needs_attention(flag: bool) {
    crate::shell::tray::set_attention(flag);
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
