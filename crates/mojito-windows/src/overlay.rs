//! The switcher overlay: one native popup, GDI-drawn and hidden when idle.
//! It never activates; a click posts the row's key to the engine.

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
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyWindow, DrawIconEx, GetCursorPos, HICON,
    HWND_TOPMOST, LWA_ALPHA, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, WM_ERASEBKGND,
    WM_LBUTTONUP, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::keyboard;
use crate::win;

const CLASS: &str = "MojitoSwitcherOverlay";
const W: i32 = 380;
const ROW: i32 = 36;
const ICON: i32 = 24;
const GAP: i32 = 2;
const PAD: i32 = 12;
const INSET: i32 = 10;
const MAX_ROWS: usize = 12;

const CARD: COLORREF = rgb(28, 28, 32);
const TEXT: COLORREF = rgb(236, 236, 242);
const MUTED: COLORREF = rgb(158, 158, 168);
const ACCENT: COLORREF = rgb(252, 83, 58);
const TILE: COLORREF = rgb(64, 32, 27);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone)]
pub struct Row {
    pub key: Option<PhysicalKey>,
    pub badge: Option<char>,
    pub name: String,
    pub icon: Option<HICON>,
}

#[derive(Clone, Copy)]
struct Metrics {
    w: i32,
    row: i32,
    gap: i32,
    pad: i32,
    icon: i32,
    inset: i32,
}

impl Metrics {
    fn new(scale: f32) -> Self {
        let s = |n: i32| ((n as f32 * scale).round() as i32).max(1);
        Self {
            w: s(W),
            row: s(ROW),
            gap: s(GAP),
            pad: s(PAD),
            icon: s(ICON),
            inset: s(INSET),
        }
    }

    fn top(self, index: usize) -> i32 {
        self.pad + index as i32 * (self.row + self.gap)
    }

    fn height(self, rows: usize) -> i32 {
        let shown = rows.min(MAX_ROWS) as i32;
        (self.pad * 2 + shown * self.row + shown.saturating_sub(1) * self.gap)
            .max(self.row + self.pad * 2)
    }

    fn radius(self) -> i32 {
        (self.pad * 22 / PAD).max(8)
    }
}

struct Fonts {
    body: HFONT,
    mono: HFONT,
    initial: HFONT,
}

impl Fonts {
    fn new(scale: f32) -> Self {
        Self {
            body: font(scale, 14.0, FW_NORMAL, "Segoe UI"),
            mono: font(scale, 11.0, FW_SEMIBOLD, "Consolas"),
            initial: font(scale, 13.0, FW_SEMIBOLD, "Segoe UI"),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.body, self.mono, self.initial] {
            sys! {
                DeleteObject(font);
            }
        }
    }
}

fn font(scale: f32, points: f32, weight: u32, face: &str) -> HFONT {
    let height = -((points * scale).round() as i32).max(1);
    let face = win::wide(face);
    sys! {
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

struct State {
    hwnd: HWND,
    rows: Vec<Row>,
    metrics: Metrics,
    fonts: Fonts,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct Switcher {
    hwnd: HWND,
}

impl Switcher {
    pub fn create() -> Self {
        sys! {
            let module = win::module();
            let class = win::wide(CLASS);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let title = win::wide("Mojito");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                W,
                ROW + 2 * PAD,
                ptr::null_mut(),
                ptr::null_mut(),
                module,
                ptr::null(),
            );
            assert!(!hwnd.is_null(), "could not create switcher window");
            SetLayeredWindowAttributes(hwnd, 0, 247, LWA_ALPHA);
            let no_round = DWMWCP_DONOTROUND;
            let no_border = DWMWA_COLOR_NONE;
            let dark = 1i32;
            let attributes: [(u32, *const core::ffi::c_void); 3] = [
                (
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    (&no_round as *const i32).cast(),
                ),
                (DWMWA_BORDER_COLOR as u32, (&no_border as *const u32).cast()),
                (
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&dark as *const i32).cast(),
                ),
            ];
            for (attribute, data) in attributes {
                DwmSetWindowAttribute(hwnd, attribute, data, size_of::<i32>() as u32);
            }
            let scale = dpi(hwnd);
            STATE.with_borrow_mut(|slot| {
                *slot = Some(State {
                    hwnd,
                    rows: Vec::new(),
                    metrics: Metrics::new(scale),
                    fonts: Fonts::new(scale),
                })
            });
            Self { hwnd }
        }
    }

    pub fn show(&mut self, rows: Vec<Row>) {
        STATE.with_borrow_mut(|slot| {
            let Some(state) = slot.as_mut() else { return };
            let scale = dpi(state.hwnd);
            state.metrics = Metrics::new(scale);
            state.rows = rows;
            let m = state.metrics;
            let height = m.height(state.rows.len());
            let (x, y) = placement(m.w, height);
            sys! {
                let region =
                    CreateRoundRectRgn(0, 0, m.w + 1, height + 1, m.radius() * 2, m.radius() * 2);
                SetWindowRgn(state.hwnd, region, 1);
                SetWindowPos(
                    state.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    m.w,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                ShowWindow(state.hwnd, SW_SHOWNOACTIVATE);
                InvalidateRect(state.hwnd, ptr::null(), 1);
            }
        });
    }

    pub fn hide(&mut self) {
        STATE.with_borrow_mut(|slot| {
            let Some(state) = slot.as_mut() else { return };
            sys! {
                ShowWindow(state.hwnd, SW_HIDE);
            }
            state.rows.clear();
        });
    }

    pub fn fade_out(&mut self, _: std::time::Duration) {
        self.hide();
    }

    pub fn destroy(&mut self) {
        self.hide();
        if !self.hwnd.is_null() {
            sys! {
                DestroyWindow(self.hwnd);
            }
            self.hwnd = ptr::null_mut();
        }
        STATE.with_borrow_mut(|slot| *slot = None);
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
        WM_PAINT => {
            STATE.with_borrow(|slot| {
                if let Some(state) = slot.as_ref() {
                    paint(state);
                }
            });
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONUP => {
            let x = (lparam as i32) & 0xFFFF;
            let y = ((lparam as i32) >> 16) & 0xFFFF;
            let key = STATE.with_borrow(|slot| {
                let state = slot.as_ref()?;
                let index = state.row_at(x, y)?;
                state.rows.get(index)?.key
            });
            if let Some(key) = key {
                keyboard::post_key(key, true);
                keyboard::post_key(key, false);
            }
            0
        }
        _ => sys! { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

impl State {
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        row_at(self.metrics, self.rows.len(), x, y)
    }
}

fn row_at(metrics: Metrics, rows: usize, x: i32, y: i32) -> Option<usize> {
    let m = metrics;
    if x < m.pad || x > m.w - m.pad {
        return None;
    }
    (0..rows.min(MAX_ROWS)).find(|index| {
        let top = m.top(*index);
        (top..top + m.row).contains(&y)
    })
}

fn paint(state: &State) {
    let m = state.metrics;
    let height = m.height(state.rows.len());
    sys! {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(state.hwnd, &mut ps);
        let memory = CreateCompatibleDC(hdc);
        SetStretchBltMode(memory, HALFTONE);
        let bitmap = CreateCompatibleBitmap(hdc, m.w, height);
        let old = SelectObject(memory, bitmap);
        let bg = CreateSolidBrush(CARD);
        FillRect(
            memory,
            &RECT {
                left: 0,
                top: 0,
                right: m.w,
                bottom: height,
            },
            bg,
        );
        DeleteObject(bg);
        for (index, row) in state.rows.iter().take(MAX_ROWS).enumerate() {
            draw_row(memory, state, index, row);
        }
        if state.rows.is_empty() {
            let rect = RECT {
                left: m.pad,
                top: m.pad,
                right: m.w - m.pad,
                bottom: m.pad + m.row,
            };
            text(
                memory,
                "No apps to show",
                state.fonts.body,
                MUTED,
                rect,
                DT_LEFT,
            );
        }
        BitBlt(hdc, 0, 0, m.w, height, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(state.hwnd, &ps);
    }
}

fn draw_row(hdc: HDC, state: &State, index: usize, row: &Row) {
    let m = state.metrics;
    let top = m.top(index);
    let tile = RECT {
        left: m.pad + m.inset,
        top: top + (m.row - m.icon) / 2,
        right: m.pad + m.inset + m.icon,
        bottom: top + (m.row - m.icon) / 2 + m.icon,
    };
    let badge: String = row
        .badge
        .map_or_else(|| "·".to_string(), |c| c.to_uppercase().collect());
    round_rect(hdc, tile, TILE, m.icon / 4);
    text(hdc, &badge, state.fonts.mono, ACCENT, tile, DT_CENTER);

    let icon_left = tile.right + m.inset;
    match row.icon {
        Some(icon) if !icon.is_null() => sys! {
            DrawIconEx(
                hdc,
                icon_left,
                tile.top,
                icon,
                m.icon,
                m.icon,
                0,
                ptr::null_mut(),
                DI_NORMAL,
            );
        },
        _ => {
            let initial = row
                .name
                .chars()
                .next()
                .map_or('?', |c| c.to_uppercase().next().unwrap_or(c));
            let rect = RECT {
                left: icon_left,
                top: tile.top,
                right: icon_left + m.icon,
                bottom: tile.top + m.icon,
            };
            round_rect(hdc, rect, TILE, m.icon / 4);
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

    let name = RECT {
        left: icon_left + m.icon + m.inset,
        top,
        right: m.w - m.pad - m.inset,
        bottom: top + m.row,
    };
    text(hdc, &row.name, state.fonts.body, TEXT, name, DT_LEFT);
}

fn text(hdc: HDC, value: &str, font: HFONT, color: COLORREF, mut rect: RECT, format: u32) {
    let wide = win::wide(value);
    sys! {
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
    sys! {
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

fn dpi(hwnd: HWND) -> f32 {
    let dpi = sys! {
        let value = GetDpiForWindow(hwnd);
        if value == 0 {
            GetDpiForSystem().max(96)
        } else {
            value
        }
    };
    dpi as f32 / 96.0
}

fn placement(width: i32, height: i32) -> (i32, i32) {
    sys! {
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
        (
            work.left + ((work.right - work.left) - width) / 2,
            work.top + ((work.bottom - work.top) - height) / 2,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_testing_respects_row_edges_and_card_bounds() {
        let m = Metrics::new(1.0);
        assert_eq!(row_at(m, 3, m.pad, m.top(0)), Some(0));
        assert_eq!(row_at(m, 3, m.w - m.pad, m.top(1) + m.row - 1), Some(1));
        assert_eq!(row_at(m, 3, m.pad - 1, m.top(0)), None);
        assert_eq!(row_at(m, 3, m.pad, m.top(2) + m.row), None);
        assert_eq!(row_at(m, 3, m.pad, m.top(1) - m.gap - 1), Some(0));
    }
}
