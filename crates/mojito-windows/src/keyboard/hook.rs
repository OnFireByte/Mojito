//! The global key listener: one low-level keyboard hook on a dedicated
//! thread, the pure engine inline in its callback, and a tiny message loop.
//!
//! The hook thread owns the engine and never blocks: synthesized keys are
//! posted inline, UI and job messages cross on bounded channels with a posted
//! wake, and `SendInput` output is recognized by its marker and ignored.
//! Unlike macOS there are no per-process tap objects to re-create; a low-level
//! hook stays installed until it is removed.
use crate::win32::*;

use std::cell::RefCell;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use mojito_core::bridge::{Job, UiMsg};
use mojito_core::engine::Mono;
use mojito_core::{Action, Engine, ModifierFlags, PhysicalKey, RawKey};







use super::caps::{self, META_KEY};
use super::{keymap, synth};

pub struct TapDeps {
    pub engine: Engine,
    /// Senders for engine Ui/Job actions. The tap thread performs the crossing;
    /// the engine itself stays pure.
    pub ui: SyncSender<UiMsg>,
    pub jobs: SyncSender<Job>,
    pub wake: Box<dyn Fn() + Send>,
}

const WM_HOOK_FEED: u32 = WM_APP + 1;
const WM_HOOK_CANCEL: u32 = WM_APP + 2;
const WM_HOOK_RESET: u32 = WM_APP + 3;

static HOOK_TID: AtomicU32 = AtomicU32::new(0);
static WORKER: Mutex<Option<thread::JoinHandle<()>>> = Mutex::new(None);

struct TapThread {
    deps: TapDeps,
    flags: ModifierFlags,
    held: [bool; 256],
    meta_down: bool,
}

thread_local! {
    static TAP: RefCell<Option<TapThread>> = const { RefCell::new(None) };
}

/// Install the hook. Readiness is reported once the message loop exists, so a
/// failed install is returned synchronously. Calling again after `stop` is
/// legitimate.
pub fn spawn(deps: TapDeps) -> Result<(), String> {
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if worker.as_ref().is_some_and(|handle| !handle.is_finished()) {
        return Err("the keyboard hook is already running".into());
    }
    let (ready_tx, ready_rx) = sync_channel(1);
    let handle = thread::Builder::new()
        .name("mojito-hook".into())
        .spawn(move || run(deps, ready_tx))
        .map_err(|error| format!("could not spawn the hook thread: {error}"))?;
    *worker = Some(handle);
    drop(worker);
    match ready_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => result,
        Err(_) => Err("timed out installing the keyboard hook".into()),
    }
}

/// Remove the hook and stop the message loop. The caller may join the thread
/// by calling `spawn` again; a second `stop` is a no-op.
pub fn stop() {
    let tid = HOOK_TID.swap(0, Ordering::AcqRel);
    if tid != 0 {
        // SAFETY: the thread id belongs to our message-loop thread.
        {
            PostThreadMessageW(tid, WM_QUIT, 0, 0);
        }
    }
    let handle = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(handle) = handle {
        let _ = handle.join();
    }
}

/// Feed a synthetic engine event from the UI (a row click). Crosses threads
/// through the hook thread's message queue, exactly like a real key.
pub fn post_key(key: PhysicalKey, down: bool) {
    let tid = HOOK_TID.load(Ordering::Acquire);
    if tid != 0 {
        // SAFETY: posting a private message to a live thread of this process.
        {
            PostThreadMessageW(tid, WM_HOOK_FEED, key.0 as usize, down as isize);
        }
    }
}

pub fn post_cancel() {
    let tid = HOOK_TID.load(Ordering::Acquire);
    if tid != 0 {
        // SAFETY: as above.
        {
            PostThreadMessageW(tid, WM_HOOK_CANCEL, 0, 0);
        }
    }
}

pub fn post_reset() {
    let tid = HOOK_TID.load(Ordering::Acquire);
    if tid != 0 {
        // SAFETY: as above.
        {
            PostThreadMessageW(tid, WM_HOOK_RESET, 0, 0);
        }
    }
}

pub fn is_running() -> bool {
    HOOK_TID.load(Ordering::Acquire) != 0
}

fn run(deps: TapDeps, ready: SyncSender<Result<(), String>>) {
    let hook = crate::win32::install_keyboard_hook(key_event);
    if hook.is_null() {
        let error = crate::win32::GetLastError();
        let _ = ready.send(Err(format!(
            "SetWindowsHookExW(WH_KEYBOARD_LL) failed with error {error}"
        )));
        return;
    }
    let tid = GetCurrentThreadId();
    HOOK_TID.store(tid, Ordering::Release);
    TAP.with_borrow_mut(|slot| {
        *slot = Some(TapThread {
            deps,
            flags: ModifierFlags::NONE,
            held: [false; 256],
            meta_down: false,
        })
    });

    // Create this thread's message queue before publishing readiness, so a
    // `PostThreadMessageW` from the main thread cannot race the first GetMessage.
    let mut msg = MSG::default();
    // SAFETY: a valid MSG out-pointer and no filters; PM_NOREMOVE keeps it queued.
    {
        PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_NOREMOVE);
    }
    let _ = ready.send(Ok(()));

    loop {
        // SAFETY: `msg` is a valid MSG; no window filter.
        let result = { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if result <= 0 {
            break;
        }
        match msg.message {
            WM_HOOK_FEED => {
                let key = PhysicalKey(msg.wParam as u16);
                let down = msg.lParam != 0;
                feed_ui_key(key, down);
            }
            WM_HOOK_CANCEL => {
                let actions = TAP.with_borrow_mut(|slot| {
                    slot.as_mut().map(|tap| tap.deps.engine.cancel_overlay())
                });
                if let Some(actions) = actions {
                    TAP.with_borrow_mut(|slot| {
                        if let Some(tap) = slot.as_mut() {
                            tap.perform(actions);
                        }
                    });
                }
            }
            WM_HOOK_RESET => reset_engine(),
            WM_QUIT => break,
            _ => {
                // SAFETY: standard message dispatch for unrelated messages.
                {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    // SAFETY: unhooking the handle this thread installed.
    {
        UnhookWindowsHookEx(hook);
    }
    HOOK_TID.store(0, Ordering::Release);
    TAP.with_borrow_mut(|slot| *slot = None);
}

/// A click on a switcher row enters as a fresh key press at the current time.
fn feed_ui_key(key: PhysicalKey, down: bool) {
    TAP.with_borrow_mut(|slot| {
        let Some(tap) = slot.as_mut() else { return };
        let raw = RawKey {
            key,
            down,
            repeat: false,
            flags: ModifierFlags::NONE,
            t: now(),
        };
        let actions = tap.deps.engine.on_event(raw);
        tap.perform(actions);
    });
}

fn reset_engine() {
    TAP.with_borrow_mut(|slot| {
        let Some(tap) = slot.as_mut() else { return };
        tap.meta_down = false;
        tap.held = [false; 256];
        let actions = tap.deps.engine.reset();
        tap.perform(actions);
    });
}

/// Some(true) = pass, Some(false) = swallow, None = no engine state.
fn key_event(info: crate::win32::KeyInfo, down: bool) -> Option<bool> {
    handle(info, down)
}

fn handle(info: crate::win32::KeyInfo, down: bool) -> Option<bool> {
    if info.extra_info == synth::MARKER {
        return Some(true);
    }
    if info.injected {
        // Foreign injected keys (automation, driver remaps) are app input.
        return Some(true);
    }
    let vk = info.vk;
    let extended = info.extended;

    TAP.with_borrow_mut(|slot| {
        let tap = slot.as_mut()?;

        if keymap::is_modifier(vk) {
            if let Some(flag) = keymap::modifier_flag(vk, extended) {
                tap.flags = if down {
                    ModifierFlags(tap.flags.0 | flag.0)
                } else {
                    ModifierFlags(tap.flags.0 & !flag.0)
                };
            }
            return Some(true);
        }

        if vk == VK_CAPITAL {
            if !caps::capture_enabled() {
                return Some(true);
            }
            tap.meta_down = down;
            let raw = RawKey {
                key: META_KEY,
                down,
                repeat: false,
                flags: tap.flags,
                t: now(),
            };
            let actions = tap.deps.engine.on_event(raw);
            return Some(tap.perform(actions));
        }

        let Some(key) = keymap::physical(vk, info.scan, extended) else {
            // A key the engine has no position for: silent during a Caps
            // hold unless it is a system chord, transparent otherwise.
            if tap.meta_down && !tap.flags.intersects(chord_flags()) {
                return Some(false);
            }
            return Some(true);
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
        let actions = tap.deps.engine.on_event(raw);
        Some(tap.perform(actions))
    })
}

fn chord_flags() -> ModifierFlags {
    ModifierFlags(ModifierFlags::CMD.0 | ModifierFlags::CTRL.0 | ModifierFlags::OPT.0)
}

impl TapThread {
    fn perform(&mut self, actions: Vec<Action>) -> bool {
        let mut pass = true;
        for action in actions {
            match action {
                Action::Pass => pass = true,
                Action::Swallow => pass = false,
                Action::Synth(key) => synth::post(&key),
                Action::Ui(msg) => send_and_wake(&self.deps.ui, msg, &self.deps.wake),
                Action::Job(job) => send_and_wake(&self.deps.jobs, job, &self.deps.wake),
            }
        }
        pass
    }
}

fn send_and_wake<T>(tx: &SyncSender<T>, msg: T, wake: &dyn Fn()) {
    if tx.try_send(msg).is_ok() {
        wake();
    }
}

fn now() -> Mono {
    static FREQ: OnceLock<i64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut value = 0;
        // SAFETY: out-pointer to a local i64.
        {
            QueryPerformanceFrequency(&mut value);
        }
        value.max(1)
    });
    let mut counter = 0;
    // SAFETY: out-pointer to a local i64.
    {
        QueryPerformanceCounter(&mut counter);
    }
    Mono(((counter as u128 * 1_000_000_000u128) / freq as u128) as u64)
}
