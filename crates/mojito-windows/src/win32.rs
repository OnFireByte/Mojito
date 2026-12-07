//! The only module allowed to touch raw Win32. Every function here is a thin,
//! safe wrapper around one `windows_sys` call; the backend calls these and
//! never writes `unsafe`. Types and constants are re-exported so call sites
//! keep using the familiar Win32 names.
//!
//! The soundness contract for this module: every handle comes from the Win32
//! creator that owns it, every string pointer comes from a NUL-terminated
//! `Vec<u16>` that outlives the call, and every out-pointer refers to a live
//! local or owned buffer. Wrappers are private to this crate, so no caller
//! outside can violate those invariants.
#![allow(non_snake_case)]
#![allow(clippy::too_many_arguments)]

pub use windows_sys::core::{BOOL, HRESULT};
pub use windows_sys::Win32::Foundation::*;
pub use windows_sys::Win32::Globalization::*;
pub use windows_sys::Win32::Graphics::Dwm::*;
pub use windows_sys::Win32::Graphics::Gdi::*;
pub use windows_sys::Win32::System::Registry::*;
pub use windows_sys::Win32::UI::Accessibility::*;
pub use windows_sys::Win32::UI::Controls::*;
pub use windows_sys::Win32::UI::HiDpi::*;
pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
pub use windows_sys::Win32::UI::Shell::*;
pub use windows_sys::Win32::UI::WindowsAndMessaging::*;

use std::sync::OnceLock;

use windows_sys::Win32 as raw;

pub fn CloseHandle(handle: HANDLE) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Foundation::CloseHandle(handle) }
}

pub fn GetLastError() -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Foundation::GetLastError() }
}

pub fn module() -> HMODULE {
    // SAFETY: a null name requests the current module.
    unsafe { raw::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) }
}

pub fn QueryPerformanceCounter() -> i64 {
    let mut value = 0;
    // SAFETY: out-pointer to a live local.
    unsafe { raw::System::Performance::QueryPerformanceCounter(&mut value) };
    value
}

pub fn QueryPerformanceFrequency() -> i64 {
    let mut value = 0;
    // SAFETY: out-pointer to a live local.
    unsafe { raw::System::Performance::QueryPerformanceFrequency(&mut value) };
    value
}

pub fn GetCurrentThreadId() -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Threading::GetCurrentThreadId() }
}

pub fn GetProcessId(process: HANDLE) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Threading::GetProcessId(process) }
}

pub fn process_path(pid: u32) -> Option<String> {
    // SAFETY: OpenProcess returns null/INVALID_HANDLE_VALUE on failure; the
    // handle is closed exactly once.
    unsafe {
        let handle = raw::System::Threading::OpenProcess(
            raw::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if handle.is_null() || handle == raw::Foundation::INVALID_HANDLE_VALUE {
            return None;
        }
        let mut buffer = vec![0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = raw::System::Threading::QueryFullProcessImageNameW(
            handle,
            raw::System::Threading::PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &mut size,
        );
        raw::Foundation::CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        Some(crate::util::from_wide(&buffer[..size as usize]))
    }
}

pub fn AttachThreadInput(attach: u32, attach_to: u32, attach_flag: BOOL) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Threading::AttachThreadInput(attach, attach_to, attach_flag) }
}

pub fn expand_environment(value: &str) -> String {
    let source = crate::util::wide(value);
    let mut buffer = vec![0u16; 1024];
    // SAFETY: source is NUL-terminated; the buffer is live and sized.
    let needed = unsafe {
        raw::System::Environment::ExpandEnvironmentStringsW(
            source.as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    };
    if needed == 0 {
        return value.to_string();
    }
    if needed as usize > buffer.len() {
        buffer.resize(needed as usize, 0);
        // SAFETY: the buffer has the size the API just reported.
        unsafe {
            raw::System::Environment::ExpandEnvironmentStringsW(
                source.as_ptr(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            );
        }
    }
    crate::util::from_wide(&buffer)
}

pub fn reg_open(root: HKEY, subkey: &str, access: REG_SAM_FLAGS) -> Option<HKEY> {
    let subkey = crate::util::wide(subkey);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: subkey is NUL-terminated; `key` is a live out-local.
    let result = unsafe {
        raw::System::Registry::RegOpenKeyExW(
            root,
            subkey.as_ptr(),
            0,
            access,
            &mut key,
        )
    };
    (result == raw::Foundation::ERROR_SUCCESS).then_some(key)
}

pub fn reg_close(key: HKEY) {
    // SAFETY: the handle comes from reg_open/RegCreateKey.
    unsafe {
        raw::System::Registry::RegCloseKey(key);
    }
}

pub fn reg_query(key: HKEY, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
    let name = crate::util::wide(name);
    let mut kind = 0u32;
    let mut size = 0u32;
    // SAFETY: a null data pointer asks for the required size.
    let first = unsafe {
        raw::System::Registry::RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if first != raw::Foundation::ERROR_SUCCESS {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    // SAFETY: `data` is exactly the size the API requested.
    let second = unsafe {
        raw::System::Registry::RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            data.as_mut_ptr(),
            &mut size,
        )
    };
    (second == raw::Foundation::ERROR_SUCCESS).then_some((kind, data))
}

pub fn reg_set(key: HKEY, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> WIN32_ERROR {
    let name = crate::util::wide(name);
    // SAFETY: `name` is NUL-terminated and `data` is a live slice.
    unsafe {
        raw::System::Registry::RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            kind,
            data.as_ptr(),
            data.len() as u32,
        )
    }
}

pub fn reg_delete(key: HKEY, name: &str) -> WIN32_ERROR {
    let name = crate::util::wide(name);
    // SAFETY: `name` is NUL-terminated.
    unsafe { raw::System::Registry::RegDeleteValueW(key, name.as_ptr()) }
}

pub fn reg_subkeys(key: HKEY) -> Vec<String> {
    let mut names = Vec::new();
    let mut index = 0;
    loop {
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: the name buffer is live and sized; optional out-pointers are null.
        let result = unsafe {
            raw::System::Registry::RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if result != raw::Foundation::ERROR_SUCCESS {
            break;
        }
        names.push(crate::util::from_wide(&name[..len as usize]));
        index += 1;
    }
    names
}

pub fn SetProcessDpiAwarenessContext(context: DPI_AWARENESS_CONTEXT) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::HiDpi::SetProcessDpiAwarenessContext(context) }
}

pub fn GetDpiForWindow(hwnd: HWND) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::HiDpi::GetDpiForWindow(hwnd) }
}

pub fn GetDpiForSystem() -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::HiDpi::GetDpiForSystem() }
}

pub fn GetKeyState(key: i32) -> i16 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::GetKeyState(key) }
}

pub fn GetKeyboardLayout(thread: u32) -> HKL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::GetKeyboardLayout(thread) }
}

pub fn GetKeyboardLayoutList() -> Vec<HKL> {
    // SAFETY: the first call asks for the count; the second fills a buffer of
    // exactly that size.
    unsafe {
        let count = raw::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(0, std::ptr::null_mut());
        if count <= 0 {
            return Vec::new();
        }
        let mut list = vec![std::ptr::null_mut(); count as usize];
        let written =
            raw::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(count, list.as_mut_ptr());
        list.truncate(written.max(0) as usize);
        list
    }
}

pub fn GetKeyboardLayoutNameW() -> String {
    let mut buffer = [0u16; 9];
    // SAFETY: the buffer has the documented KL_NAMELENGTH size.
    let ok = unsafe {
        raw::UI::Input::KeyboardAndMouse::GetKeyboardLayoutNameW(buffer.as_mut_ptr())
    };
    if ok == 0 {
        String::new()
    } else {
        crate::util::from_wide(&buffer)
    }
}

pub fn GetLocaleInfoW(locale: u32, kind: u32) -> String {
    let mut buffer = [0u16; 128];
    // SAFETY: the buffer is live and sized.
    let len = unsafe {
        raw::Globalization::GetLocaleInfoW(locale, kind, buffer.as_mut_ptr(), buffer.len() as i32)
    };
    if len <= 0 {
        String::new()
    } else {
        crate::util::from_wide(&buffer[..len as usize - 1])
    }
}

pub fn ActivateKeyboardLayout(layout: HKL, flags: ACTIVATE_KEYBOARD_LAYOUT_FLAGS) -> HKL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::ActivateKeyboardLayout(layout, flags) }
}

pub fn MapVirtualKeyExW(code: u32, map: MAP_VIRTUAL_KEY_TYPE, layout: HKL) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::MapVirtualKeyExW(code, map, layout) }
}

pub fn SendInput(inputs: &[INPUT]) -> u32 {
    // SAFETY: `inputs` is a live slice.
    unsafe {
        raw::UI::Input::KeyboardAndMouse::SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    }
}

pub fn TrackMouseEvent(event: &mut TRACKMOUSEEVENT) -> BOOL {
    // SAFETY: `event` is a live reference.
    unsafe { raw::UI::Input::KeyboardAndMouse::TrackMouseEvent(event) }
}

#[derive(Clone, Copy)]
pub struct Message {
    pub hwnd: HWND,
    pub id: u32,
    pub wparam: WPARAM,
    pub lparam: LPARAM,
}

static HUB_HANDLER: OnceLock<fn(Message) -> bool> = OnceLock::new();

pub fn create_hub_window(handler: fn(Message) -> bool) -> HWND {
    let _ = HUB_HANDLER.set(handler);
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        let module = raw::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let class = crate::util::wide("MojitoMainWindow");
        let class_ref = WNDCLASSW {
            lpfnWndProc: Some(hub_proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        raw::UI::WindowsAndMessaging::RegisterClassW(&class_ref);
        raw::UI::WindowsAndMessaging::CreateWindowExW(
            0,
            class.as_ptr(),
            crate::util::wide("Mojito").as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        )
    }
}

pub fn run_message_loop() {
    let mut message = MSG::default();
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    while unsafe { raw::UI::WindowsAndMessaging::GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
        unsafe {
            raw::UI::WindowsAndMessaging::TranslateMessage(&message);
            raw::UI::WindowsAndMessaging::DispatchMessageW(&message);
        }
    }
}

pub fn post_quit() {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::PostQuitMessage(0) };
}

unsafe extern "system" fn hub_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = HUB_HANDLER
        .get()
        .is_some_and(|handler| handler(Message { hwnd, id: message, wparam, lparam }));
    if handled {
        0
    } else {
        // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
        unsafe { raw::UI::WindowsAndMessaging::DefWindowProcW(hwnd, message, wparam, lparam) }
    }
}

static FOREGROUND: OnceLock<fn()> = OnceLock::new();

pub fn watch_foreground(handler: fn()) {
    let _ = FOREGROUND.set(handler);
    unsafe extern "system" fn callback(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        if let Some(handler) = FOREGROUND.get() {
            handler();
        }
    }
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::Accessibility::SetWinEventHook(
            raw::UI::WindowsAndMessaging::EVENT_SYSTEM_FOREGROUND,
            raw::UI::WindowsAndMessaging::EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            Some(callback),
            0,
            0,
            raw::UI::WindowsAndMessaging::WINEVENT_OUTOFCONTEXT
                | raw::UI::WindowsAndMessaging::WINEVENT_SKIPOWNPROCESS,
        );
    }
}

pub fn Shell_NotifyIconW(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> BOOL {
    // SAFETY: `data` is a live reference.
    unsafe { raw::UI::Shell::Shell_NotifyIconW(message, data) }
}

pub fn ShellExecuteExW(info: &mut SHELLEXECUTEINFOW) -> BOOL {
    // SAFETY: `info` is a live reference.
    unsafe { raw::UI::Shell::ShellExecuteExW(info) }
}

pub fn load_file_icon(path: &str) -> Option<HICON> {
    let path = crate::util::wide(path);
    let mut icon: HICON = std::ptr::null_mut();
    // SAFETY: the path is NUL-terminated; `icon` is a live out-local.
    let extracted = unsafe {
        raw::UI::WindowsAndMessaging::PrivateExtractIconsW(
            path.as_ptr(),
            0,
            64,
            64,
            &mut icon,
            std::ptr::null_mut(),
            1,
            0,
        )
    };
    if extracted > 0 && !icon.is_null() {
        return Some(icon);
    }
    let mut info = SHFILEINFOW::default();
    // SAFETY: path is NUL-terminated; `info` is a sized live local.
    let result = unsafe {
        raw::UI::Shell::SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    (result != 0 && !info.hIcon.is_null()).then_some(info.hIcon)
}

pub fn AppendMenuW(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, text: &str) -> BOOL {
    let text = crate::util::wide(text);
    // SAFETY: `text` is a NUL-terminated local buffer.
    unsafe { raw::UI::WindowsAndMessaging::AppendMenuW(menu, flags, id, text.as_ptr()) }
}

pub fn CreatePopupMenu() -> HMENU {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::CreatePopupMenu() }
}

pub fn DestroyMenu(menu: HMENU) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::DestroyMenu(menu) }
}

pub fn CreateWindowExW(
    ex_style: WINDOW_EX_STYLE,
    class: &str,
    title: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: HWND,
    menu: HMENU,
    instance: HINSTANCE,
) -> HWND {
    let class = crate::util::wide(class);
    let title = crate::util::wide(title);
    // SAFETY: class and title are NUL-terminated local buffers; no creation
    // parameter is used.
    unsafe {
        raw::UI::WindowsAndMessaging::CreateWindowExW(
            ex_style,
            class.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            parent,
            menu,
            instance,
            std::ptr::null(),
        )
    }
}

pub fn DefWindowProcW(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub fn DestroyWindow(hwnd: HWND) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::DestroyWindow(hwnd) }
}

pub fn RegisterClassW(class: &WNDCLASSW) -> u16 {
    // SAFETY: `class` is a live reference; Win32 only reads it during the call.
    unsafe { raw::UI::WindowsAndMessaging::RegisterClassW(class) }
}

pub fn DispatchMessageW(msg: &MSG) -> LRESULT {
    // SAFETY: `msg` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::DispatchMessageW(msg) }
}

pub fn TranslateMessage(msg: &MSG) -> BOOL {
    // SAFETY: `msg` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::TranslateMessage(msg) }
}

pub fn GetMessageW(msg: &mut MSG, hwnd: HWND, min: u32, max: u32) -> BOOL {
    // SAFETY: `msg` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::GetMessageW(msg, hwnd, min, max) }
}

pub fn PeekMessageW(msg: &mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> BOOL {
    // SAFETY: `msg` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::PeekMessageW(msg, hwnd, min, max, remove) }
}

pub fn PostMessageW(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::PostMessageW(hwnd, message, wparam, lparam) }
}

pub fn PostThreadMessageW(thread: u32, message: u32, wparam: WPARAM, lparam: LPARAM) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::PostThreadMessageW(thread, message, wparam, lparam) }
}

pub fn GetCursorPos(point: &mut POINT) -> BOOL {
    // SAFETY: `point` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::GetCursorPos(point) }
}

pub fn GetForegroundWindow() -> HWND {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetForegroundWindow() }
}

pub fn SetForegroundWindow(hwnd: HWND) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::SetForegroundWindow(hwnd) }
}

pub fn BringWindowToTop(hwnd: HWND) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::BringWindowToTop(hwnd) }
}

pub fn ShowWindow(hwnd: HWND, command: SHOW_WINDOW_CMD) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::ShowWindow(hwnd, command) }
}

pub fn IsIconic(hwnd: HWND) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::IsIconic(hwnd) }
}

pub fn IsWindowVisible(hwnd: HWND) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::IsWindowVisible(hwnd) }
}

pub fn GetWindow(hwnd: HWND, command: GET_WINDOW_CMD) -> HWND {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetWindow(hwnd, command) }
}

pub fn GetWindowLongW(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetWindowLongW(hwnd, index) }
}

pub fn GetWindowTextLengthW(hwnd: HWND) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetWindowTextLengthW(hwnd) }
}

pub fn GetWindowTextW(hwnd: HWND, text: &mut [u16]) -> i32 {
    // SAFETY: `text` is a live slice.
    unsafe {
        raw::UI::WindowsAndMessaging::GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32)
    }
}

pub fn GetWindowThreadProcessId(hwnd: HWND, pid: &mut u32) -> u32 {
    // SAFETY: `pid` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, pid) }
}

pub fn GetWindowRect(hwnd: HWND, rect: &mut RECT) -> BOOL {
    // SAFETY: `rect` is a live reference.
    unsafe { raw::UI::WindowsAndMessaging::GetWindowRect(hwnd, rect) }
}

pub fn FindWindowW(class: &str, title: Option<&str>) -> HWND {
    let class = crate::util::wide(class);
    let title = title.map(crate::util::wide);
    // SAFETY: the class is NUL-terminated; the title is either absent or live.
    unsafe {
        raw::UI::WindowsAndMessaging::FindWindowW(
            class.as_ptr(),
            title.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()),
        )
    }
}

pub fn InvalidateRect(hwnd: HWND, rect: Option<&RECT>, erase: BOOL) -> BOOL {
    // SAFETY: `rect` is either absent or a live reference.
    unsafe {
        raw::Graphics::Gdi::InvalidateRect(hwnd, rect.map_or(std::ptr::null(), |r| r), erase)
    }
}

pub fn SetWindowPos(
    hwnd: HWND,
    after: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    flags: SET_WINDOW_POS_FLAGS,
) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::SetWindowPos(hwnd, after, x, y, width, height, flags)
    }
}

pub fn SetLayeredWindowAttributes(
    hwnd: HWND,
    color: COLORREF,
    alpha: u8,
    flags: LAYERED_WINDOW_ATTRIBUTES_FLAGS,
) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::SetLayeredWindowAttributes(hwnd, color, alpha, flags) }
}

pub fn SetWindowRgn(hwnd: HWND, region: HRGN, redraw: BOOL) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::SetWindowRgn(hwnd, region, redraw) }
}

pub fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> HRGN {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::CreateRoundRectRgn(x1, y1, x2, y2, w, h) }
}

pub fn BeginPaint(hwnd: HWND, paint: &mut PAINTSTRUCT) -> HDC {
    // SAFETY: `paint` is a live reference.
    unsafe { raw::Graphics::Gdi::BeginPaint(hwnd, paint) }
}

pub fn EndPaint(hwnd: HWND, paint: &PAINTSTRUCT) -> BOOL {
    // SAFETY: `paint` is a live reference.
    unsafe { raw::Graphics::Gdi::EndPaint(hwnd, paint) }
}

pub fn CreateCompatibleDC(dc: HDC) -> HDC {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::CreateCompatibleDC(dc) }
}

pub fn CreateCompatibleBitmap(dc: HDC, width: i32, height: i32) -> HBITMAP {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::CreateCompatibleBitmap(dc, width, height) }
}

pub fn SelectObject(dc: HDC, object: HGDIOBJ) -> HGDIOBJ {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::SelectObject(dc, object) }
}

pub fn DeleteObject(object: HGDIOBJ) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::DeleteObject(object) }
}

pub fn DeleteDC(dc: HDC) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::DeleteDC(dc) }
}

pub fn BitBlt(
    dest: HDC,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    src: HDC,
    src_x: i32,
    src_y: i32,
    rop: ROP_CODE,
) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::BitBlt(dest, x, y, width, height, src, src_x, src_y, rop) }
}

pub fn CreateSolidBrush(color: COLORREF) -> HBRUSH {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::CreateSolidBrush(color) }
}

pub fn GetStockObject(object: GET_STOCK_OBJECT_FLAGS) -> HGDIOBJ {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::GetStockObject(object) }
}

pub fn FillRect(dc: HDC, rect: &RECT, brush: HBRUSH) -> i32 {
    // SAFETY: `rect` is a live reference.
    unsafe { raw::Graphics::Gdi::FillRect(dc, rect, brush) }
}

pub fn RoundRect(dc: HDC, left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::RoundRect(dc, left, top, right, bottom, w, h) }
}

pub fn SetTextColor(dc: HDC, color: COLORREF) -> COLORREF {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::SetTextColor(dc, color) }
}

pub fn SetBkMode(dc: HDC, mode: i32) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::SetBkMode(dc, mode) }
}

pub fn SetStretchBltMode(dc: HDC, mode: STRETCH_BLT_MODE) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::SetStretchBltMode(dc, mode) }
}

pub fn CreateFontW(
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u32,
    underline: u32,
    strike_out: u32,
    charset: u32,
    out_precision: u32,
    clip_precision: u32,
    quality: u32,
    pitch: u32,
    face: &str,
) -> HFONT {
    let face = crate::util::wide(face);
    // SAFETY: `face` is a NUL-terminated local buffer.
    unsafe {
        raw::Graphics::Gdi::CreateFontW(
            height,
            width,
            escapement,
            orientation,
            weight,
            italic,
            underline,
            strike_out,
            charset,
            out_precision,
            clip_precision,
            quality,
            pitch,
            face.as_ptr(),
        )
    }
}

pub fn DrawTextW(dc: HDC, text: &str, rect: &mut RECT, format: DRAW_TEXT_FORMAT) -> i32 {
    let text = crate::util::wide(text);
    // SAFETY: `text` is NUL-terminated and `rect` is a live reference.
    unsafe { raw::Graphics::Gdi::DrawTextW(dc, text.as_ptr(), -1, rect, format) }
}

pub fn DrawIconEx(
    dc: HDC,
    x: i32,
    y: i32,
    icon: HICON,
    width: i32,
    height: i32,
    step: u32,
    brush: HBRUSH,
    flags: DI_FLAGS,
) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::DrawIconEx(dc, x, y, icon, width, height, step, brush, flags)
    }
}

pub fn icon_pixels(icon: HICON, size: i32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = size;
    info.bmiHeader.biHeight = -size;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB as _;
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `info` describes a top-down 32-bit DIB and `bits` is a live out-local.
    let bitmap = unsafe {
        raw::Graphics::Gdi::CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        )
    };
    if bitmap.is_null() || bits.is_null() {
        DeleteDC(dc);
        return None;
    }
    let previous = SelectObject(dc, bitmap as _);
    let drawn = DrawIconEx(dc, 0, 0, icon, size, size, 0, std::ptr::null_mut(), DI_NORMAL);
    let len = (size * size * 4) as usize;
    // SAFETY: the DIB section owns `len` bytes at `bits` until DeleteObject below.
    let mut pixels = unsafe { std::slice::from_raw_parts(bits as *const u8, len) }.to_vec();
    SelectObject(dc, previous);
    DeleteObject(bitmap as _);
    DeleteDC(dc);
    if drawn == 0 {
        return None;
    }
    let has_alpha = pixels.chunks_exact(4).any(|pixel| pixel[3] != 0);
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        if !has_alpha {
            pixel[3] = 255;
        }
    }
    Some(pixels)
}

pub fn DestroyIcon(icon: HICON) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::DestroyIcon(icon) }
}

pub fn CreateIconFromResourceEx(
    bits: &[u8],
    icon: BOOL,
    version: u32,
    width: i32,
    height: i32,
    flags: IMAGE_FLAGS,
) -> HICON {
    // SAFETY: `bits` is a live slice.
    unsafe {
        raw::UI::WindowsAndMessaging::CreateIconFromResourceEx(
            bits.as_ptr(),
            bits.len() as u32,
            icon,
            version,
            width,
            height,
            flags,
        )
    }
}

pub fn LoadIconW(instance: HINSTANCE, name: u16) -> HICON {
    // SAFETY: the resource name is the integer id, not a pointer to memory.
    unsafe {
        raw::UI::WindowsAndMessaging::LoadIconW(
            instance,
            std::ptr::without_provenance(name as usize),
        )
    }
}



pub fn SetWindowsHookExW(
    hook: WINDOWS_HOOK_ID,
    proc: HOOKPROC,
    module: HINSTANCE,
    thread: u32,
) -> HHOOK {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::SetWindowsHookExW(hook, proc, module, thread) }
}

pub fn UnhookWindowsHookEx(hook: HHOOK) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::UnhookWindowsHookEx(hook) }
}

pub fn CallNextHookEx(hook: HHOOK, code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::CallNextHookEx(hook, code, wparam, lparam) }
}

pub fn GetMonitorInfoW(monitor: HMONITOR, info: &mut MONITORINFO) -> BOOL {
    // SAFETY: `info` is a live reference.
    unsafe { raw::Graphics::Gdi::GetMonitorInfoW(monitor, info) }
}

pub fn MonitorFromPoint(point: POINT, flags: MONITOR_FROM_FLAGS) -> HMONITOR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::MonitorFromPoint(point, flags) }
}

pub fn DwmSetWindowAttribute(hwnd: HWND, attribute: u32, data: &[u8]) -> HRESULT {
    // SAFETY: `data` is a live slice.
    unsafe {
        raw::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd,
            attribute,
            data.as_ptr().cast(),
            data.len() as u32,
        )
    }
}

pub fn TrackPopupMenu(
    menu: HMENU,
    flags: TRACK_POPUP_MENU_FLAGS,
    x: i32,
    y: i32,
    owner: HWND,
) -> BOOL {
    // SAFETY: the menu and owner are live handles; no rectangle filter is used.
    unsafe {
        raw::UI::WindowsAndMessaging::TrackPopupMenu(
            menu,
            flags,
            x,
            y,
            0,
            owner,
            std::ptr::null(),
        )
    }
}

pub fn enum_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
        let list = unsafe { &mut *(lparam as *mut Vec<HWND>) };
        list.push(hwnd);
        1
    }
    let mut windows = Vec::new();
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::EnumWindows(
            Some(collect),
            (&mut windows as *mut Vec<HWND>) as LPARAM,
        );
    }
    windows
}

pub struct KeyInfo {
    pub vk: u16,
    pub scan: u16,
    pub extended: bool,
    pub injected: bool,
    pub extra_info: usize,
}

pub fn key_info(lparam: LPARAM) -> KeyInfo {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
    KeyInfo {
        vk: info.vkCode as u16,
        scan: info.scanCode as u16,
        extended: info.flags & LLKHF_EXTENDED != 0,
        injected: info.flags & LLKHF_INJECTED != 0,
        extra_info: info.dwExtraInfo,
    }
}

pub fn mouse_point(lparam: LPARAM) -> POINT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
    info.pt
}

static KEY_HANDLER: OnceLock<fn(KeyInfo, bool) -> Option<bool>> = OnceLock::new();

pub fn install_keyboard_hook(handler: fn(KeyInfo, bool) -> Option<bool>) -> HHOOK {
    let _ = KEY_HANDLER.set(handler);
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::SetWindowsHookExW(
            raw::UI::WindowsAndMessaging::WH_KEYBOARD_LL,
            Some(keyboard_callback),
            raw::System::LibraryLoader::GetModuleHandleW(std::ptr::null()),
            0,
        )
    }
}

unsafe extern "system" fn keyboard_callback(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code != HC_ACTION as i32 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let up = matches!(wparam as u32, WM_KEYUP | WM_SYSKEYUP);
    if !down && !up {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let decision = KEY_HANDLER
        .get()
        .and_then(|handler| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                handler(key_info(lparam), down)
            }))
            .unwrap_or_else(|_| std::process::abort())
        });
    match decision {
        Some(false) => 1,
        _ => CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam),
    }
}
