//! App index, switching, catalog, and icons.

use std::collections::{BTreeMap, HashMap};
use std::ptr;
use std::sync::Arc;

use arc_swap::ArcSwap;
use mojito_core::AppRef;
use mojito_core::bridge::{AppIndex, AppSlot};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowTextW, HICON, IsIconic, PrivateExtractIconsW, SW_RESTORE,
    SW_SHOW, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
};

use crate::win;

#[derive(Default, Clone)]
pub struct AppIndexHandle {
    current: Arc<ArcSwap<AppIndex>>,
}

impl AppIndexHandle {
    pub fn handle(&self) -> Arc<ArcSwap<AppIndex>> {
        self.current.clone()
    }

    pub fn start(&self) {
        self.refresh_window_counts();
    }

    pub fn refresh_window_counts(&self) {
        let foreground = win::pid(unsafe { GetForegroundWindow() });
        let mut order: Vec<AppSlot> = Vec::new();
        let mut index: HashMap<u32, usize> = HashMap::new();
        for window in windows() {
            if window.pid == std::process::id() {
                continue;
            }
            let slot = *index.entry(window.pid).or_insert_with(|| {
                order.push(AppSlot {
                    pid: window.pid as i32,
                    bundle_id: window.path.as_deref().map(win::path_id),
                    name: window.name,
                    windows: 0,
                    is_frontmost: window.pid == foreground,
                });
                order.len() - 1
            });
            order[slot].windows = order[slot].windows.saturating_add(1);
        }
        self.current.store(Arc::new(AppIndex { slots: order }));
    }
}

struct WindowRecord {
    pid: u32,
    path: Option<String>,
    name: String,
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
    let list = unsafe { &mut *(lparam as *mut Vec<WindowRecord>) };
    unsafe {
        if !win::is_app_window(hwnd)
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            || GetWindowTextLengthW(hwnd) == 0
        {
            return 1;
        }
        let pid = win::pid(hwnd);
        if pid == 0 {
            return 1;
        }
        let path = win::process_path(pid);
        let title = window_title(hwnd);
        let name = match &path {
            Some(path) => win::exe_stem(path),
            None if !title.is_empty() => title,
            None => "App".into(),
        };
        list.push(WindowRecord { pid, path, name });
    }
    1
}

fn windows() -> Vec<WindowRecord> {
    let mut list = Vec::new();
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
    let written = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if written <= 0 {
        String::new()
    } else {
        win::from_wide(&buffer[..written as usize])
    }
}

pub enum SwitchNote {
    Problem(String),
}

pub fn switch_to(app: &AppRef, note: &mut dyn FnMut(SwitchNote)) {
    let pid = match app {
        AppRef::Pid(pid) => (*pid > 0).then_some(*pid as u32),
        AppRef::Bundle(path) => running_pid(path),
    };
    if let Some(pid) = pid
        && let Some(hwnd) = best_window(pid)
    {
        activate(hwnd);
        return;
    }
    match app {
        AppRef::Bundle(path) if launch(path) => {}
        _ => note(SwitchNote::Problem(
            "could not find or launch that app".into(),
        )),
    }
}

fn running_pid(bundle: &str) -> Option<u32> {
    let wanted = win::path_id(bundle);
    let wanted_stem = win::exe_stem(bundle).to_lowercase();
    let mut result = None;
    for_each_window(&mut |hwnd| {
        if result.is_some() {
            return;
        }
        let pid = win::pid(hwnd);
        if let Some(path) = win::process_path(pid)
            && (win::path_id(&path) == wanted
                || (!wanted.contains('\\') && win::exe_stem(&path).to_lowercase() == wanted_stem))
        {
            result = Some(pid);
        }
    });
    result
}

fn best_window(pid: u32) -> Option<HWND> {
    let mut candidates = Vec::new();
    for_each_window(&mut |hwnd| {
        if win::pid(hwnd) == pid {
            candidates.push(hwnd);
        }
    });
    candidates
        .iter()
        .copied()
        .find(|hwnd| unsafe { IsIconic(*hwnd) } == 0)
        .or_else(|| candidates.first().copied())
}

fn activate(hwnd: HWND) {
    if unsafe { IsIconic(hwnd) } != 0 {
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
        }
    }
    let our_thread = unsafe { GetCurrentThreadId() };
    let target_thread = window_thread(hwnd);
    let foreground = unsafe { GetForegroundWindow() };
    let foreground_thread = window_thread(foreground);
    let attach_our = target_thread != 0 && our_thread != target_thread;
    let attach_fg = foreground_thread != 0
        && target_thread != 0
        && foreground_thread != target_thread
        && foreground_thread != our_thread;
    unsafe {
        if attach_our {
            AttachThreadInput(our_thread, target_thread, 1);
        }
        if attach_fg {
            AttachThreadInput(foreground_thread, target_thread, 1);
        }
        ShowWindow(hwnd, SW_SHOW);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attach_fg {
            AttachThreadInput(foreground_thread, target_thread, 0);
        }
        if attach_our {
            AttachThreadInput(our_thread, target_thread, 0);
        }
    }
}

fn window_thread(hwnd: HWND) -> u32 {
    if hwnd.is_null() {
        0
    } else {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                hwnd,
                ptr::null_mut(),
            )
        }
    }
}

fn launch(path: &str) -> bool {
    let file = win::wide(path);
    let verb = win::wide("open");
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

fn for_each_window(f: &mut dyn FnMut(HWND)) {
    struct State<'a> {
        f: &'a mut dyn FnMut(HWND),
    }
    unsafe extern "system" fn step(hwnd: HWND, lparam: LPARAM) -> i32 {
        let state = unsafe { &mut *(lparam as *mut State<'_>) };
        if win::is_app_window(hwnd) {
            (state.f)(hwnd);
        }
        1
    }
    let mut state = State { f };
    unsafe {
        EnumWindows(Some(step), (&mut state as *mut State<'_>) as LPARAM);
    }
}

#[derive(Clone, Debug)]
pub struct CatalogApp {
    pub name: String,
    pub bundle_id: String,
}

pub fn scan_catalog(sender: std::sync::mpsc::Sender<Vec<CatalogApp>>) {
    std::thread::Builder::new()
        .name("mojito-catalog".into())
        .spawn(move || {
            let mut by_path: BTreeMap<String, CatalogApp> = BTreeMap::new();
            for window in windows() {
                if let Some(path) = window.path {
                    by_path.entry(win::path_id(&path)).or_insert(CatalogApp {
                        name: window.name,
                        bundle_id: path,
                    });
                }
            }
            let mut apps: Vec<CatalogApp> = by_path.into_values().collect();
            apps.sort_by_key(|app| app.name.to_lowercase());
            sender.send(apps).ok()
        })
        .expect("spawn catalog");
}

const ICON_PX: i32 = 64;

#[derive(Default)]
pub(crate) struct IconCache {
    icons: HashMap<String, Option<HICON>>,
}

impl IconCache {
    pub(crate) fn get(&mut self, path: &str) -> Option<HICON> {
        let key = path.to_lowercase();
        if let Some(icon) = self.icons.get(&key) {
            return *icon;
        }
        let icon = load_icon(path);
        self.icons.insert(key, icon);
        icon
    }
}

impl Drop for IconCache {
    fn drop(&mut self) {
        for icon in self.icons.values().flatten() {
            unsafe {
                DestroyIcon(*icon);
            }
        }
    }
}

fn load_icon(path: &str) -> Option<HICON> {
    let wide = win::wide(path);
    let mut icon: HICON = ptr::null_mut();
    let extracted = unsafe {
        PrivateExtractIconsW(
            wide.as_ptr(),
            0,
            ICON_PX,
            ICON_PX,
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
    let result = unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    (result != 0 && !info.hIcon.is_null()).then_some(info.hIcon)
}
