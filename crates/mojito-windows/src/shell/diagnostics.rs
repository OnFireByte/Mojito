//! Debug verbs that mirror the macOS backend's diagnostics.

use crate::keyboard::hook;
use crate::keyboard::input_source;

pub fn windows() {
    for line in crate::apps::index::describe() {
        println!("{line}");
    }
}

pub fn taps() {
    println!(
        "keyboard hook: {}",
        if hook::is_running() {
            "running"
        } else {
            "stopped"
        }
    );
}

pub fn sources() {
    for (id, name) in input_source::enabled() {
        println!("{id:#x}\t{name}");
    }
    match input_source::current_id() {
        Some(id) => println!("current\t{id:#x}"),
        None => println!("current\tnone"),
    }
}
