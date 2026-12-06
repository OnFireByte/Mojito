//! Start at Login through the per-user Run key. No service, no scheduled
//! task, no administrator: the same place a user would add a startup item.
use crate::win32::*;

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
    let Some(key) = reg_open(HKEY_CURRENT_USER, RUN_KEY, KEY_READ) else {
        return false;
    };
    let enabled = reg_query(key, VALUE).is_some();
    reg_close(key);
    enabled
}

fn flip() -> Result<(), String> {
    let key = reg_open(HKEY_CURRENT_USER, RUN_KEY, KEY_READ | KEY_SET_VALUE)
        .ok_or("could not open the Run key")?;
    let enabled = reg_query(key, VALUE).is_some();
    let result = if enabled {
        reg_delete(key, VALUE)
    } else {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let command = format!("\"{}\"", exe.display());
        let data: Vec<u8> = command
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        reg_set(key, VALUE, REG_SZ, &data)
    };
    reg_close(key);
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("Run key update failed with error {result}"))
    }
}
