//! Private window messages and the hidden window's class name. The class name
//! is how the settings process finds the running hub without a server.

use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

pub const MAIN_CLASS: &str = "MojitoMainWindow";

pub const WM_MOJITO_WAKE: u32 = WM_APP + 10;
pub const WM_MOJITO_TRAY: u32 = WM_APP + 11;
pub const WM_MOJITO_RELOAD: u32 = WM_APP + 12;
pub const WM_MOJITO_QUIT: u32 = WM_APP + 13;
pub const WM_MOJITO_SETTINGS: u32 = WM_APP + 14;
pub const WM_MOJITO_CAPTURE: u32 = WM_APP + 15;
