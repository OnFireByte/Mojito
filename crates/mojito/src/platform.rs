//! The small platform surface the shared settings window needs.

#[cfg(target_os = "macos")]
pub use mojito_macos::keyboard::caps::CapsMap;
#[cfg(target_os = "macos")]
pub use mojito_macos::keyboard::layout;
#[cfg(target_os = "macos")]
pub use mojito_macos::keyboard::synth;
#[cfg(target_os = "macos")]
pub use mojito_macos::shell::permission;

#[cfg(target_os = "windows")]
pub use mojito_windows::keyboard::CapsMap;
#[cfg(target_os = "windows")]
pub use mojito_windows::keyboard::synth;
#[cfg(target_os = "windows")]
pub use mojito_windows::{layout, permission};

pub fn activate_self() {
    #[cfg(target_os = "macos")]
    mojito_macos::shell::status_item::activate_self();
    #[cfg(target_os = "windows")]
    mojito_windows::hub::activate_self();
}

pub fn sync_capture_from_config(enabled: bool) {
    #[cfg(target_os = "windows")]
    mojito_windows::sync_capture_from_config(enabled);
    #[cfg(target_os = "macos")]
    let _ = enabled;
}
