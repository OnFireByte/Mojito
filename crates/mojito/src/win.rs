//! Windows wiring. The settings window is mojito-settings in a child process
//! (its memory returns to the system when it closes); the hub itself is native
//! Win32 and never initializes a graphics framework.

use std::sync::Arc;
use std::time::Duration;

use mojito_core::ConfigStore;
use mojito_windows::apps::switch;
use mojito_windows::keyboard::synth;
use mojito_windows::shell::{app, diagnostics, signal};

pub fn run() {
    let mut args = std::env::args().skip(1);
    if let Some(verb) = args.next() {
        run_verb(&verb, args);
        return;
    }
    if signal::activate_existing() {
        eprintln!("mojito: already running; asked the existing instance to open settings");
        return;
    }
    let store = Arc::new(ConfigStore::open(crate::settings_path()));
    app::run(store);
}

fn run_verb(verb: &str, mut args: impl Iterator<Item = String>) {
    match verb {
        "switch" => match args.next() {
            Some(path) => switch::debug_switch(&path),
            None => eprintln!("usage: mojito switch <exe-path>"),
        },
        "key" => {
            let (Some(code), Some(dir)) = (args.next(), args.next()) else {
                eprintln!("usage: mojito key <hex-code> <down|up>");
                return;
            };
            let code = u16::from_str_radix(code.trim_start_matches("0x"), 16).unwrap_or(0);
            synth::post_raw(code, dir == "down");
            // Give the injected input time to reach the foreground queue.
            std::thread::sleep(Duration::from_millis(60));
        }
        "settings" => mojito_settings::run(crate::settings_path()),
        "windows" => diagnostics::windows(),
        "sources" => diagnostics::sources(),
        "taps" => diagnostics::taps(),
        other => {
            eprintln!("unknown verb {other}; verbs: switch, key, settings, windows, sources, taps")
        }
    }
}
