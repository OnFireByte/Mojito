//! Platform dispatch. The settings window, its catalog, and the physical-key
//! mapping are shared; the main process and every OS call live in the platform
//! crate selected by a target-specific dependency.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app_spec;
mod catalog;
mod keysym;
mod platform;
mod ui_settings;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "windows")]
mod win;

use std::path::PathBuf;

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(target_os = "windows")]
    win::run();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    compile_error!("Mojito has a macOS backend and a Windows backend");
}

/// One settings file per platform, under the OS convention. The engine and the
/// settings process both open this path.
pub(crate) fn settings_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|home| {
                PathBuf::from(home).join("Library/Application Support/Mojito/settings.json")
            })
            .unwrap_or_else(|| PathBuf::from("settings.json"))
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .map(|base| base.join("Mojito").join("settings.json"))
            .unwrap_or_else(|| PathBuf::from("settings.json"))
    }
}
