//! Windows backend: a low-level key hook, the pure engine inline, native
//! app switching, and one GDI popup. The main process never initializes rune;
//! the settings window is rune in its own process.

#![cfg(windows)]

pub mod apps;
pub mod hub;
pub mod keyboard;
mod keymap;
pub mod layout;
mod overlay;
pub mod permission;
mod win;

pub fn sync_capture_from_config(enabled: bool) {
    keyboard::set_local(enabled);
}
