//! Caps Lock capture on Windows.
//!
//! Nothing is written to the registry or the keyboard driver: the low-level
//! hook consumes Caps Lock while capture is on, so restoring it is a single
//! atomic switch and a reboot is never needed. Turning capture off passes the
//! key through untouched, including its normal Caps Lock toggle.

use std::sync::atomic::{AtomicBool, Ordering};

use mojito_core::PhysicalKey;
use mojito_core::lifecycle::Remap;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CAPITAL,
};

/// The canonical engine key that Caps Lock stands in for. The engine sees F18
/// on macOS for the same reason: it is a real key position with no system
/// behavior of its own.
pub const META_KEY: PhysicalKey = mojito_core::key::META;

static CAPTURE: AtomicBool = AtomicBool::new(false);

pub fn capture_enabled() -> bool {
    CAPTURE.load(Ordering::Relaxed)
}

pub fn set_capture(enabled: bool) {
    CAPTURE.store(enabled, Ordering::Relaxed);
}

/// The settings process flips the hub's capture through its hidden window;
/// the local atomic tracks this process's own view for the badge.
pub fn set_capture_from_settings(enabled: bool) {
    set_capture(enabled);
    crate::shell::signal::set_capture(enabled);
}

/// Apply the saved config without signalling the hub (used when the settings
/// process opens, so its badge starts truthful).
pub fn set_local(enabled: bool) {
    set_capture(enabled);
}

/// Caps Lock may already be latched on when Mojito starts (it was pressed
/// before the hook existed). Once capture is live, toggle it off with a marked
/// injected press: the hook ignores injected input, so the system handles it.
fn clear_caps_if_on() {
    // SAFETY: read-only toggle-state query.
    let on = unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0;
    if !on {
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
                dwExtraInfo: crate::keyboard::synth::MARKER,
            },
        },
    };
    let events = [event(true), event(false)];
    // SAFETY: two initialized keyboard INPUT structures.
    unsafe {
        SendInput(2, events.as_ptr(), size_of::<INPUT>() as i32);
    }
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
