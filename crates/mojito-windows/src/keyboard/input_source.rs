//! Input-language toggle.
//!
//! Windows exposes installed layouts as HKL handles. The foreground window
//! changes language on `WM_INPUTLANGCHANGEREQUEST`; the switch tracks the two
//! most recent layouts so a second press returns where the user came from,
//! matching the Caps Lock behavior the macOS remap restores.

use std::ptr;
use std::sync::Mutex;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayout, GetKeyboardLayoutList,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST,
};

fn hkl_id(hkl: windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL) -> isize {
    hkl as isize
}

fn layouts() -> Vec<windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL> {
    // SAFETY: a null list asks for the count; the second call fills a buffer
    // of exactly that size.
    unsafe {
        let count = GetKeyboardLayoutList(0, ptr::null_mut());
        if count <= 0 {
            return Vec::new();
        }
        let mut list = vec![ptr::null_mut(); count as usize];
        let written = GetKeyboardLayoutList(count, list.as_mut_ptr());
        list.truncate(written.max(0) as usize);
        list
    }
}

fn current_layout(foreground: windows_sys::Win32::Foundation::HWND) -> isize {
    // SAFETY: both calls only read window/thread state; a null pid out-pointer
    // is accepted.
    unsafe {
        let thread = GetWindowThreadProcessId(foreground, ptr::null_mut());
        hkl_id(GetKeyboardLayout(thread))
    }
}

static HISTORY: Mutex<Option<(isize, isize)>> = Mutex::new(None);

pub fn toggle() -> Result<(), String> {
    // SAFETY: window/thread queries and a window message post; no pointers
    // outlive the call.
    unsafe {
        let foreground = GetForegroundWindow();
        let current = if foreground.is_null() {
            hkl_id(GetKeyboardLayout(0))
        } else {
            current_layout(foreground)
        };
        let installed = layouts();
        let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
        let target = match *history {
            // We switched here last time and the user has not changed layouts
            // since: go back to where they came from.
            Some((from, to)) if to == current && from != current => from,
            _ => next_after(&installed, current)?,
        };
        let target_hkl = target as windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL;
        let posted = foreground.is_null()
            || PostMessageW(foreground, WM_INPUTLANGCHANGEREQUEST, 0, target) != 0;
        if !posted {
            ActivateKeyboardLayout(target_hkl, 0);
        }
        *history = Some((current, target));
    }
    Ok(())
}

fn next_after(
    installed: &[windows_sys::Win32::UI::Input::KeyboardAndMouse::HKL],
    current: isize,
) -> Result<isize, String> {
    let ids: Vec<isize> = installed.iter().map(|hkl| hkl_id(*hkl)).collect();
    if ids.is_empty() {
        return Err("no keyboard layouts installed".into());
    }
    let index = ids.iter().position(|id| *id == current).unwrap_or(0);
    let next = ids[(index + 1) % ids.len()];
    if next == current && ids.len() > 1 {
        return Ok(ids[(index + 2) % ids.len()]);
    }
    Ok(next)
}

pub fn current_id() -> Option<isize> {
    // SAFETY: as above; the foreground may be null when the session is locked.
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.is_null() {
        return None;
    }
    Some(current_layout(foreground))
}

pub fn enabled() -> Vec<(isize, String)> {
    layouts()
        .into_iter()
        .map(|hkl| {
            let id = hkl_id(hkl);
            (id, format!("layout {id:#x}"))
        })
        .collect()
}
