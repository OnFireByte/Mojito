//! Status-surface parity with the macOS backend.
//!
//! There is no menu-bar item on Windows; the notification-area icon carries
//! the same "needs attention" read-out, and the settings process brings its
//! own window to the foreground once it exists.

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowThreadProcessId, ICON_BIG, ICON_SMALL, IMAGE_ICON,
    IsWindowVisible, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SW_SHOW, SendMessageW, SetForegroundWindow, ShowWindow, WM_SETICON,
};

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
    unsafe {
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
