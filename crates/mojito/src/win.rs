//! Windows wiring. The settings window is rune in a child process; the hub is
//! native Win32 and never initializes a graphics framework.

use std::sync::Arc;

use mojito_core::ConfigStore;
use mojito_windows::hub;

use crate::ui_settings;

pub fn run() {
    if std::env::args().nth(1).as_deref() == Some("settings") {
        ui_settings::run_child();
        return;
    }
    if hub::activate_existing() {
        return;
    }
    let store = Arc::new(ConfigStore::open(crate::settings_path()));
    hub::run(store);
}
