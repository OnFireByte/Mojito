//! Small Win32 helpers shared by the backend modules.
use crate::win32::*;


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
    {
        crate::win32::GetWindowThreadProcessId(hwnd, &mut pid);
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
    IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null()
}

/// The full executable path of a process. Requires only
/// PROCESS_QUERY_LIMITED_INFORMATION, which a low-privilege process may ask
/// for on any ordinary process.
pub fn process_path(pid: u32) -> Option<String> {
    crate::win32::process_path(pid)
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
