//! Key synthesis through `SendInput`.
//!
//! Physical positions are injected by scan code, so the user's active layout
//! never changes which key is reached. Events carry a private `dwExtraInfo`
//! marker; the hook ignores them so the engine never consumes its own output.
//! Modifier flags need no synthesis: real Shift/Ctrl/Alt keys are still down
//! when the injected arrow arrives, so Windows composes the same chord.

use mojito_core::PhysicalKey;
use mojito_core::engine::SynthKey;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, SendInput,
};

use super::keymap;

/// "MOJ1" in ASCII, shared with the hook's ignore check.
pub const MARKER: usize = 0x0000_4D4F_4A31;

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
    // SAFETY: one initialized INPUT of the keyboard variety; the size matches
    // the structure the API expects.
    unsafe {
        SendInput(1, &input, size_of::<INPUT>() as i32);
    }
}

/// Debug verbs: inject an engine key position outside the engine.
pub fn post_raw(code: u16, down: bool) {
    post(&SynthKey {
        key: PhysicalKey(code),
        down,
        flags: mojito_core::ModifierFlags::NONE,
    });
}

/// The settings process saved: ask the running hub to reload its config.
/// A no-op when the hub is not running.
pub fn post_reload() {
    crate::shell::signal::reload();
}

/// The switcher's click-to-cancel path. The engine cannot be reached across
/// threads directly, so the click is turned into the same event the tap would
/// feed it.
pub fn post_cancel() {
    crate::keyboard::hook::post_cancel();
}
