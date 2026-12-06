//! The small platform surface the settings window needs. Everything else in
//! the bin is shared; this module picks the backend without sprinkling
//! `cfg(target_os)` through the UI.

#[cfg(target_os = "macos")]
pub use mojito_macos::keyboard::caps::CapsMap;
#[cfg(target_os = "macos")]
pub use mojito_macos::keyboard::layout;
#[cfg(target_os = "macos")]
pub use mojito_macos::keyboard::synth;
#[cfg(target_os = "macos")]
pub use mojito_macos::shell::permission;
#[cfg(target_os = "macos")]
pub use mojito_macos::shell::status_item;

#[cfg(target_os = "windows")]
pub use mojito_windows::keyboard::caps::CapsMap;
#[cfg(target_os = "windows")]
pub use mojito_windows::keyboard::layout;
#[cfg(target_os = "windows")]
pub use mojito_windows::keyboard::synth;
#[cfg(target_os = "windows")]
pub use mojito_windows::shell::permission;
#[cfg(target_os = "windows")]
pub use mojito_windows::shell::status_item;

/// The settings process is a separate process; on Windows its Caps badge must
/// start from the saved config rather than a fresh atomic. On macOS the remap
/// state is read live from the system.
pub fn sync_capture_from_config(enabled: bool) {
    #[cfg(target_os = "windows")]
    mojito_windows::sync_capture_from_config(enabled);
    #[cfg(target_os = "macos")]
    let _ = enabled;
}
