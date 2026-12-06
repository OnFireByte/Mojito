//! Status-surface parity with the macOS backend.
//!
//! There is no menu-bar item on Windows; the notification-area icon carries
//! the same "needs attention" read-out, and the settings process brings its
//! own window to the foreground once it exists.

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SW_SHOW, SetForegroundWindow,
    ShowWindow,
};

pub fn set_needs_attention(flag: bool) {
    crate::shell::tray::set_attention(flag);
}

/// Bring the settings process's first visible window to the front. A process
/// started by the hub gets no activation ceremony of its own.
pub fn activate_self() {
    struct State {
        pid: u32,
        hwnd: HWND,
    }
    unsafe extern "system" fn find(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: lparam is the State pointer supplied below.
        let state = unsafe { &mut *(lparam as *mut State) };
        if !state.hwnd.is_null() {
            return 1;
        }
        let mut pid = 0;
        // SAFETY: out-pointer to a local pid.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == state.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            state.hwnd = hwnd;
        }
        1
    }
    let mut state = State {
        pid: std::process::id(),
        hwnd: std::ptr::null_mut(),
    };
    // SAFETY: valid callback and state lifetime.
    unsafe {
        EnumWindows(Some(find), (&mut state as *mut State) as LPARAM);
    }
    if state.hwnd.is_null() {
        return;
    }
    // SAFETY: activating one of this process's own windows.
    unsafe {
        ShowWindow(state.hwnd, SW_SHOW);
        SetForegroundWindow(state.hwnd);
    }
}
