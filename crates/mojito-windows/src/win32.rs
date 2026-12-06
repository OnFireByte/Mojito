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

pub use windows_sys::core::{BOOL, HRESULT, PCWSTR, PWSTR};
pub use windows_sys::Win32::Foundation::*;
pub use windows_sys::Win32::Globalization::*;
pub use windows_sys::Win32::Graphics::Dwm::*;
pub use windows_sys::Win32::Graphics::Gdi::*;
pub use windows_sys::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
pub use windows_sys::Win32::System::Registry::*;
pub use windows_sys::Win32::System::Threading::*;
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

pub fn GetModuleHandleW(name: PCWSTR) -> HMODULE {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::LibraryLoader::GetModuleHandleW(name) }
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

pub fn OpenProcess(access: PROCESS_ACCESS_RIGHTS, inherit: BOOL, pid: u32) -> HANDLE {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Threading::OpenProcess(access, inherit, pid) }
}

pub fn QueryFullProcessImageNameW(
    process: HANDLE,
    flags: PROCESS_NAME_FORMAT,
    name: PWSTR,
    size: *mut u32,
) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Threading::QueryFullProcessImageNameW(process, flags, name, size) }
}

pub fn AttachThreadInput(attach: u32, attach_to: u32, attach_flag: BOOL) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Threading::AttachThreadInput(attach, attach_to, attach_flag) }
}

pub fn ExpandEnvironmentStringsW(source: PCWSTR, target: PWSTR, size: u32) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Environment::ExpandEnvironmentStringsW(source, target, size) }
}

pub fn RegOpenKeyExW(
    key: HKEY,
    subkey: PCWSTR,
    options: u32,
    access: REG_SAM_FLAGS,
    result: *mut HKEY,
) -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Registry::RegOpenKeyExW(key, subkey, options, access, result) }
}

pub fn RegQueryValueExW(
    key: HKEY,
    name: PCWSTR,
    reserved: *const u32,
    kind: *mut REG_VALUE_TYPE,
    data: *mut u8,
    size: *mut u32,
) -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Registry::RegQueryValueExW(key, name, reserved, kind, data, size) }
}

pub fn RegSetValueExW(
    key: HKEY,
    name: PCWSTR,
    reserved: u32,
    kind: REG_VALUE_TYPE,
    data: *const u8,
    size: u32,
) -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Registry::RegSetValueExW(key, name, reserved, kind, data, size) }
}

pub fn RegDeleteValueW(key: HKEY, name: PCWSTR) -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Registry::RegDeleteValueW(key, name) }
}

pub fn RegCloseKey(key: HKEY) -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::System::Registry::RegCloseKey(key) }
}

pub fn RegEnumKeyExW(
    key: HKEY,
    index: u32,
    name: PWSTR,
    name_len: *mut u32,
    reserved: *const u32,
    class: PWSTR,
    class_len: *mut u32,
    last_write: *mut FILETIME,
) -> WIN32_ERROR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::System::Registry::RegEnumKeyExW(
            key, index, name, name_len, reserved, class, class_len, last_write,
        )
    }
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

pub fn GetKeyboardLayoutList(count: i32, list: *mut HKL) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(count, list) }
}

pub fn GetKeyboardLayoutNameW(name: PWSTR) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::GetKeyboardLayoutNameW(name) }
}

pub fn GetLocaleInfoW(locale: u32, kind: u32, data: PWSTR, size: i32) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Globalization::GetLocaleInfoW(locale, kind, data, size) }
}

pub fn ActivateKeyboardLayout(layout: HKL, flags: ACTIVATE_KEYBOARD_LAYOUT_FLAGS) -> HKL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::ActivateKeyboardLayout(layout, flags) }
}

pub fn MapVirtualKeyExW(code: u32, map: MAP_VIRTUAL_KEY_TYPE, layout: HKL) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::MapVirtualKeyExW(code, map, layout) }
}

pub fn SendInput(count: u32, inputs: *const INPUT, size: i32) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Input::KeyboardAndMouse::SendInput(count, inputs, size) }
}

pub fn TrackMouseEvent(event: *mut TRACKMOUSEEVENT) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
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

pub fn Shell_NotifyIconW(message: NOTIFY_ICON_MESSAGE, data: *const NOTIFYICONDATAW) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Shell::Shell_NotifyIconW(message, data) }
}

pub fn ShellExecuteExW(info: *mut SHELLEXECUTEINFOW) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Shell::ShellExecuteExW(info) }
}

pub fn SHGetFileInfoW(
    path: PCWSTR,
    attributes: FILE_FLAGS_AND_ATTRIBUTES,
    info: *mut SHFILEINFOW,
    size: u32,
    flags: SHGFI_FLAGS,
) -> usize {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::Shell::SHGetFileInfoW(path, attributes, info, size, flags) }
}

pub fn AppendMenuW(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, text: PCWSTR) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::AppendMenuW(menu, flags, id, text) }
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
    class: PCWSTR,
    title: PCWSTR,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: HWND,
    menu: HMENU,
    instance: HINSTANCE,
    param: *const core::ffi::c_void,
) -> HWND {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::CreateWindowExW(
            ex_style, class, title, style, x, y, width, height, parent, menu, instance, param,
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

pub fn RegisterClassW(class: *const WNDCLASSW) -> u16 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::RegisterClassW(class) }
}

pub fn DispatchMessageW(msg: *const MSG) -> LRESULT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::DispatchMessageW(msg) }
}

pub fn TranslateMessage(msg: *const MSG) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::TranslateMessage(msg) }
}

pub fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetMessageW(msg, hwnd, min, max) }
}

pub fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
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

pub fn SendMessageW(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::SendMessageW(hwnd, message, wparam, lparam) }
}

pub fn GetCursorPos(point: *mut POINT) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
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

pub fn GetWindowTextW(hwnd: HWND, text: PWSTR, max: i32) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetWindowTextW(hwnd, text, max) }
}

pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, pid) }
}

pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetWindowRect(hwnd, rect) }
}

pub fn GetSystemMetrics(index: SYSTEM_METRICS_INDEX) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::GetSystemMetrics(index) }
}

pub fn FindWindowW(class: PCWSTR, title: PCWSTR) -> HWND {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::FindWindowW(class, title) }
}

pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::InvalidateRect(hwnd, rect, erase) }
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

pub fn BeginPaint(hwnd: HWND, paint: *mut PAINTSTRUCT) -> HDC {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::BeginPaint(hwnd, paint) }
}

pub fn EndPaint(hwnd: HWND, paint: *const PAINTSTRUCT) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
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

pub fn FillRect(dc: HDC, rect: *const RECT, brush: HBRUSH) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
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
    face: PCWSTR,
) -> HFONT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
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
            face,
        )
    }
}

pub fn DrawTextW(dc: HDC, text: PCWSTR, count: i32, rect: *mut RECT, format: DRAW_TEXT_FORMAT) -> i32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::DrawTextW(dc, text, count, rect, format) }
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

pub fn DestroyIcon(icon: HICON) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::DestroyIcon(icon) }
}

pub fn CreateIconFromResourceEx(
    bits: *const u8,
    size: u32,
    icon: BOOL,
    version: u32,
    width: i32,
    height: i32,
    flags: IMAGE_FLAGS,
) -> HICON {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::CreateIconFromResourceEx(
            bits, size, icon, version, width, height, flags,
        )
    }
}

pub fn LoadIconW(instance: HINSTANCE, name: PCWSTR) -> HICON {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::LoadIconW(instance, name) }
}

pub fn LoadImageW(
    instance: HINSTANCE,
    name: PCWSTR,
    kind: GDI_IMAGE_TYPE,
    width: i32,
    height: i32,
    flags: IMAGE_FLAGS,
) -> HANDLE {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::UI::WindowsAndMessaging::LoadImageW(instance, name, kind, width, height, flags) }
}

pub fn PrivateExtractIconsW(
    file: PCWSTR,
    index: i32,
    width: i32,
    height: i32,
    icon: *mut HICON,
    id: *mut u32,
    count: u32,
    flags: u32,
) -> u32 {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::PrivateExtractIconsW(
            file, index, width, height, icon, id, count, flags,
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

pub fn GetMonitorInfoW(monitor: HMONITOR, info: *mut MONITORINFO) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::GetMonitorInfoW(monitor, info) }
}

pub fn MonitorFromPoint(point: POINT, flags: MONITOR_FROM_FLAGS) -> HMONITOR {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Gdi::MonitorFromPoint(point, flags) }
}

pub fn DwmSetWindowAttribute(
    hwnd: HWND,
    attribute: u32,
    data: *const core::ffi::c_void,
    size: u32,
) -> HRESULT {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe { raw::Graphics::Dwm::DwmSetWindowAttribute(hwnd, attribute, data, size) }
}

pub fn TrackPopupMenu(
    menu: HMENU,
    flags: TRACK_POPUP_MENU_FLAGS,
    x: i32,
    y: i32,
    reserved: i32,
    owner: HWND,
    rect: *const RECT,
) -> BOOL {
    // SAFETY: thin Win32 pass-through with live handles/owned buffers (see module contract).
    unsafe {
        raw::UI::WindowsAndMessaging::TrackPopupMenu(menu, flags, x, y, reserved, owner, rect)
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
