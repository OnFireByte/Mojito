//! Notification-area icon and menu. Created once on the main thread and
//! removed on quit; the menu is rebuilt each time it opens so the login
//! checkmark is current.

use std::cell::RefCell;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, HMENU, IDI_APPLICATION, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, PostMessageW,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};

use crate::util;

pub const CALLBACK_MESSAGE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    Settings,
    Login,
    RestoreCaps,
    Quit,
}

const ID_SETTINGS: usize = 1;
const ID_LOGIN: usize = 2;
const ID_RESTORE: usize = 3;
const ID_QUIT: usize = 4;

struct TrayState {
    hwnd: HWND,
    icon: HICON,
    owns_icon: bool,
}

thread_local! {
    static TRAY: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

const STATUS_PNG_32: &[u8] = include_bytes!("../../../../app/assets/mojito-status-32.png");

pub fn install(hwnd: HWND) -> Result<(), String> {
    if TRAY.with_borrow(|slot| slot.is_some()) {
        return Err("tray icon is already installed".into());
    }
    let (icon, owns_icon) = tray_icon();
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: CALLBACK_MESSAGE,
        hIcon: icon,
        ..Default::default()
    };
    write_tip(&mut data, "Mojito");
    // SAFETY: a fully initialized NOTIFYICONDATAW on the main thread.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    if ok == 0 {
        if owns_icon && !icon.is_null() {
            // SAFETY: the icon was created by CreateIconFromResourceEx.
            unsafe {
                DestroyIcon(icon);
            }
        }
        return Err("Shell_NotifyIconW(NIM_ADD) failed".into());
    }
    TRAY.with_borrow_mut(|slot| {
        *slot = Some(TrayState {
            hwnd,
            icon,
            owns_icon,
        })
    });
    Ok(())
}

pub fn remove() {
    TRAY.with_borrow_mut(|slot| {
        let Some(state) = slot.take() else { return };
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: state.hwnd,
            uID: 1,
            ..Default::default()
        };
        // SAFETY: removing the icon this process added.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
            if state.owns_icon {
                DestroyIcon(state.icon);
            }
        }
    });
}

pub fn set_attention(flag: bool) {
    TRAY.with_borrow(|slot| {
        let Some(state) = slot.as_ref() else { return };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: state.hwnd,
            uID: 1,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        write_tip(
            &mut data,
            if flag {
                "Mojito — needs attention"
            } else {
                "Mojito"
            },
        );
        // SAFETY: modifying an icon this process added.
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    });
}

/// Open the tray menu at the cursor.
///
/// # Safety
/// `hwnd` must be the live hidden window that owns the notification icon, and
/// the call must run on the thread that created it.
pub unsafe fn show_menu(hwnd: HWND) {
    // SAFETY: popup menus are ordinary user resources; every handle is
    // destroyed before returning.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        menu_string(menu, ID_SETTINGS, "Settings…", false);
        let login = crate::shell::login::is_enabled();
        menu_string(menu, ID_LOGIN, "Start at Login", login);
        menu_string(menu, ID_RESTORE, "Restore Caps Lock", false);
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        menu_string(menu, ID_QUIT, "Quit Mojito", false);

        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
        // Documented workaround so the menu dismisses when a click lands
        // outside it.
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
}

pub fn command(id: usize) -> Option<MenuCommand> {
    match id {
        ID_SETTINGS => Some(MenuCommand::Settings),
        ID_LOGIN => Some(MenuCommand::Login),
        ID_RESTORE => Some(MenuCommand::RestoreCaps),
        ID_QUIT => Some(MenuCommand::Quit),
        _ => None,
    }
}

unsafe fn menu_string(menu: HMENU, id: usize, text: &str, checked: bool) {
    let wide = util::wide(text);
    let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
    // SAFETY: the caller holds a live menu; the text is NUL-terminated.
    unsafe {
        AppendMenuW(menu, flags, id, wide.as_ptr());
    }
}

fn write_tip(data: &mut NOTIFYICONDATAW, tip: &str) {
    let units: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
    data.szTip[..units.len()].copy_from_slice(&units);
}

fn tray_icon() -> (windows_sys::Win32::UI::WindowsAndMessaging::HICON, bool) {
    // Windows accepts PNG-compressed icon resource bits on Vista and later;
    // fall back to the stock application icon if this build cannot decode it.
    // SAFETY: the PNG bytes are a static, live slice.
    let icon = unsafe {
        CreateIconFromResourceEx(
            STATUS_PNG_32.as_ptr(),
            STATUS_PNG_32.len() as u32,
            1,
            0x0003_0000,
            32,
            32,
            0,
        )
    };
    if !icon.is_null() {
        return (icon, true);
    }
    // SAFETY: a stock icon handle is shared and must not be destroyed.
    let icon = unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) };
    (icon, false)
}
