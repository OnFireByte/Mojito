//! The running-app index.
//!
//! `EnumWindows` walks the desktop in z-order, which is Windows' own
//! "most recently used first" order, and groups visible top-level windows by
//! owning process. A foreground event hook keeps the order current as the user
//! moves between apps, and the engine asks for fresh counts the moment the
//! pinned overlay opens. Nothing polls.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;
use std::sync::Arc;

use arc_swap::ArcSwap;
use mojito_core::bridge::{AppIndex, AppSlot};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_FOREGROUND, EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowTextW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WS_EX_TOOLWINDOW,
};

use crate::util;

thread_local! {
    /// The published index, so the foreground hook can republish without
    /// carrying state through the callback signature.
    static REFRESH: RefCell<Option<Arc<ArcSwap<AppIndex>>>> = const { RefCell::new(None) };
}

#[derive(Default, Clone)]
pub struct AppIndexHandle {
    current: Arc<ArcSwap<AppIndex>>,
}

impl AppIndexHandle {
    pub fn handle(&self) -> Arc<ArcSwap<AppIndex>> {
        self.current.clone()
    }

    /// Seed the index and listen for foreground changes. The main thread pumps
    /// the first overlay from it.
    pub fn start(&self) {
        REFRESH.with_borrow_mut(|slot| *slot = Some(self.current.clone()));
        refresh_into(&self.current);
        // SAFETY: an out-of-context system event hook installed on the main
        // thread; the callback runs on this thread's message loop. The handle
        // is process-lifetime and intentionally not unhooked.
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                ptr::null_mut(),
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
    }

    /// Re-enumerate windows and publish counts and order together.
    pub fn refresh_window_counts(&self) {
        refresh_into(&self.current);
    }
}

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    REFRESH.with_borrow(|slot| {
        if let Some(current) = slot.as_ref() {
            refresh_into(current);
        }
    });
}

fn refresh_into(current: &Arc<ArcSwap<AppIndex>>) {
    let windows = windows();
    let foreground = util::window_pid(unsafe { GetForegroundWindow() });
    let mut order: Vec<AppSlot> = Vec::new();
    let mut index: HashMap<u32, usize> = HashMap::new();
    for window in windows {
        if window.pid == std::process::id() {
            continue;
        }
        let slot_index = match index.get(&window.pid) {
            Some(slot) => *slot,
            None => {
                let slot = AppSlot {
                    pid: window.pid as i32,
                    bundle_id: window.path.as_deref().map(util::path_id),
                    name: window.name,
                    windows: 0,
                    is_frontmost: window.pid == foreground,
                };
                order.push(slot);
                index.insert(window.pid, order.len() - 1);
                order.len() - 1
            }
        };
        let slot = &mut order[slot_index];
        slot.windows = slot.windows.saturating_add(1);
    }
    // A pid can own both a regular window and an excluded helper; the first
    // occurrence's name and path already identify the app.
    current.store(Arc::new(AppIndex { slots: order }));
}

struct WindowRecord {
    pid: u32,
    path: Option<String>,
    name: String,
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: lparam is the Vec pointer supplied by `windows()` and lives for
    // the duration of EnumWindows.
    let list = unsafe { &mut *(lparam as *mut Vec<WindowRecord>) };
    // SAFETY: ordinary window queries against a handle the enumeration owns.
    unsafe {
        if !util::is_app_window(hwnd) {
            return 1;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex_style & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        if GetWindowTextLengthW(hwnd) == 0 {
            return 1;
        }
        let pid = util::window_pid(hwnd);
        if pid == 0 {
            return 1;
        }
        let path = util::process_path(pid);
        let title = window_title(hwnd);
        let name = match &path {
            Some(path) => display_name(path, &title),
            None if !title.is_empty() => title.clone(),
            None => "App".into(),
        };
        list.push(WindowRecord { pid, path, name });
    }
    1
}

fn windows() -> Vec<WindowRecord> {
    let mut list: Vec<WindowRecord> = Vec::new();
    // SAFETY: the callback is a valid WNDENUMPROC and the Vec outlives the call.
    unsafe {
        EnumWindows(
            Some(collect),
            (&mut list as *mut Vec<WindowRecord>) as LPARAM,
        );
    }
    list
}

fn window_title(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; len as usize + 1];
    // SAFETY: buffer length matches the requested count plus the terminator.
    let written = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if written <= 0 {
        return String::new();
    }
    util::from_wide(&buffer[..written as usize])
}

fn display_name(path: &str, title: &str) -> String {
    let stem = util::exe_stem(path);
    match stem.to_ascii_lowercase().as_str() {
        "explorer" => "File Explorer".into(),
        "applicationframehost" => {
            if title.is_empty() {
                "Windows app".into()
            } else {
                title.to_string()
            }
        }
        _ => stem,
    }
}

/// Layer check kept next to the enumerator for the debug verb.
pub fn describe() -> Vec<String> {
    windows()
        .into_iter()
        .map(|window| {
            format!(
                "{}\t{}\t{}",
                window.pid,
                window.name,
                window.path.as_deref().unwrap_or("<protected>")
            )
        })
        .collect()
}

/// Distinct running apps, in z-order. Used by the settings catalog so an app
/// the user is looking at can always be pinned.
pub fn running_apps() -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    windows()
        .into_iter()
        .filter_map(|window| match (window.path, window.name) {
            (Some(path), name) if seen.insert(util::path_id(&path)) => Some((path, name)),
            _ => None,
        })
        .collect()
}
