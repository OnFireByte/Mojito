//! The Windows hub: a hidden window with a message loop, the notification
//! icon, the switcher overlay, the scripted app index, and the hook thread.
//! Mirrors the macOS process shape: the engine never touches a window and the
//! UI never parses a keystroke; the bridge channels are the only crossing.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};

use arc_swap::ArcSwap;
use mojito_core::lifecycle::{self, Lifecycle, Next, Remap};
use mojito_core::{AppIndex, Config, ConfigStore, Engine, Job, UiMsg};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, TranslateMessage, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
};

use crate::apps::icons::IconCache;
use crate::apps::index::AppIndexHandle;
use crate::apps::switch;
use crate::keyboard::caps::{self, CapsMap};
use crate::keyboard::{hook, input_source, layout};
use crate::shell::messages::{
    MAIN_CLASS, WM_MOJITO_CAPTURE, WM_MOJITO_QUIT, WM_MOJITO_RELOAD, WM_MOJITO_SETTINGS,
    WM_MOJITO_TRAY, WM_MOJITO_WAKE,
};
use crate::shell::overlay::{Mode, Row, Switcher};
use crate::shell::{login, status_item, tray};
use crate::util;

const UI_CHANNEL_BOUND: usize = 64;
const JOB_CHANNEL_BOUND: usize = 256;

static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);

struct Hub {
    ui_rx: mpsc::Receiver<UiMsg>,
    jobs_rx: mpsc::Receiver<Job>,
    switcher: Switcher,
    store: Arc<ConfigStore>,
    index: AppIndexHandle,
    icons: IconCache,
    lifecycle: Lifecycle,
    host: WindowsHost,
}

thread_local! {
    static HUB: std::cell::RefCell<Option<Hub>> = const { std::cell::RefCell::new(None) };
}

pub fn run(store: Arc<ConfigStore>) {
    // SAFETY: called once, before any window is created.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let hwnd = create_main_window();
    MAIN_HWND.store(hwnd as usize, Ordering::Release);

    let index = AppIndexHandle::default();
    index.start();
    layout::set_display_layout(store.handle().load().hint_layout.clone());
    let (ui_tx, ui_rx) = mpsc::sync_channel::<UiMsg>(UI_CHANNEL_BOUND);
    let (jobs_tx, jobs_rx) = mpsc::sync_channel::<Job>(JOB_CHANNEL_BOUND);

    let host = WindowsHost {
        config: store.handle(),
        index: index.handle(),
        ui: ui_tx,
        jobs: jobs_tx,
    };
    HUB.with_borrow_mut(|slot| {
        *slot = Some(Hub {
            ui_rx,
            jobs_rx,
            switcher: Switcher::create(),
            store: store.clone(),
            index,
            icons: IconCache::default(),
            lifecycle: Lifecycle::default(),
            host,
        });
    });

    if let Err(error) = tray::install(hwnd) {
        eprintln!("mojito: tray icon: {error}");
    }
    with_lifecycle(|lifecycle, host, config| lifecycle.start(host, config));

    let mut message = MSG::default();
    loop {
        // SAFETY: a valid MSG; the hub's hidden window is the only filter-free
        // receiver. Thread messages (from the hook) also arrive here.
        let result = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        // SAFETY: standard message translation.
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    shutdown();
}

fn shutdown() {
    hook::stop();
    tray::remove();
    HUB.with_borrow_mut(|slot| {
        if let Some(hub) = slot.as_mut() {
            hub.switcher.destroy();
        }
        *slot = None;
    });
    let hwnd = MAIN_HWND.swap(0, Ordering::AcqRel) as HWND;
    if !hwnd.is_null() {
        // SAFETY: destroying the hidden window this process created.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }
}

fn create_main_window() -> HWND {
    // SAFETY: class registration and window creation before the message loop.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let class = util::wide(MAIN_CLASS);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: module,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let title = util::wide("Mojito");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        assert!(!hwnd.is_null(), "could not create the Mojito hub window");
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
        WM_MOJITO_WAKE => {
            HUB.with_borrow_mut(|slot| {
                if let Some(hub) = slot.as_mut() {
                    hub.pump();
                }
            });
            0
        }
        WM_MOJITO_RELOAD => {
            HUB.with_borrow_mut(|slot| {
                if let Some(hub) = slot.as_mut() {
                    hub.reload();
                }
            });
            0
        }
        WM_MOJITO_CAPTURE => {
            let enabled = wparam != 0;
            caps::set_capture(enabled);
            if !enabled {
                hook::post_reset();
                HUB.with_borrow_mut(|slot| {
                    if let Some(hub) = slot.as_mut() {
                        hub.switcher.hide();
                    }
                });
            }
            0
        }
        WM_MOJITO_SETTINGS => {
            spawn_settings();
            0
        }
        WM_MOJITO_TRAY => {
            match lparam as u32 {
                WM_RBUTTONUP | WM_LBUTTONUP => unsafe { tray::show_menu(hwnd) },
                WM_LBUTTONDBLCLK => spawn_settings(),
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            match tray::command(id) {
                Some(tray::MenuCommand::Settings) => spawn_settings(),
                Some(tray::MenuCommand::Login) => login::toggle(),
                Some(tray::MenuCommand::RestoreCaps) => {
                    caps::set_capture(false);
                    request_quit(hwnd);
                }
                Some(tray::MenuCommand::Quit) => request_quit(hwnd),
                None => {}
            }
            0
        }
        WM_MOJITO_QUIT => {
            request_quit(hwnd);
            0
        }
        WM_DESTROY => {
            // SAFETY: posting the thread's quit message.
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        _ => {
            // SAFETY: default processing for messages the hub does not own.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

fn request_quit(_hwnd: HWND) {
    hook::stop();
    tray::remove();
    // SAFETY: asking the hub thread to exit its loop; cleanup runs in `run`.
    unsafe {
        PostQuitMessage(0);
    }
}

fn spawn_settings() {
    let exe = std::env::current_exe().unwrap_or_else(|_| "mojito".into());
    if let Err(error) = std::process::Command::new(exe).arg("settings").spawn() {
        eprintln!("mojito: settings process: {error}");
    }
}

fn wake_main() {
    let hwnd = MAIN_HWND.load(Ordering::Acquire) as HWND;
    if hwnd.is_null() {
        return;
    }
    // SAFETY: posting the pump message to the hub's window.
    unsafe {
        PostMessageW(hwnd, WM_MOJITO_WAKE, 0, 0);
    }
}

fn with_lifecycle(step: fn(&mut Lifecycle, &mut WindowsHost, &Config) -> Next) {
    let next = HUB.with_borrow_mut(|slot| {
        let hub = slot.as_mut()?;
        let config = hub.store.handle().load_full();
        Some(step(&mut hub.lifecycle, &mut hub.host, &config))
    });
    let _ = next;
}

impl Hub {
    fn pump(&mut self) {
        while let Ok(message) = self.ui_rx.try_recv() {
            match message {
                UiMsg::ShowPinned { rows } => {
                    let rows: Vec<Row> = rows
                        .iter()
                        .map(|row| Row {
                            key: Some(row.key),
                            badge: layout::glyph(row.key).or(Some(row.glyph)),
                            name: row.name.clone(),
                            windows: None,
                            icon: self.icons.get(&row.bundle_id),
                        })
                        .collect();
                    self.switcher.show(Mode::Pinned, rows);
                }
                UiMsg::ShowLive { rows } => {
                    let rows: Vec<Row> = rows
                        .iter()
                        .map(|row| Row {
                            key: row.label,
                            badge: row.label.and_then(layout::glyph),
                            name: row.name.clone(),
                            windows: Some(row.windows),
                            icon: row.bundle.as_deref().and_then(|path| self.icons.get(path)),
                        })
                        .collect();
                    self.switcher.show(Mode::Live, rows);
                }
                UiMsg::Hide => self.switcher.hide(),
                UiMsg::HideFade => self
                    .switcher
                    .fade_out(std::time::Duration::from_millis(120)),
            }
        }
        while let Ok(job) = self.jobs_rx.try_recv() {
            match job {
                Job::Switch(app) => switch::switch_to(&app, &mut |note| {
                    if let switch::SwitchNote::Problem(problem) = note {
                        eprintln!("mojito: switch: {problem}");
                    }
                }),
                Job::ToggleInputSource => {
                    if let Err(error) = input_source::toggle() {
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
            eprintln!("mojito: config reload: {error}");
        }
        let config = self.store.handle().load_full();
        layout::set_display_layout(config.hint_layout.clone());
        // A saved file can turn capture off; never turn it back on here, because
        // the settings toggle is transient and must survive an unrelated save.
        if !config.capture_enabled && caps::capture_enabled() {
            caps::set_capture(false);
            hook::post_reset();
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

impl lifecycle::Host for WindowsHost {
    fn remap(&self) -> &dyn Remap {
        &CapsMap
    }

    fn grant_ready(&self) -> bool {
        true
    }

    fn prompt_for_grant(&mut self) {}

    fn start_taps(&mut self) -> Result<(), String> {
        hook::spawn(hook::TapDeps {
            engine: Engine::new(self.config.clone(), self.index.clone()),
            ui: self.ui.clone(),
            jobs: self.jobs.clone(),
            wake: Box::new(wake_main),
        })
    }

    fn set_native_cmd_tab(&mut self, _enabled: bool) {
        // The hook owns Alt+Tab whenever the engine says so; no global setting
        // exists to turn Windows' own switcher off.
    }

    fn set_needs_attention(&mut self, flag: bool) {
        status_item::set_needs_attention(flag);
    }

    fn report(&mut self, context: &str, error: &str) {
        eprintln!("mojito: {context}: {error}");
    }
}
