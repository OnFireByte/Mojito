//! Start at Login through the per-user Run key. No service, no scheduled
//! task, no administrator: the same place a user would add a startup item.

use std::ptr;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

use crate::util;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE: &str = "Mojito";

pub fn toggle() {
    std::thread::Builder::new()
        .name("mojito-login".into())
        .spawn(|| {
            if let Err(error) = flip() {
                eprintln!("mojito: login item: {error}");
            }
        })
        .expect("spawn login toggle");
}

pub fn is_enabled() -> bool {
    let Some(key) = open(KEY_READ) else {
        return false;
    };
    let name = util::wide(VALUE);
    let mut kind = 0u32;
    let mut size = 0u32;
    // SAFETY: a null data pointer asks for the value's size.
    let result = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            ptr::null_mut(),
            &mut size,
        )
    };
    // SAFETY: closing the key this function opened.
    unsafe {
        RegCloseKey(key);
    }
    result == ERROR_SUCCESS && size > 0
}

fn flip() -> Result<(), String> {
    let key = open(KEY_READ | KEY_SET_VALUE).ok_or("could not open the Run key")?;
    let name = util::wide(VALUE);
    // SAFETY: the key is live, and `name` is NUL-terminated.
    let mut size = 0u32;
    let enabled = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut size,
        )
    } == ERROR_SUCCESS;
    let result = if enabled {
        // SAFETY: deleting a value from the open key.
        unsafe { RegDeleteValueW(key, name.as_ptr()) }
    } else {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let command = format!("\"{}\"", exe.display());
        let data: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        // SAFETY: REG_SZ data is a NUL-terminated UTF-16 string of `bytes.len()`.
        unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        }
    };
    // SAFETY: closing the key this function opened.
    unsafe {
        RegCloseKey(key);
    }
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("Run key update failed with error {result}"))
    }
}

fn open(access: u32) -> Option<HKEY> {
    let path = util::wide(RUN_KEY);
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: a NUL-terminated subkey and a valid out-pointer.
    let result = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key) };
    (result == ERROR_SUCCESS).then_some(key)
}
