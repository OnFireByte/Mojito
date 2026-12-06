//! The Windows hub: hidden message window, tray icon, overlay, app index, and
//! the hook thread. The engine and UI only meet through the bridge channels.

use std::cell::RefCell;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};

use arc_swap::ArcSwap;
use mojito_core::lifecycle::{Host, Lifecycle, Remap};
use mojito_core::{AppIndex, Config, ConfigStore, Engine, Job, UiMsg};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    EnumWindows, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, HICON,
    ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON, IsWindowVisible, LR_SHARED, LoadIconW,
    LoadImageW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SW_SHOW, SendMessageW,
    SetForegroundWindow, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETICON, WNDCLASSW, WS_OVERLAPPED,
};

use crate::apps::{self, AppIndexHandle, IconCache};
use crate::keyboard::{self, CapsMap};
use crate::layout;
use crate::overlay::{Row, Switcher};
use crate::win;

const WM_WAKE: u32 = WM_APP + 10;
const WM_TRAY: u32 = WM_APP + 11;
const WM_RELOAD: u32 = WM_APP + 12;
const WM_SETTINGS: u32 = WM_APP + 13;
const WM_CAPTURE: u32 = WM_APP + 14;

const UI_BOUND: usize = 64;
const JOB_BOUND: usize = 256;

static MAIN: AtomicUsize = AtomicUsize::new(0);

struct Hub {
    ui: mpsc::Receiver<UiMsg>,
    jobs: mpsc::Receiver<Job>,
    switcher: Switcher,
    store: Arc<ConfigStore>,
    index: AppIndexHandle,
    icons: IconCache,
    lifecycle: Lifecycle,
    host: WindowsHost,
}

thread_local! {
    static HUB: RefCell<Option<Hub>> = const { RefCell::new(None) };
}

pub fn run(store: Arc<ConfigStore>) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let hwnd = create_window();
    MAIN.store(hwnd as usize, Ordering::Release);
    let index = AppIndexHandle::default();
    index.start();
    layout::set_display_layout(store.handle().load().hint_layout.clone());
    let (ui_tx, ui) = mpsc::sync_channel(UI_BOUND);
    let (job_tx, jobs) = mpsc::sync_channel(JOB_BOUND);
    let host = WindowsHost {
        config: store.handle(),
        index: index.handle(),
        ui: ui_tx,
        jobs: job_tx,
    };
    HUB.with_borrow_mut(|slot| {
        *slot = Some(Hub {
            ui,
            jobs,
            switcher: Switcher::create(),
            store: store.clone(),
            index,
            icons: IconCache::default(),
            lifecycle: Lifecycle::default(),
            host,
        });
    });
    let _ = tray_install(hwnd);
    HUB.with_borrow_mut(|slot| {
        if let Some(hub) = slot.as_mut() {
            let config = hub.store.handle().load_full();
            let _ = hub.lifecycle.start(&mut hub.host, &config);
        }
    });

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    shutdown();
}

fn shutdown() {
    keyboard::stop();
    tray_remove();
    HUB.with_borrow_mut(|slot| {
        if let Some(hub) = slot.as_mut() {
            hub.switcher.destroy();
        }
        *slot = None;
    });
}

fn create_window() -> HWND {
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        let class = win::wide("MojitoMainWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            win::wide("Mojito").as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            module,
            ptr::null(),
        );
        assert!(!hwnd.is_null(), "could not create Mojito window");
        hwnd
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_WAKE => {
            HUB.with_borrow_mut(|slot| {
                if let Some(hub) = slot.as_mut() {
                    hub.pump();
                }
            });
            0
        }
        WM_RELOAD => {
            HUB.with_borrow_mut(|slot| {
                if let Some(hub) = slot.as_mut() {
                    hub.reload();
                }
            });
            0
        }
        WM_CAPTURE => {
            let on = wparam != 0;
            keyboard::set_capture(on);
            if !on {
                keyboard::post_reset();
                HUB.with_borrow_mut(|slot| {
                    if let Some(hub) = slot.as_mut() {
                        hub.switcher.hide();
                    }
                });
            }
            0
        }
        WM_SETTINGS => {
            spawn_settings();
            0
        }
        WM_TRAY => {
            match lparam as u32 {
                WM_RBUTTONUP | WM_LBUTTONUP => unsafe { tray_menu(hwnd) },
                WM_LBUTTONDBLCLK => spawn_settings(),
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                1 => spawn_settings(),
                2 => login_toggle(),
                3 => {
                    keyboard::set_capture(false);
                    quit();
                }
                4 => quit(),
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn quit() {
    keyboard::stop();
    tray_remove();
    unsafe { PostQuitMessage(0) };
}

fn spawn_settings() {
    let exe = std::env::current_exe().unwrap_or_else(|_| "mojito".into());
    if let Err(error) = std::process::Command::new(exe).arg("settings").spawn() {
        eprintln!("mojito: settings: {error}");
    }
}

fn wake() {
    let hwnd = MAIN.load(Ordering::Acquire) as HWND;
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_WAKE, 0, 0);
        }
    }
}

impl Hub {
    fn pump(&mut self) {
        while let Ok(message) = self.ui.try_recv() {
            match message {
                UiMsg::ShowPinned { rows } => {
                    let rows = rows
                        .iter()
                        .map(|row| Row {
                            key: Some(row.key),
                            badge: layout::glyph(row.key).or(Some(row.glyph)),
                            name: row.name.clone(),
                            icon: self.icons.get(&row.bundle_id),
                        })
                        .collect();
                    self.switcher.show(rows);
                }
                UiMsg::ShowLive { rows } => {
                    let rows = rows
                        .iter()
                        .map(|row| Row {
                            key: row.label,
                            badge: row.label.and_then(layout::glyph),
                            name: row.name.clone(),
                            icon: row.bundle.as_deref().and_then(|path| self.icons.get(path)),
                        })
                        .collect();
                    self.switcher.show(rows);
                }
                UiMsg::Hide => self.switcher.hide(),
                UiMsg::HideFade => self
                    .switcher
                    .fade_out(std::time::Duration::from_millis(120)),
            }
        }
        while let Ok(job) = self.jobs.try_recv() {
            match job {
                Job::Switch(app) => apps::switch_to(&app, &mut |note| {
                    let apps::SwitchNote::Problem(problem) = note;
                    eprintln!("mojito: switch: {problem}");
                }),
                Job::ToggleInputSource => {
                    if let Err(error) = keyboard::toggle_input_source() {
                        eprintln!("mojito: input sources: {error}");
                    }
                }
                Job::RefreshWindowCounts => self.index.refresh_window_counts(),
                Job::MergeLabels(memory) => self.store.merge_labels(memory),
                Job::ReloadConfig => self.reload(),
            }
        }
    }

    fn reload(&mut self) {
        if let Err(error) = self.store.reload() {
            eprintln!("mojito: reload: {error}");
        }
        let config = self.store.handle().load_full();
        layout::set_display_layout(config.hint_layout.clone());
        if !config.capture_enabled && keyboard::capture_enabled() {
            keyboard::set_capture(false);
            keyboard::post_reset();
            self.switcher.hide();
        }
        self.lifecycle.config_reloaded(&mut self.host, &config);
    }
}

struct WindowsHost {
    config: Arc<ArcSwap<Config>>,
    index: Arc<ArcSwap<AppIndex>>,
    ui: SyncSender<UiMsg>,
    jobs: SyncSender<Job>,
}

impl Host for WindowsHost {
    fn remap(&self) -> &dyn Remap {
        &CapsMap
    }
    fn grant_ready(&self) -> bool {
        true
    }
    fn prompt_for_grant(&mut self) {}
    fn start_taps(&mut self) -> Result<(), String> {
        keyboard::spawn(
            Engine::new(self.config.clone(), self.index.clone()),
            self.ui.clone(),
            self.jobs.clone(),
            Box::new(wake),
        )
    }
    fn set_native_cmd_tab(&mut self, _: bool) {}
    fn set_needs_attention(&mut self, _: bool) {}
    fn report(&mut self, context: &str, error: &str) {
        eprintln!("mojito: {context}: {error}");
    }
}

// ---- tray ----

struct Tray {
    hwnd: HWND,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

fn tray_install(hwnd: HWND) -> Result<(), String> {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: unsafe {
            let icon = LoadImageW(
                win::module(),
                ptr::without_provenance(1),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            ) as HICON;
            if icon.is_null() {
                LoadIconW(ptr::null_mut(), IDI_APPLICATION)
            } else {
                icon
            }
        },
        ..Default::default()
    };
    tip(&mut data, "Mojito");
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        return Err("Shell_NotifyIconW failed".into());
    }
    TRAY.with_borrow_mut(|slot| *slot = Some(Tray { hwnd }));
    Ok(())
}

fn tray_remove() {
    TRAY.with_borrow_mut(|slot| {
        let Some(state) = slot.take() else { return };
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: state.hwnd,
            uID: 1,
            ..Default::default()
        };
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    });
}

fn tip(data: &mut NOTIFYICONDATAW, text: &str) {
    let units: Vec<u16> = text.encode_utf16().take(data.szTip.len() - 1).collect();
    data.szTip[..units.len()].copy_from_slice(&units);
}

unsafe fn tray_menu(hwnd: HWND) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let item = |id: usize, text: &str, checked: bool| {
        let text = win::wide(text);
        unsafe {
            AppendMenuW(
                menu,
                MF_STRING | if checked { MF_CHECKED } else { 0 },
                id,
                text.as_ptr(),
            );
        }
    };
    unsafe {
        item(1, "Settings…", false);
        item(2, "Start at Login", login_enabled());
        item(3, "Restore Caps Lock", false);
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        item(4, "Quit Mojito", false);
        let mut point = windows_sys::Win32::Foundation::POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
}

// ---- login ----

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn login_toggle() {
    std::thread::Builder::new()
        .name("mojito-login".into())
        .spawn(|| {
            if let Err(error) = flip_login() {
                eprintln!("mojito: login: {error}");
            }
        })
        .ok();
}

fn login_enabled() -> bool {
    let Some(key) = open_run(KEY_READ) else {
        return false;
    };
    let name = win::wide("Mojito");
    let mut size = 0u32;
    let result = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(key);
    }
    result == ERROR_SUCCESS
}

fn flip_login() -> Result<(), String> {
    let key = open_run(KEY_READ | KEY_SET_VALUE).ok_or("could not open Run key")?;
    let name = win::wide("Mojito");
    let mut size = 0u32;
    let enabled = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    } == ERROR_SUCCESS;
    let result = if enabled {
        unsafe { RegDeleteValueW(key, name.as_ptr()) }
    } else {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let data: Vec<u16> = format!("\"{}\"", exe.display())
            .encode_utf16()
            .chain([0])
            .collect();
        unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            )
        }
    };
    unsafe {
        RegCloseKey(key);
    }
    (result == ERROR_SUCCESS)
        .then_some(())
        .ok_or_else(|| format!("Run key error {result}"))
}

fn open_run(access: u32) -> Option<HKEY> {
    let path = win::wide(RUN_KEY);
    let mut key: HKEY = ptr::null_mut();
    let result = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key) };
    (result == ERROR_SUCCESS).then_some(key)
}

// ---- cross-process signals ----

fn hub_window() -> HWND {
    unsafe {
        let class = win::wide("MojitoMainWindow");
        windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class.as_ptr(), ptr::null())
    }
}

pub fn signal_reload() {
    let hwnd = hub_window();
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_RELOAD, 0, 0);
        }
    }
}

pub fn set_capture(enabled: bool) {
    let hwnd = hub_window();
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_CAPTURE, usize::from(enabled), 0);
        }
    }
}

pub fn activate_existing() -> bool {
    let hwnd = hub_window();
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        PostMessageW(hwnd, WM_SETTINGS, 0, 0);
    }
    true
}

// ---- window helpers for the settings process ----

pub fn activate_self() {
    struct Find {
        pid: u32,
        hwnd: HWND,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        let find = unsafe { &mut *(lparam as *mut Find) };
        if find.hwnd.is_null() {
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, &mut pid);
            }
            if pid == find.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
                find.hwnd = hwnd;
            }
        }
        1
    }
    let mut find = Find {
        pid: std::process::id(),
        hwnd: ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(cb), (&mut find as *mut Find) as LPARAM);
        if !find.hwnd.is_null() {
            ShowWindow(find.hwnd, SW_SHOW);
            SetForegroundWindow(find.hwnd);
        }
    }
}

pub fn set_window_icon(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        let resource = ptr::without_provenance(1);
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
            SendMessageW(hwnd as HWND, WM_SETICON, ICON_BIG as usize, big as isize);
        }
        if !small.is_null() {
            SendMessageW(
                hwnd as HWND,
                WM_SETICON,
                ICON_SMALL as usize,
                small as isize,
            );
        }
    }
}
