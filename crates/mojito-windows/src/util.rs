//! Small Win32 helpers shared by the backend modules.

use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow, IsWindowVisible};

/// A NUL-terminated UTF-16 buffer for Win32 W APIs.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(text: &[u16]) -> String {
    let end = text
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: out-pointer to a local u32.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, &mut pid);
    }
    pid
}

/// Top-level app window: visible, unowned, not a tool window. Names and
/// cloaked state are filtered by the caller because they need extra APIs.
pub fn is_app_window(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    // SAFETY: ordinary window queries.
    unsafe { IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() }
}

/// The full executable path of a process. Requires only
/// PROCESS_QUERY_LIMITED_INFORMATION, which a low-privilege process may ask
/// for on any ordinary process.
pub fn process_path(pid: u32) -> Option<String> {
    // SAFETY: OpenProcess returns INVALID_HANDLE_VALUE or null on failure, and
    // the handle is closed exactly once.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut buffer = vec![0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok =
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        Some(from_wide(&buffer[..size as usize]))
    }
}

pub fn exe_stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"));
    stem.unwrap_or(file).to_string()
}

/// Lower-cased path used as the cross-platform `bundle_id`: on Windows the
/// executable path is the stable app identity.
pub fn path_id(path: &str) -> String {
    path.to_lowercase()
}
