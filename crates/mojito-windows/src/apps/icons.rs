//! App icons, rendered by the shell once per executable and cached as HICONs.
//! A miss is cached too, so a background helper never triggers another shell
//! lookup on every reveal.
use crate::win32::*;

use std::collections::HashMap;

#[derive(Default)]
pub struct IconCache {
    icons: HashMap<String, Option<HICON>>,
}

impl IconCache {
    pub fn get(&mut self, path: &str) -> Option<HICON> {
        let key = path.to_lowercase();
        match self.icons.get(&key) {
            Some(icon) => *icon,
            None => {
                let icon = crate::win32::load_file_icon(path);
                self.icons.insert(key, icon);
                icon
            }
        }
    }
}

pub fn rgba(path: &str, size: usize) -> Option<Vec<u8>> {
    let icon = load_file_icon(path)?;
    let pixels = icon_pixels(icon, size as i32);
    DestroyIcon(icon);
    pixels
}

impl Drop for IconCache {
    fn drop(&mut self) {
        for icon in self.icons.values().flatten() {
            DestroyIcon(*icon);
        }
    }
}
