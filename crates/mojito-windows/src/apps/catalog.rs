//! Installed-app scan for the settings picker.
//!
//! Windows has no bundle directory to walk. The catalog is the union of apps
//! that currently have a window and every executable registered under
//! `App Paths`, which is where installers put the runnable name of a desktop
//! app. Shortcuts in the Start Menu are `.lnk` files that need COM to resolve,
//! so the executable path itself is the identity stored in settings.
use crate::win32::*;

use std::collections::BTreeMap;
use std::sync::mpsc::Sender;





use super::index;

#[derive(Clone, Debug)]
pub struct CatalogApp {
    pub name: String,
    pub bundle_id: String,
}

/// Scan on a worker thread; the result lands once through `sender`.
pub fn scan(sender: Sender<Vec<CatalogApp>>) {
    std::thread::Builder::new()
        .name("mojito-catalog".into())
        .spawn(move || sender.send(scan_now()).ok())
        .expect("spawn catalog scan");
}

fn scan_now() -> Vec<CatalogApp> {
    let mut by_path: BTreeMap<String, CatalogApp> = BTreeMap::new();
    for (path, name) in index::running_apps() {
        by_path.entry(path.to_lowercase()).or_insert(CatalogApp {
            name,
            bundle_id: path,
        });
    }
    for app in registry_apps() {
        by_path.entry(app.bundle_id.to_lowercase()).or_insert(app);
    }
    let mut apps: Vec<CatalogApp> = by_path.into_values().collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps
}

fn registry_apps() -> Vec<CatalogApp> {
    let mut apps = Vec::new();
    for (root, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
        (HKEY_CURRENT_USER, KEY_WOW64_32KEY),
    ] {
        walk_app_paths(root, view, &mut apps);
    }
    apps
}

fn walk_app_paths(root: HKEY, view: u32, apps: &mut Vec<CatalogApp>) {
    let Some(key) = reg_open(
        root,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths",
        KEY_READ | view,
    ) else {
        return;
    };
    for name in reg_subkeys(key) {
        let Some(child) = reg_open(key, &name, KEY_READ) else {
            continue;
        };
        if let Some((kind, data)) = reg_query(child, "")
            && (kind == REG_SZ || kind == REG_EXPAND_SZ)
            && data.len() >= 2
        {
            let units: Vec<u16> = data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|chunk| u16::from_le_bytes(*chunk))
                .collect();
            let value = crate::util::from_wide(&units);
            if let Some(path) = clean_exe_path(&value) {
                let stem = crate::util::exe_stem(&path);
                apps.push(CatalogApp {
                    name: if stem.is_empty() { name.clone() } else { stem },
                    bundle_id: path,
                });
            }
        }
        reg_close(child);
    }
    reg_close(key);
}

/// A registered value may be quoted and may include arguments. Keep the
/// executable part only, after expanding `%ProgramFiles%`-style variables.
fn clean_exe_path(value: &str) -> Option<String> {
    let expanded = crate::win32::expand_environment(value);
    let text = expanded.trim();
    let path = if let Some(rest) = text.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest)
    } else {
        text
    };
    let lower = path.to_lowercase();
    let end = lower.find(".exe")? + 4;
    let exe = &path[..end];
    if exe.is_empty() {
        None
    } else {
        Some(exe.to_string())
    }
}


