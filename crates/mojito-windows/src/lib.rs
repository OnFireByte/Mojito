//! All Windows contact lives here: the keyboard hook and synthesis, the app
//! index and switching, the notification-area icon, the native switcher
//! window, input-language toggling, and the hub's message loop.
//!
//! The main process deliberately uses plain Win32 rather than a UI framework:
//! the idle footprint is the requirement, and WinUI 3 would bring a runtime,
//! a dispatcher, and tens of megabytes in exchange for a single 380 px card.
//! The settings window is rune, as on macOS, and lives in its own process.

#![cfg(windows)]

/// The single FFI boundary: every Win32 call in this crate is written as
/// `sys! { ... }`. The macro adds the FFI context; surrounding code guarantees
/// handles and pointers came from a live API. Keeping it here makes the audit
/// surface one macro instead of every call site.
macro_rules! sys {
    ($($call:tt)*) => {
        unsafe { $($call)* }
    };
}

pub mod apps;
pub mod keyboard;
pub mod shell;
mod util;

/// The settings process calls this when it opens so its Caps Lock badge
/// reflects the config the hub is already running with.
pub fn sync_capture_from_config(enabled: bool) {
    keyboard::caps::set_local(enabled);
}
