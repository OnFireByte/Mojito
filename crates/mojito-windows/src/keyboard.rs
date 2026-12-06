//! Global key capture and synthesis. One low-level keyboard hook owns the
//! engine; Caps Lock is fed to it as the meta key without any registry remap.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use mojito_core::bridge::{Job, UiMsg};
use mojito_core::engine::{Mono, SynthKey};
use mojito_core::lifecycle::Remap;
use mojito_core::{Action, Engine, ModifierFlags, PhysicalKey, RawKey};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyState, GetKeyboardLayout, GetKeyboardLayoutList, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CAPITAL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, PM_NOREMOVE,
    PeekMessageW, PostMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP, WM_INPUTLANGCHANGEREQUEST, WM_KEYDOWN, WM_KEYUP,
    WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::keymap::{self, META};
use crate::win;

pub const MARKER: usize = 0x0000_4D4F_4A31;

static CAPTURE: AtomicBool = AtomicBool::new(false);
static TID: AtomicU32 = AtomicU32::new(0);
static HOOK: AtomicUsize = AtomicUsize::new(0);
static WORKER: Mutex<Option<thread::JoinHandle<()>>> = Mutex::new(None);

pub fn capture_enabled() -> bool {
    CAPTURE.load(Ordering::Relaxed)
}

pub fn set_capture(enabled: bool) {
    CAPTURE.store(enabled, Ordering::Relaxed);
}

pub fn set_local(enabled: bool) {
    set_capture(enabled);
}

pub fn set_capture_from_settings(enabled: bool) {
    set_capture(enabled);
    crate::hub::set_capture(enabled);
}

pub struct CapsMap;

impl Remap for CapsMap {
    fn is_active(&self) -> bool {
        capture_enabled()
    }
    fn install(&self) -> Result<(), String> {
        set_capture_from_settings(true);
        clear_caps_if_on();
        Ok(())
    }
    fn uninstall(&self) -> Result<(), String> {
        set_capture_from_settings(false);
        Ok(())
    }
    fn ensure_agent(&self) -> Result<(), String> {
        Ok(())
    }
}

/// Caps may have been latched before the hook existed. A marked injected press
/// is ignored by the engine and handled by the system, which clears it.
fn clear_caps_if_on() {
    if unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 == 0 {
        return;
    }
    let event = |down: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_CAPITAL,
                wScan: 0,
                dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
                time: 0,
                dwExtraInfo: MARKER,
            },
        },
    };
    let events = [event(true), event(false)];
    unsafe {
        SendInput(2, events.as_ptr(), size_of::<INPUT>() as i32);
    }
}

pub mod synth {
    use super::*;

    pub fn post(key: &SynthKey) {
        let Some(mapped) = keymap::win_key(key.key) else {
            return;
        };
        let (vk, scan, flags) = mapped.input(key.down);
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: MARKER,
                },
            },
        };
        unsafe {
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
    }

    pub fn post_raw(code: u16, down: bool) {
        post(&SynthKey {
            key: PhysicalKey(code),
            down,
            flags: ModifierFlags::NONE,
        });
    }

    pub fn post_reload() {
        crate::hub::signal_reload();
    }
}

pub fn spawn(
    engine: Engine,
    ui: SyncSender<UiMsg>,
    jobs: SyncSender<Job>,
    wake: Box<dyn Fn() + Send>,
) -> Result<(), String> {
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.as_ref().is_some_and(|handle| !handle.is_finished()) {
        return Err("keyboard hook is already running".into());
    }
    let (ready_tx, ready_rx) = sync_channel(1);
    *worker = Some(
        thread::Builder::new()
            .name("mojito-hook".into())
            .spawn(move || run(engine, ui, jobs, wake, ready_tx))
            .map_err(|e| format!("spawn hook: {e}"))?,
    );
    drop(worker);
    ready_rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| "timed out installing the keyboard hook".to_string())?
}

pub fn stop() {
    let tid = TID.swap(0, Ordering::AcqRel);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, WM_QUIT, 0, 0);
        }
    }
    if let Some(handle) = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = handle.join();
    }
}

pub fn post_key(key: PhysicalKey, down: bool) {
    let tid = TID.load(Ordering::Acquire);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, WM_FEED, key.0 as usize, down as isize);
        }
    }
}

pub fn post_cancel() {
    post(WM_CANCEL);
}

pub fn post_reset() {
    post(WM_RESET);
}

fn post(message: u32) {
    let tid = TID.load(Ordering::Acquire);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, message, 0, 0);
        }
    }
}

const WM_FEED: u32 = WM_APP + 1;
const WM_CANCEL: u32 = WM_APP + 2;
const WM_RESET: u32 = WM_APP + 3;

struct Tap {
    engine: Engine,
    ui: SyncSender<UiMsg>,
    jobs: SyncSender<Job>,
    wake: Box<dyn Fn() + Send>,
    flags: ModifierFlags,
    held: [bool; 256],
    meta: bool,
}

thread_local! {
    static TAP: RefCell<Option<Tap>> = const { RefCell::new(None) };
}

fn run(
    engine: Engine,
    ui: SyncSender<UiMsg>,
    jobs: SyncSender<Job>,
    wake: Box<dyn Fn() + Send>,
    ready: SyncSender<Result<(), String>>,
) {
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), win::module(), 0) };
    if hook.is_null() {
        let _ = ready.send(Err("SetWindowsHookExW failed".into()));
        return;
    }
    HOOK.store(hook as usize, Ordering::Release);
    TID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    TAP.with_borrow_mut(|slot| {
        *slot = Some(Tap {
            engine,
            ui,
            jobs,
            wake,
            flags: ModifierFlags::NONE,
            held: [false; 256],
            meta: false,
        })
    });
    let mut msg = MSG::default();
    unsafe {
        PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_NOREMOVE);
    }
    let _ = ready.send(Ok(()));

    loop {
        let result = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        match msg.message {
            WM_FEED => feed(PhysicalKey(msg.wParam as u16), msg.lParam != 0),
            WM_CANCEL => with_tap(|tap| {
                let actions = tap.engine.cancel_overlay();
                tap.perform(actions);
            }),
            WM_RESET => with_tap(|tap| {
                tap.meta = false;
                tap.held = [false; 256];
                let actions = tap.engine.reset();
                tap.perform(actions);
            }),
            WM_QUIT => break,
            _ => unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }
    unsafe {
        UnhookWindowsHookEx(hook);
    }
    HOOK.store(0, Ordering::Release);
    TID.store(0, Ordering::Release);
    TAP.with_borrow_mut(|slot| *slot = None);
}

fn with_tap(f: impl FnOnce(&mut Tap)) {
    TAP.with_borrow_mut(|slot| {
        if let Some(tap) = slot.as_mut() {
            f(tap);
        }
    });
}

fn feed(key: PhysicalKey, down: bool) {
    with_tap(|tap| {
        let raw = RawKey {
            key,
            down,
            repeat: false,
            flags: ModifierFlags::NONE,
            t: now(),
        };
        let actions = tap.engine.on_event(raw);
        tap.perform(actions);
    });
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code != HC_ACTION as i32 {
        return next(code, wparam, lparam);
    }
    match catch_unwind(AssertUnwindSafe(|| unsafe {
        handle(&*(lparam as *const KBDLLHOOKSTRUCT), wparam as u32)
    })) {
        Ok(Some(true)) => next(code, wparam, lparam),
        Ok(Some(false)) => 1,
        Ok(None) => next(code, wparam, lparam),
        Err(_) => std::process::abort(),
    }
}

fn next(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { CallNextHookEx(HOOK.load(Ordering::Relaxed) as HHOOK, code, wparam, lparam) }
}

fn handle(info: &KBDLLHOOKSTRUCT, message: u32) -> Option<bool> {
    if info.dwExtraInfo == MARKER || info.flags & LLKHF_INJECTED != 0 {
        return Some(true);
    }
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    if !down && !matches!(message, WM_KEYUP | WM_SYSKEYUP) {
        return Some(true);
    }
    let vk = info.vkCode as u16;
    let extended = info.flags & LLKHF_EXTENDED != 0;

    TAP.with_borrow_mut(|slot| {
        let tap = slot.as_mut()?;
        if keymap::is_modifier(vk) {
            if let Some(flag) = keymap::modifier_flag(vk, extended) {
                tap.flags = ModifierFlags(if down {
                    tap.flags.0 | flag.0
                } else {
                    tap.flags.0 & !flag.0
                });
            }
            return Some(true);
        }
        if vk == VK_CAPITAL {
            if !capture_enabled() {
                return Some(true);
            }
            tap.meta = down;
            let raw = RawKey {
                key: META,
                down,
                repeat: false,
                flags: tap.flags,
                t: now(),
            };
            let actions = tap.engine.on_event(raw);
            return Some(tap.perform(actions));
        }
        let Some(key) = keymap::physical(vk, info.scanCode as u16, extended) else {
            let chord = ModifierFlags::CMD.0 | ModifierFlags::CTRL.0 | ModifierFlags::OPT.0;
            return Some(!(tap.meta && tap.flags.0 & chord == 0));
        };
        let ix = key.0 as usize;
        let repeat = down && ix < tap.held.len() && tap.held[ix];
        if ix < tap.held.len() {
            tap.held[ix] = down;
        }
        let raw = RawKey {
            key,
            down,
            repeat,
            flags: tap.flags,
            t: now(),
        };
        let actions = tap.engine.on_event(raw);
        Some(tap.perform(actions))
    })
}

impl Tap {
    fn perform(&mut self, actions: Vec<Action>) -> bool {
        let mut pass = true;
        for action in actions {
            match action {
                Action::Pass => pass = true,
                Action::Swallow => pass = false,
                Action::Synth(key) => synth::post(&key),
                Action::Ui(msg) => send(&self.ui, msg, &self.wake),
                Action::Job(job) => send(&self.jobs, job, &self.wake),
            }
        }
        pass
    }
}

fn send<T>(tx: &SyncSender<T>, msg: T, wake: &dyn Fn()) {
    if tx.try_send(msg).is_ok() {
        wake();
    }
}

fn now() -> Mono {
    static FREQ: OnceLock<i64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut value = 0;
        unsafe {
            QueryPerformanceFrequency(&mut value);
        }
        value.max(1)
    });
    let mut counter = 0;
    unsafe {
        QueryPerformanceCounter(&mut counter);
    }
    Mono(((counter as u128 * 1_000_000_000u128) / freq as u128) as u64)
}

// ---- input language toggle ----

static HISTORY: Mutex<Option<(isize, isize)>> = Mutex::new(None);

fn hkl_id(hkl: windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL) -> isize {
    hkl as isize
}

fn layouts() -> Vec<windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL> {
    unsafe {
        let count = GetKeyboardLayoutList(0, ptr::null_mut());
        if count <= 0 {
            return Vec::new();
        }
        let mut list = vec![ptr::null_mut(); count as usize];
        let written = GetKeyboardLayoutList(count, list.as_mut_ptr());
        list.truncate(written.max(0) as usize);
        list
    }
}

pub fn toggle_input_source() -> Result<(), String> {
    unsafe {
        let foreground = GetForegroundWindow();
        let thread = if foreground.is_null() {
            0
        } else {
            GetWindowThreadProcessId(foreground, ptr::null_mut())
        };
        let current = hkl_id(GetKeyboardLayout(thread));
        let installed = layouts();
        let ids: Vec<isize> = installed.iter().map(|hkl| hkl_id(*hkl)).collect();
        let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
        let target = match *history {
            Some((from, to)) if to == current && from != current => from,
            _ => {
                let index = ids.iter().position(|id| *id == current).unwrap_or(0);
                let next = ids.get((index + 1) % ids.len()).copied();
                next.filter(|id| *id != current || ids.len() > 1)
                    .ok_or("no other keyboard layout")?
            }
        };
        if foreground.is_null() {
            ActivateKeyboardLayout(target as _, 0);
        } else {
            PostMessageW(
                foreground,
                WM_INPUTLANGCHANGEREQUEST,
                0,
                target as windows_sys::Win32::Foundation::LPARAM,
            );
        }
        *history = Some((current, target));
    }
    Ok(())
}
