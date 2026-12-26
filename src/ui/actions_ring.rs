use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Once;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW,
    PostMessageW, RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes,
    SetWindowLongPtrW, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, LWA_ALPHA,
    LWA_COLORKEY, SW_SHOW, WM_ACTIVATE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::types::{ActionsRingSlice, RemapAction};
use crate::ui::canvas::{FontHandle, SoftwareCanvas, TextAlign};
use crate::ui::theme::{
    RectF, Rgba, COLOR_ACCENT, COLOR_ACCENT_SOFT, COLOR_ACCENT_TEXT, COLOR_BORDER, COLOR_SURFACE,
    COLOR_SURFACE_RAISED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY, COLOR_TEXT_TERTIARY,
};

pub const WM_ACTIONS_RING_SELECTED: u32 = 0x8000 + 44;
pub const WM_ACTIONS_RING_HOVER_TICK: u32 = 0x8000 + 45;
pub const WM_ACTIONS_RING_CLOSED: u32 = 0x8000 + 46;

/// Color-key background `#010001` rendered transparent around the circular radial platter.
const CHROMA_KEY_COLORREF: COLORREF = COLORREF(0x0001_0001);
const CHROMA_KEY_RGBA: Rgba = Rgba {
    r: 1,
    g: 0,
    b: 1,
    a: 255,
};

const RING_WINDOW_LOGICAL: f32 = 384.0;
const INNER_DEADZONE_R: f32 = 48.0;
const OUTER_RING_R: f32 = 176.0;

static REGISTER_RING_CLASS: Once = Once::new();

pub struct ActionsRingOverlay {
    hwnd: HWND,
    state_ptr: *mut RingState,
}

struct RingState {
    parent_hwnd: HWND,
    slices: Vec<ActionsRingSlice>,
    profile_label: String,
    hovered_slice: Option<usize>,
    dpi_scale: f32,
    canvas: SoftwareCanvas,
    font_title: FontHandle,
    font_sub: FontHandle,
    font_mono: FontHandle,
}

impl ActionsRingOverlay {
    pub fn show(
        parent_hwnd: HWND,
        center_x: i32,
        center_y: i32,
        slices: Vec<ActionsRingSlice>,
        profile_label: String,
    ) -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            let class_name = w!("LogiFeatherActionsRingClass");
            REGISTER_RING_CLASS.call_once(|| {
                let wc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(ring_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
            });

            let sys_dpi = GetDpiForSystem().max(96) as f32;
            let scale = sys_dpi / 96.0;
            let win_px = (RING_WINDOW_LOGICAL * scale).round() as i32;
            let left = center_x - win_px / 2;
            let top = center_y - win_px / 2;

            let canvas = SoftwareCanvas::new(win_px, win_px, scale)?;
            let font_title = FontHandle::new("Segoe UI", 13.0, 600, scale);
            let font_sub = FontHandle::new("Segoe UI", 11.0, 500, scale);
            let font_mono = FontHandle::new("Consolas", 11.0, 500, scale);

            let boxed_state = Box::new(RingState {
                parent_hwnd,
                slices,
                profile_label,
                hovered_slice: None,
                dpi_scale: scale,
                canvas,
                font_title,
                font_sub,
                font_mono,
            });
            let state_ptr = Box::into_raw(boxed_state);

            let hwnd_res = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                class_name,
                w!("LogiFeather Actions Ring"),
                WS_POPUP,
                left,
                top,
                win_px,
                win_px,
                parent_hwnd,
                None,
                hinstance,
                None,
            );

            let Ok(hwnd) = hwnd_res else {
                drop(Box::from_raw(state_ptr));
                return None;
            };

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            let _ = SetLayeredWindowAttributes(
                hwnd,
                CHROMA_KEY_COLORREF,
                246,
                LWA_COLORKEY | LWA_ALPHA,
            );
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetCapture(hwnd);
            let _ = InvalidateRect(hwnd, None, false);

            Some(Self { hwnd, state_ptr })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn selected_action(&self, idx: usize) -> Option<RemapAction> {
        if self.state_ptr.is_null() {
            return None;
        }
        unsafe {
            let st = &*self.state_ptr;
            st.slices.get(idx).map(|s| s.action.clone())
        }
    }

    pub fn close(mut self) {
        self.destroy_inner();
    }

    fn destroy_inner(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = ReleaseCapture();
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            if !self.state_ptr.is_null() {
                drop(Box::from_raw(self.state_ptr));
                self.state_ptr = std::ptr::null_mut();
            }
        }
    }
}

impl Drop for ActionsRingOverlay {
    fn drop(&mut self) {
        self.destroy_inner();
    }
}

/// Maps logical coordinates `(lx, ly)` relative to the `384 x 384` window into `Some(0..8)` slice index
/// (`0` = Top 12 o'clock, proceeding clockwise in 45° sectors) or `None` inside center deadzone.
pub fn hit_test_ring_slice(lx: f32, ly: f32) -> Option<usize> {
    let center = RING_WINDOW_LOGICAL * 0.5;
    let dx = lx - center;
    let dy = ly - center;
    let dist = (dx * dx + dy * dy).sqrt();
    if !(INNER_DEADZONE_R..=OUTER_RING_R + 18.0).contains(&dist) {
        return None;
    }
    let mut angle = dy.atan2(dx) + FRAC_PI_2;
    if angle < 0.0 {
        angle += TAU;
    }
    let sector = TAU / 8.0;
    let shifted = (angle + sector * 0.5) % TAU;
    Some(((shifted / sector).floor() as usize).min(7))
}

unsafe extern "system" fn ring_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RingState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let lx = px / state.dpi_scale;
            let ly = py / state.dpi_scale;
            let new_slice = hit_test_ring_slice(lx, ly);
            if new_slice != state.hovered_slice {
                state.hovered_slice = new_slice;
                if let Some(idx) = new_slice {
                    let _ = PostMessageW(
                        state.parent_hwnd,
                        WM_ACTIONS_RING_HOVER_TICK,
                        WPARAM(idx),
                        LPARAM(0),
                    );
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let lx = px / state.dpi_scale;
            let ly = py / state.dpi_scale;
            let center = RING_WINDOW_LOGICAL * 0.5;
            let dist = ((lx - center).powi(2) + (ly - center).powi(2)).sqrt();

            if let Some(idx) = hit_test_ring_slice(lx, ly) {
                let _ = PostMessageW(
                    state.parent_hwnd,
                    WM_ACTIONS_RING_SELECTED,
                    WPARAM(idx),
                    LPARAM(hwnd.0 as isize),
                );
            } else if msg == WM_LBUTTONDOWN && !(INNER_DEADZONE_R..=OUTER_RING_R).contains(&dist) {
                let _ = PostMessageW(
                    state.parent_hwnd,
                    WM_ACTIONS_RING_CLOSED,
                    WPARAM(0),
                    LPARAM(hwnd.0 as isize),
                );
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN | WM_CLOSE => {
            let _ = PostMessageW(
                state.parent_hwnd,
                WM_ACTIONS_RING_CLOSED,
                WPARAM(0),
                LPARAM(hwnd.0 as isize),
            );
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                let _ = PostMessageW(
                    state.parent_hwnd,
                    WM_ACTIONS_RING_CLOSED,
                    WPARAM(0),
                    LPARAM(hwnd.0 as isize),
                );
            } else if (b'1'..=b'8').contains(&(vk as u8)) {
                let idx = (vk as u8 - b'1') as usize;
                let _ = PostMessageW(
                    state.parent_hwnd,
                    WM_ACTIONS_RING_SELECTED,
                    WPARAM(idx),
                    LPARAM(hwnd.0 as isize),
                );
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 {
                let _ = PostMessageW(
                    state.parent_hwnd,
                    WM_ACTIONS_RING_CLOSED,
                    WPARAM(0),
                    LPARAM(hwnd.0 as isize),
                );
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_ring(hwnd, state);
            state.canvas.present(hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_ring(hwnd: HWND, state: &mut RingState) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w_px = (rc.right - rc.left).max(1);
    let h_px = (rc.bottom - rc.top).max(1);
    state.canvas.ensure_size(w_px, h_px, state.dpi_scale);

    let cv = &mut state.canvas;
    cv.clear(CHROMA_KEY_RGBA);

    let c = RING_WINDOW_LOGICAL * 0.5;

    // Outer obsidian ring platter (`#0F1013` + `#23252B` border)
    cv.fill_circle(c, c, OUTER_RING_R, COLOR_SURFACE);
    cv.stroke_circle(c, c, OUTER_RING_R, 1.5, COLOR_BORDER);

    // Subtle radial spoke dividers every 45 deg
    for i in 0..8 {
        let a = -FRAC_PI_2 + (i as f32 + 0.5) * (TAU / 8.0);
        cv.draw_line(
            c + INNER_DEADZONE_R * a.cos(),
            c + INNER_DEADZONE_R * a.sin(),
            c + OUTER_RING_R * a.cos(),
            c + OUTER_RING_R * a.sin(),
            1.0,
            COLOR_BORDER,
        );
    }

    // 8 radial action pill cards
    let card_r = 114.0f32;
    for i in 0..8 {
        let Some(slice) = state.slices.get(i) else {
            continue;
        };
        let angle = -FRAC_PI_2 + (i as f32) * (PI / 4.0);
        let sx = c + card_r * angle.cos();
        let sy = c + card_r * angle.sin();
        let active = state.hovered_slice == Some(i);

        let card_w = 88.0f32;
        let card_h = 46.0f32;
        let rrect = RectF::new(
            sx - card_w * 0.5,
            sy - card_h * 0.5,
            sx + card_w * 0.5,
            sy + card_h * 0.5,
        );

        if active {
            let halo = RectF::new(
                rrect.left - 3.0,
                rrect.top - 3.0,
                rrect.right + 3.0,
                rrect.bottom + 3.0,
            );
            cv.fill_rounded_rect(halo, 14.0, COLOR_ACCENT_SOFT);
            cv.fill_rounded_rect(rrect, 11.0, COLOR_ACCENT);
            cv.stroke_rounded_rect(rrect, 11.0, 1.2, COLOR_ACCENT_TEXT);
        } else {
            cv.fill_rounded_rect(rrect, 11.0, COLOR_SURFACE_RAISED);
            cv.stroke_rounded_rect(rrect, 11.0, 1.0, COLOR_BORDER);
        }

        let title_rect = RectF::new(rrect.left + 4.0, rrect.top + 4.0, rrect.right - 4.0, rrect.top + 25.0);
        let sub_rect = RectF::new(
            rrect.left + 4.0,
            rrect.top + 24.0,
            rrect.right - 4.0,
            rrect.bottom - 4.0,
        );

        cv.draw_text(
            &slice.label,
            &state.font_title,
            title_rect,
            COLOR_TEXT_PRIMARY,
            TextAlign::Center,
        );
        cv.draw_text(
            &slice.subtitle,
            &state.font_sub,
            sub_rect,
            if active {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_SECONDARY
            },
            TextAlign::Center,
        );
    }

    // Center obsidian hub
    cv.fill_circle(c, c, INNER_DEADZONE_R, COLOR_SURFACE_RAISED);
    cv.stroke_circle(
        c,
        c,
        INNER_DEADZONE_R,
        1.5,
        if state.hovered_slice.is_some() {
            COLOR_ACCENT_TEXT
        } else {
            COLOR_BORDER
        },
    );

    let hub_top = RectF::new(c - 42.0, c - 20.0, c + 42.0, c - 1.0);
    let hub_bot = RectF::new(c - 44.0, c - 1.0, c + 44.0, c + 20.0);

    if let Some(idx) = state.hovered_slice {
        let tag = format!("SLICE {:02}", idx + 1);
        cv.draw_text(
            &tag,
            &state.font_mono,
            hub_top,
            COLOR_ACCENT_TEXT,
            TextAlign::Center,
        );
        if let Some(s) = state.slices.get(idx) {
            cv.draw_text(
                &s.label,
                &state.font_sub,
                hub_bot,
                COLOR_TEXT_PRIMARY,
                TextAlign::Center,
            );
        }
    } else {
        cv.draw_text(
            "ACTIONS",
            &state.font_mono,
            hub_top,
            COLOR_TEXT_TERTIARY,
            TextAlign::Center,
        );
        cv.draw_text(
            &state.profile_label.to_ascii_uppercase(),
            &state.font_mono,
            hub_bot,
            COLOR_TEXT_SECONDARY,
            TextAlign::Center,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_hit_test_sectors() {
        let c = RING_WINDOW_LOGICAL * 0.5;
        assert_eq!(hit_test_ring_slice(c, c), None);
        assert_eq!(hit_test_ring_slice(c, c - 110.0), Some(0));
        assert_eq!(hit_test_ring_slice(c + 110.0, c), Some(2));
        assert_eq!(hit_test_ring_slice(c, c + 110.0), Some(4));
        assert_eq!(hit_test_ring_slice(c - 110.0, c), Some(6));
    }
}
