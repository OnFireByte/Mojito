//! Installed-app scan for the settings picker.
//!
//! Windows has no bundle directory to walk. The catalog is the union of apps
//! that currently have a window and every executable registered under
//! `App Paths`, which is where installers put the runnable name of a desktop
//! app. Shortcuts in the Start Menu are `.lnk` files that need COM to resolve,
//! so the executable path itself is the identity stored in settings.

use std::collections::BTreeMap;
use std::ptr;
use std::sync::mpsc::Sender;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};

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
    let subkey = crate::util::wide("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths");
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: the subkey is NUL-terminated and `key` is a valid out-pointer.
    let opened = unsafe { RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_READ | view, &mut key) };
    if opened != ERROR_SUCCESS {
        return;
    }
    let mut index = 0;
    loop {
        let mut name = [0u16; 256];
        let mut name_len = name.len() as u32;
        // SAFETY: name is a live buffer of `name_len` UTF-16 units; optional
        // class/time out-pointers are legitimately null.
        let result = unsafe {
            RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if result != ERROR_SUCCESS {
            break;
        }
        index += 1;
        let mut child: HKEY = ptr::null_mut();
        // SAFETY: `name` is now NUL-terminated by the API.
        if unsafe { RegOpenKeyExW(key, name.as_ptr(), 0, KEY_READ, &mut child) } == ERROR_SUCCESS {
            if let Some(value) = default_string(child)
                && let Some(path) = clean_exe_path(&value)
            {
                let stem = crate::util::exe_stem(&path);
                let display = if stem.is_empty() {
                    crate::util::from_wide(&name[..name_len as usize])
                } else {
                    stem
                };
                apps.push(CatalogApp {
                    name: display,
                    bundle_id: path,
                });
            }
            // SAFETY: closing a handle this function opened.
            unsafe {
                RegCloseKey(child);
            }
        }
    }
    // SAFETY: closing the key this function opened.
    unsafe {
        RegCloseKey(key);
    }
}

fn default_string(key: HKEY) -> Option<String> {
    let empty = crate::util::wide("");
    let mut kind = 0u32;
    let mut size = 0u32;
    // SAFETY: a null data pointer asks for the required size.
    let first = unsafe {
        RegQueryValueExW(
            key,
            empty.as_ptr(),
            ptr::null(),
            &mut kind,
            ptr::null_mut(),
            &mut size,
        )
    };
    if first != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) || size < 2 {
        return None;
    }
    let mut buffer = vec![0u8; size as usize];
    // SAFETY: buffer has exactly the size the API just requested.
    let second = unsafe {
        RegQueryValueExW(
            key,
            empty.as_ptr(),
            ptr::null(),
            &mut kind,
            buffer.as_mut_ptr(),
            &mut size,
        )
    };
    if second != ERROR_SUCCESS {
        return None;
    }
    let units =
        unsafe { std::slice::from_raw_parts(buffer.as_ptr() as *const u16, buffer.len() / 2) };
    Some(crate::util::from_wide(units))
}

/// A registered value may be quoted and may include arguments. Keep the
/// executable part only, after expanding `%ProgramFiles%`-style variables.
fn clean_exe_path(value: &str) -> Option<String> {
    let expanded = expand(value);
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

fn expand(value: &str) -> String {
    let source = crate::util::wide(value);
    // SAFETY: a valid NUL-terminated source and a local sized buffer.
    unsafe {
        let mut buffer = vec![0u16; 1024];
        let needed =
            ExpandEnvironmentStringsW(source.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32);
        if needed == 0 {
            return value.to_string();
        }
        if needed as usize > buffer.len() {
            buffer.resize(needed as usize, 0);
            ExpandEnvironmentStringsW(source.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32);
        }
        crate::util::from_wide(&buffer)
    }
}
