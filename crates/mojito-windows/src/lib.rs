//! All Windows contact lives here: the keyboard hook and synthesis, the app
//! index and switching, the notification-area icon, the native switcher
//! window, input-language toggling, and the hub's message loop.
//!
//! The main process deliberately uses plain Win32 rather than a UI framework:
//! the idle footprint is the requirement, and WinUI 3 would bring a runtime,
//! a dispatcher, and tens of megabytes in exchange for a single 380 px card.
//! The settings window is mojito-settings, as on macOS, and lives in its own process.

#![cfg(windows)]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod apps;
pub mod keyboard;
pub mod shell;
mod util;
#[allow(unsafe_code)]
mod win32;

/// The settings process calls this when it opens so its Caps Lock badge
/// reflects the config the hub is already running with.
pub fn sync_capture_from_config(enabled: bool) {
    keyboard::caps::set_local(enabled);
}
