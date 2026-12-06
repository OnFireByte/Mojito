//! The switcher overlay: one plain Win32 popup, drawn with GDI, composited by
//! the window server. It is a native window rather than a framework view so
//! the idle process stays tiny: the window exists hidden, rows are released on
//! hide, and nothing renders while it is not on screen. The window never
//! activates, so focus stays in the app the user came from until a row commits.
//!
//! A click on a row posts that row's key to the engine, so mouse and keyboard
//! drive the identical decision. A low-level mouse hook, alive only while the
//! card is visible, turns a click outside into the engine's cancel path.

use std::cell::RefCell;
use std::ptr;

use mojito_core::PhysicalKey;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, FillRect,
    GetMonitorInfoW, GetStockObject, HALFTONE, HDC, HFONT, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, NULL_PEN, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, RoundRect, SRCCOPY, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor,
    SetWindowRgn, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyWindow, DrawIconEx,
    GetCursorPos, GetWindowRect, HC_ACTION, HHOOK, HICON, HWND_TOPMOST, LWA_ALPHA, MSLLHOOKSTRUCT,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetLayeredWindowAttributes, SetWindowPos, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx,
    WH_MOUSE_LL, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::keyboard::hook;
use crate::util;

const CLASS: &str = "MojitoSwitcherOverlay";
const BASE_W: i32 = 380;
const HEADER_H: i32 = 34;
const ROW_H: i32 = 36;
const ICON: i32 = 24;
const GAP: i32 = 2;
const PAD: i32 = 12;
const ROW_INSET: i32 = 10;
const MAX_ROWS: usize = 12;

const CARD: COLORREF = rgb(28, 28, 32);
const TEXT: COLORREF = rgb(236, 236, 242);
const SECONDARY: COLORREF = rgb(158, 158, 168);
const ACCENT: COLORREF = rgb(252, 83, 58);
const ACCENT_TILE: COLORREF = rgb(64, 32, 27);
const TRACK: COLORREF = rgb(52, 52, 60);
const HOVER: COLORREF = rgb(44, 44, 51);
const HAIRLINE: COLORREF = rgb(74, 74, 84);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Pinned,
    Live,
}

/// Display-ready row. The badge is the glyph of its key; `key` is what a click
/// presses, and a row without one is not clickable.
#[derive(Clone)]
pub struct Row {
    pub key: Option<PhysicalKey>,
    pub badge: Option<char>,
    pub name: String,
    pub windows: Option<u8>,
    pub icon: Option<HICON>,
}

#[derive(Clone, Copy)]
struct Metrics {
    w: i32,
    header_h: i32,
    row_h: i32,
    gap: i32,
    pad: i32,
    icon: i32,
    row_inset: i32,
}

impl Metrics {
    fn new(scale: f32) -> Self {
        let s = |n: i32| ((n as f32 * scale).round() as i32).max(1);
        Self {
            w: s(BASE_W),
            header_h: s(HEADER_H),
            row_h: s(ROW_H),
            gap: s(GAP),
            pad: s(PAD),
            icon: s(ICON),
            row_inset: s(ROW_INSET),
        }
    }

    fn row_top(self, index: usize) -> i32 {
        self.pad + self.header_h + index as i32 * (self.row_h + self.gap)
    }

    fn height(self, rows: usize) -> i32 {
        let shown = rows.min(MAX_ROWS);
        let gaps = shown.saturating_sub(1) as i32 * self.gap;
        let footer = if rows > MAX_ROWS { self.row_h } else { 0 };
        (self.header_h + self.pad + shown as i32 * self.row_h + gaps + footer + self.pad)
            .max(self.header_h + self.pad + self.row_h + self.pad)
    }

    fn radius(self) -> i32 {
        ((22.0 * (self.pad as f32 / PAD as f32)).round() as i32).max(8)
    }
}

struct Fonts {
    body: HFONT,
    section: HFONT,
    mono: HFONT,
    initial: HFONT,
    scale: f32,
}

impl Fonts {
    fn new(scale: f32) -> Self {
        Self {
            body: font(scale, 14.0, FW_NORMAL, "Segoe UI"),
            section: font(scale, 12.0, FW_SEMIBOLD, "Segoe UI"),
            mono: font(scale, 11.0, FW_SEMIBOLD, "Consolas"),
            initial: font(scale, 13.0, FW_SEMIBOLD, "Segoe UI"),
            scale,
        }
    }

    fn sync(&mut self, scale: f32) {
        if (self.scale - scale).abs() < 0.01 {
            return;
        }
        *self = Self::new(scale);
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.body, self.section, self.mono, self.initial] {
            // SAFETY: each font was created by CreateFontW.
            unsafe {
                DeleteObject(font);
            }
        }
    }
}

fn font(scale: f32, points: f32, weight: u32, face: &str) -> HFONT {
    let height = -((points * scale).round() as i32).max(1);
    let face = util::wide(face);
    // SAFETY: a NUL-terminated face name and plain metric arguments.
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }
}

struct OverlayState {
    hwnd: HWND,
    module: isize,
    rows: Vec<Row>,
    mode: Mode,
    hover: Option<usize>,
    metrics: Metrics,
    fonts: Fonts,
    mouse_hook: HHOOK,
    mouse_tracking: bool,
}

thread_local! {
    static OVERLAY: RefCell<Option<OverlayState>> = const { RefCell::new(None) };
}

pub struct Switcher {
    hwnd: HWND,
}

impl Switcher {
    pub fn create() -> Self {
        // SAFETY: standard window-class registration; the class name buffer
        // only needs to live for the call.
        unsafe {
            let module = GetModuleHandleW(ptr::null());
            let class = util::wide(CLASS);
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module,
                hIcon: ptr::null_mut(),
                hCursor: ptr::null_mut(),
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let title = util::wide("Mojito");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                BASE_W,
                HEADER_H + 2 * PAD + ROW_H,
                ptr::null_mut(),
                ptr::null_mut(),
                module,
                ptr::null(),
            );
            assert!(!hwnd.is_null(), "could not create the switcher window");
            SetLayeredWindowAttributes(hwnd, 0, 247, LWA_ALPHA);
            // The window region is the shape. Tell DWM not to add its own,
            // smaller-radius frame: otherwise its rounded border shows through
            // inside the region as a dark, less-rounded outline.
            let no_round = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&no_round as *const i32).cast(),
                size_of::<i32>() as u32,
            );
            let no_border = DWMWA_COLOR_NONE;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&no_border as *const u32).cast(),
                size_of::<u32>() as u32,
            );
            let dark = 1i32;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&dark as *const i32).cast(),
                size_of::<i32>() as u32,
            );
            let scale = dpi_scale(hwnd);
            OVERLAY.with_borrow_mut(|slot| {
                *slot = Some(OverlayState {
                    hwnd,
                    module: module as isize,
                    rows: Vec::new(),
                    mode: Mode::Pinned,
                    hover: None,
                    metrics: Metrics::new(scale),
                    fonts: Fonts::new(scale),
                    mouse_hook: ptr::null_mut(),
                    mouse_tracking: false,
                });
            });
            Self { hwnd }
        }
    }

    pub fn show(&mut self, mode: Mode, rows: Vec<Row>) {
        OVERLAY.with_borrow_mut(|slot| {
            let Some(state) = slot.as_mut() else { return };
            let scale = dpi_scale(state.hwnd);
            state.metrics = Metrics::new(scale);
            state.fonts.sync(scale);
            state.mode = mode;
            state.rows = rows;
            state.hover = None;
            let metrics = state.metrics;
            let height = metrics.height(state.rows.len());
            let (x, y) = placement(metrics.w, height);
            // SAFETY: the handles are live and owned by this thread.
            unsafe {
                let region = CreateRoundRectRgn(
                    0,
                    0,
                    metrics.w + 1,
                    height + 1,
                    metrics.radius() * 2,
                    metrics.radius() * 2,
                );
                SetWindowRgn(state.hwnd, region, 1);
                SetWindowPos(
                    state.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    metrics.w,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                ShowWindow(state.hwnd, SW_SHOWNOACTIVATE);
                InvalidateRect(state.hwnd, ptr::null(), 1);
            }
            install_mouse_hook(state);
        });
    }

    pub fn hide(&mut self) {
        OVERLAY.with_borrow_mut(|slot| {
            let Some(state) = slot.as_mut() else { return };
            uninstall_mouse_hook(state);
            // SAFETY: hiding this thread's window; rows are released below.
            unsafe {
                ShowWindow(state.hwnd, SW_HIDE);
            }
            state.rows.clear();
            state.hover = None;
            state.mouse_tracking = false;
        });
    }

    /// The macOS card fades; Windows hides instantly. A hidden window renders
    /// nothing, which is the entire idle-cost requirement.
    pub fn fade_out(&mut self, _duration: std::time::Duration) {
        self.hide();
    }

    /// Release the window and GDI objects. Called on quit, after the message
    /// loop stops.
    pub fn destroy(&mut self) {
        self.hide();
        if !self.hwnd.is_null() {
            // SAFETY: destroying the window this object owns.
            unsafe {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = ptr::null_mut();
        }
        OVERLAY.with_borrow_mut(|slot| *slot = None);
    }
}

impl Drop for Switcher {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            self.destroy();
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => OVERLAY.with_borrow(|slot| {
            if let Some(state) = slot.as_ref()
                && state.hwnd == hwnd
            {
                paint(state);
                return 1;
            }
            0
        }),
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            update_hover(hwnd, lparam);
            0
        }
        WM_MOUSELEAVE => {
            OVERLAY.with_borrow_mut(|slot| {
                if let Some(state) = slot.as_mut() {
                    state.hover = None;
                    state.mouse_tracking = false;
                    // SAFETY: invalidating this window.
                    unsafe {
                        InvalidateRect(hwnd, ptr::null(), 1);
                    }
                }
            });
            0
        }
        WM_LBUTTONUP => {
            click(hwnd, lparam);
            0
        }
        _ => {
            // SAFETY: default handling for every message not custom-drawn.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

fn update_hover(hwnd: HWND, lparam: LPARAM) {
    let x = (lparam as i32) & 0xFFFF;
    let y = ((lparam as i32) >> 16) & 0xFFFF;
    OVERLAY.with_borrow_mut(|slot| {
        let Some(state) = slot.as_mut() else { return };
        let hover = state.row_at(x, y);
        let changed = hover != state.hover;
        state.hover = hover;
        let track = !state.mouse_tracking;
        state.mouse_tracking = true;
        // SAFETY: tracking this window's mouse-leave notification.
        unsafe {
            if track {
                let mut event = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut event);
            }
            if changed {
                InvalidateRect(hwnd, ptr::null(), 1);
            }
        }
    });
}

fn click(hwnd: HWND, lparam: LPARAM) {
    let x = (lparam as i32) & 0xFFFF;
    let y = ((lparam as i32) >> 16) & 0xFFFF;
    let key = OVERLAY.with_borrow(|slot| {
        let state = slot.as_ref()?;
        if state.hwnd != hwnd {
            return None;
        }
        let row = state.row_at(x, y)?;
        state.rows.get(row)?.key
    });
    if let Some(key) = key {
        hook::post_key(key, true);
        hook::post_key(key, false);
    }
}

impl OverlayState {
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let m = self.metrics;
        if x < m.pad || x > m.w - m.pad {
            return None;
        }
        for index in 0..self.rows.len().min(MAX_ROWS) {
            let top = m.row_top(index);
            if y >= top && y < top + m.row_h {
                return Some(index);
            }
        }
        None
    }
}

fn paint(state: &OverlayState) {
    let m = state.metrics;
    let height = m.height(state.rows.len());
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: BeginPaint/EndPaint bracket every GDI call on this HDC.
    unsafe {
        let hdc = BeginPaint(state.hwnd, &mut paint);
        let memory = CreateCompatibleDC(hdc);
        // Smooth downscale for the 64 px icon source; without halftone the
        // shell icon turns blocky at high DPI.
        SetStretchBltMode(memory, HALFTONE);
        let bitmap = CreateCompatibleBitmap(hdc, m.w, height);
        let old_bitmap = SelectObject(memory, bitmap);

        let background = CreateSolidBrush(CARD);
        let rect = RECT {
            left: 0,
            top: 0,
            right: m.w,
            bottom: height,
        };
        FillRect(memory, &rect, background);
        DeleteObject(background);

        draw_header(memory, state, height);
        for (index, row) in state.rows.iter().take(MAX_ROWS).enumerate() {
            draw_row(memory, state, index, row);
        }
        if state.rows.is_empty() {
            draw_note(memory, state, 0, "No apps to show");
        } else if state.rows.len() > MAX_ROWS {
            draw_note(
                memory,
                state,
                MAX_ROWS,
                &format!("+{} more", state.rows.len() - MAX_ROWS),
            );
        }

        BitBlt(hdc, 0, 0, m.w, height, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old_bitmap);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(state.hwnd, &paint);
    }
}

fn draw_header(hdc: HDC, state: &OverlayState, _height: i32) {
    let m = state.metrics;
    let title = match state.mode {
        Mode::Pinned => "Pinned apps",
        Mode::Live => "Open apps",
    };
    let rect = RECT {
        left: m.pad + m.row_inset / 2,
        top: m.pad,
        right: m.w - m.pad,
        bottom: m.pad + m.header_h,
    };
    text(hdc, title, state.fonts.section, SECONDARY, rect, DT_LEFT);

    let chip_w = (26.0 * (m.pad as f32 / PAD as f32)).round() as i32;
    let chip_h = (18.0 * (m.pad as f32 / PAD as f32)).round() as i32;
    let chip = RECT {
        left: m.w - m.pad - chip_w,
        top: m.pad + (m.header_h - chip_h) / 2,
        right: m.w - m.pad,
        bottom: m.pad + (m.header_h - chip_h) / 2 + chip_h,
    };
    round_rect(hdc, chip, HAIRLINE, chip_h / 2);
    text(hdc, "esc", state.fonts.mono, SECONDARY, chip, DT_CENTER);
}

fn draw_row(hdc: HDC, state: &OverlayState, index: usize, row: &Row) {
    let m = state.metrics;
    let top = m.row_top(index);
    let band = RECT {
        left: m.pad,
        top,
        right: m.w - m.pad,
        bottom: top + m.row_h,
    };
    if state.hover == Some(index) && row.key.is_some() {
        round_rect(hdc, band, HOVER, m.row_inset / 2);
    }

    let tile_top = top + (m.row_h - m.icon) / 2;
    let badge = row
        .badge
        .map_or_else(|| "·".to_string(), |c| c.to_uppercase().collect());
    let badge_rect = RECT {
        left: m.pad + m.row_inset,
        top: tile_top,
        right: m.pad + m.row_inset + m.icon,
        bottom: tile_top + m.icon,
    };
    round_rect(hdc, badge_rect, ACCENT_TILE, m.icon / 4);
    text(hdc, &badge, state.fonts.mono, ACCENT, badge_rect, DT_CENTER);

    let icon_left = badge_rect.right + m.row_inset;
    match row.icon {
        Some(icon) if !icon.is_null() => {
            // SAFETY: the cached HICON is live for this process lifetime.
            unsafe {
                DrawIconEx(
                    hdc,
                    icon_left,
                    tile_top,
                    icon,
                    m.icon,
                    m.icon,
                    0,
                    ptr::null_mut(),
                    DI_NORMAL,
                );
            }
        }
        _ => {
            let initial = row
                .name
                .chars()
                .next()
                .map_or('?', |c| c.to_uppercase().next().unwrap_or(c));
            let rect = RECT {
                left: icon_left,
                top: tile_top,
                right: icon_left + m.icon,
                bottom: tile_top + m.icon,
            };
            round_rect(hdc, rect, ACCENT_TILE, m.icon / 4);
            text(
                hdc,
                &initial.to_string(),
                state.fonts.initial,
                ACCENT,
                rect,
                DT_CENTER,
            );
        }
    }

    let mut name_right = m.w - m.pad - m.row_inset;
    if let Some(count) = row.windows.filter(|n| *n > 1) {
        let chip_w = m.icon;
        let chip = RECT {
            left: name_right - chip_w,
            top: top + (m.row_h - m.icon / 2) / 2,
            right: name_right,
            bottom: top + (m.row_h - m.icon / 2) / 2 + m.icon / 2,
        };
        round_rect(hdc, chip, TRACK, m.icon / 6);
        text(
            hdc,
            &format!("×{count}"),
            state.fonts.mono,
            SECONDARY,
            chip,
            DT_CENTER,
        );
        name_right = chip.left - m.row_inset;
    }

    let name_left = icon_left + m.icon + m.row_inset;
    let name = RECT {
        left: name_left,
        top,
        right: name_right,
        bottom: top + m.row_h,
    };
    text(hdc, &row.name, state.fonts.body, TEXT, name, DT_LEFT);
}

fn draw_note(hdc: HDC, state: &OverlayState, index: usize, note: &str) {
    let m = state.metrics;
    let top = m.row_top(index);
    let rect = RECT {
        left: m.pad + m.row_inset,
        top,
        right: m.w - m.pad - m.row_inset,
        bottom: top + m.row_h,
    };
    text(hdc, note, state.fonts.body, SECONDARY, rect, DT_LEFT);
}

fn text(hdc: HDC, value: &str, font: HFONT, color: COLORREF, mut rect: RECT, format: u32) {
    let wide = util::wide(value);
    // SAFETY: font and HDC are live for the duration of the paint, and the
    // text buffer is NUL-terminated.
    unsafe {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, color);
        SetBkMode(hdc, TRANSPARENT as i32);
        DrawTextW(
            hdc,
            wide.as_ptr(),
            -1,
            &mut rect,
            format | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(hdc, old);
    }
}

fn round_rect(hdc: HDC, rect: RECT, color: COLORREF, radius: i32) {
    // SAFETY: brushes/pens are created and restored within the call.
    unsafe {
        let brush = CreateSolidBrush(color);
        let pen = GetStockObject(NULL_PEN);
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, pen);
        RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(brush);
    }
}

fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = {
        let value = unsafe { GetDpiForWindow(hwnd) };
        if value == 0 {
            let system = unsafe { GetDpiForSystem() };
            if system == 0 { 96 } else { system }
        } else {
            value
        }
    };
    dpi as f32 / 96.0
}

fn placement(width: i32, height: i32) -> (i32, i32) {
    // SAFETY: ordinary cursor/monitor queries with local out-structures.
    unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return (0, 0);
        }
        let work = info.rcWork;
        let x = work.left + ((work.right - work.left) - width) / 2;
        let y = work.top + ((work.bottom - work.top) - height) / 2;
        (x, y)
    }
}

fn install_mouse_hook(state: &mut OverlayState) {
    if !state.mouse_hook.is_null() {
        return;
    }
    // SAFETY: a low-level mouse hook on this thread; the module handle is the
    // one the window class was registered with.
    let hook = unsafe {
        SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(mouse_proc),
            state.module as *mut core::ffi::c_void,
            0,
        )
    };
    state.mouse_hook = hook;
}

fn uninstall_mouse_hook(state: &mut OverlayState) {
    if state.mouse_hook.is_null() {
        return;
    }
    // SAFETY: the hook was installed by this function on this thread.
    unsafe {
        UnhookWindowsHookEx(state.mouse_hook);
    }
    state.mouse_hook = ptr::null_mut();
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam as u32 == WM_LBUTTONDOWN {
        // SAFETY: low-level mouse hooks deliver MSLLHOOKSTRUCT on HC_ACTION.
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let hwnd = OVERLAY.with_borrow(|slot| slot.as_ref().map(|state| state.hwnd));
        if let Some(hwnd) = hwnd {
            let mut rect = RECT::default();
            // SAFETY: reading this window's screen rectangle.
            unsafe {
                GetWindowRect(hwnd, &mut rect);
            }
            let inside = info.pt.x >= rect.left
                && info.pt.x < rect.right
                && info.pt.y >= rect.top
                && info.pt.y < rect.bottom;
            if !inside {
                hook::post_cancel();
                return 1;
            }
        }
    }
    let hook = OVERLAY.with_borrow(|slot| slot.as_ref().map(|state| state.mouse_hook));
    let handle = hook.unwrap_or(ptr::null_mut());
    // SAFETY: forwarding to the next mouse hook.
    unsafe { CallNextHookEx(handle, code, wparam, lparam) }
}
