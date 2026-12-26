use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Once;

use windows::core::{w, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_IMMEDIATELY, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_ISOLATED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, PostMessageW,
    RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, LWA_ALPHA, LWA_COLORKEY, SW_SHOW,
    WM_ACTIVATE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONDOWN, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    LoadCursorW,
};

use crate::types::{ActionsRingSlice, RemapAction};
use crate::ui::theme::{
    COLOR_ACCENT, COLOR_ACCENT_SOFT, COLOR_ACCENT_TEXT, COLOR_BORDER, COLOR_SURFACE,
    COLOR_SURFACE_RAISED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY, COLOR_TEXT_TERTIARY,
};

/// Sent to parent controller window when an Actions Ring slice (`0..8`) is chosen.
pub const WM_ACTIONS_RING_SELECTED: u32 = 0x8000 + 44;
/// Sent to parent controller window when cursor crosses into a new slice (`WPARAM = slice_idx`) for haptic detent feedback.
pub const WM_ACTIONS_RING_HOVER_TICK: u32 = 0x8000 + 45;
/// Sent to parent controller window when the Actions Ring closes without selection so memory can be trimmed immediately.
pub const WM_ACTIONS_RING_CLOSED: u32 = 0x8000 + 46;

/// Color-key background `#010001` rendered fully transparent around the radial ring.
const CHROMA_KEY_COLORREF: COLORREF = COLORREF(0x0001_0001);
const CHROMA_KEY_D2D: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0 / 255.0,
    g: 0.0,
    b: 1.0 / 255.0,
    a: 1.0,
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
    d2d_factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fmt_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_mono: IDWriteTextFormat,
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

            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED).ok()?;

            let fmt_title = make_format(&dwrite, w!("Segoe UI"), 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let fmt_sub = make_format(&dwrite, w!("Segoe UI"), 10.5, DWRITE_FONT_WEIGHT_MEDIUM)?;
            let fmt_mono = make_format(&dwrite, w!("Consolas"), 10.0, DWRITE_FONT_WEIGHT_MEDIUM)?;

            let boxed_state = Box::new(RingState {
                parent_hwnd,
                slices,
                profile_label,
                hovered_slice: None,
                dpi_scale: scale,
                d2d_factory,
                dwrite,
                rt: None,
                fmt_title,
                fmt_sub,
                fmt_mono,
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

unsafe fn make_format(
    dwrite: &IDWriteFactory,
    family: PCWSTR,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Option<IDWriteTextFormat> {
    let fmt = dwrite
        .CreateTextFormat(
            family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-US"),
        )
        .ok()?;
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    Some(fmt)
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
    // Angle from 12 o'clock (`-PI/2`), clockwise `0..TAU`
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
            let _ = BeginPaint(hwnd, &mut ps);
            paint_ring(hwnd, state);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_ring(hwnd: HWND, state: &mut RingState) {
    let mut rc = RECT::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
    let w_px = (rc.right - rc.left).max(1) as u32;
    let h_px = (rc.bottom - rc.top).max(1) as u32;

    if state.rt.is_none() {
        let mut rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * state.dpi_scale,
            dpiY: 96.0 * state.dpi_scale,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: w_px,
                height: h_px,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
        };
        if let Ok(rt) = state
            .d2d_factory
            .CreateHwndRenderTarget(&rt_props, &hwnd_props)
        {
            let _ = &mut rt_props;
            state.rt = Some(rt);
        }
    }

    let Some(rt) = state.rt.as_ref() else {
        return;
    };

    let _ = &state.dwrite;
    rt.BeginDraw();
    rt.SetTransform(&Matrix3x2::identity());
    rt.Clear(Some(&CHROMA_KEY_D2D));

    let Ok(br_surface) = rt.CreateSolidColorBrush(&COLOR_SURFACE, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_raised) = rt.CreateSolidColorBrush(&COLOR_SURFACE_RAISED, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_border) = rt.CreateSolidColorBrush(&COLOR_BORDER, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_accent) = rt.CreateSolidColorBrush(&COLOR_ACCENT, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_accent_soft) = rt.CreateSolidColorBrush(&COLOR_ACCENT_SOFT, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_accent_txt) = rt.CreateSolidColorBrush(&COLOR_ACCENT_TEXT, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_text) = rt.CreateSolidColorBrush(&COLOR_TEXT_PRIMARY, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_sec) = rt.CreateSolidColorBrush(&COLOR_TEXT_SECONDARY, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };
    let Ok(br_tert) = rt.CreateSolidColorBrush(&COLOR_TEXT_TERTIARY, None) else {
        let _ = rt.EndDraw(None, None);
        return;
    };

    let c = RING_WINDOW_LOGICAL * 0.5;

    // Outer obsidian ring platter (`#0F1013` + `#23252B` border)
    let outer_ellipse = D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: c, y: c },
        radiusX: OUTER_RING_R,
        radiusY: OUTER_RING_R,
    };
    rt.FillEllipse(&outer_ellipse, &br_surface);
    rt.DrawEllipse(&outer_ellipse, &br_border, 1.5, None);

    // Subtle radial spoke dividers every 45 deg (offset by 22.5 deg)
    for i in 0..8 {
        let a = -FRAC_PI_2 + (i as f32 + 0.5) * (TAU / 8.0);
        let p0 = D2D_POINT_2F {
            x: c + INNER_DEADZONE_R * a.cos(),
            y: c + INNER_DEADZONE_R * a.sin(),
        };
        let p1 = D2D_POINT_2F {
            x: c + OUTER_RING_R * a.cos(),
            y: c + OUTER_RING_R * a.sin(),
        };
        rt.DrawLine(p0, p1, &br_border, 1.0, None);
    }

    // 8 Archytas action pill cards positioned radially around the ring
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
        let rrect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: sx - card_w * 0.5,
                top: sy - card_h * 0.5,
                right: sx + card_w * 0.5,
                bottom: sy + card_h * 0.5,
            },
            radiusX: 11.0,
            radiusY: 11.0,
        };

        if active {
            let halo = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rrect.rect.left - 3.0,
                    top: rrect.rect.top - 3.0,
                    right: rrect.rect.right + 3.0,
                    bottom: rrect.rect.bottom + 3.0,
                },
                radiusX: 14.0,
                radiusY: 14.0,
            };
            rt.FillRoundedRectangle(&halo, &br_accent_soft);
            rt.FillRoundedRectangle(&rrect, &br_accent);
            rt.DrawRoundedRectangle(&rrect, &br_accent_txt, 1.2, None);
        } else {
            rt.FillRoundedRectangle(&rrect, &br_raised);
            rt.DrawRoundedRectangle(&rrect, &br_border, 1.0, None);
        }

        let title_rect = D2D_RECT_F {
            left: rrect.rect.left + 4.0,
            top: rrect.rect.top + 5.0,
            right: rrect.rect.right - 4.0,
            bottom: rrect.rect.top + 25.0,
        };
        let sub_rect = D2D_RECT_F {
            left: rrect.rect.left + 4.0,
            top: rrect.rect.top + 24.0,
            right: rrect.rect.right - 4.0,
            bottom: rrect.rect.bottom - 4.0,
        };

        draw_centered_text(rt, &slice.label, &state.fmt_title, &title_rect, &br_text);
        draw_centered_text(
            rt,
            &slice.subtitle,
            &state.fmt_sub,
            &sub_rect,
            if active { &br_text } else { &br_sec },
        );
    }

    // Center obsidian hub (`INNER_DEADZONE_R`)
    let inner_ellipse = D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: c, y: c },
        radiusX: INNER_DEADZONE_R,
        radiusY: INNER_DEADZONE_R,
    };
    rt.FillEllipse(&inner_ellipse, &br_raised);
    rt.DrawEllipse(
        &inner_ellipse,
        if state.hovered_slice.is_some() {
            &br_accent_txt
        } else {
            &br_border
        },
        1.5,
        None,
    );

    let hub_top = D2D_RECT_F {
        left: c - 42.0,
        top: c - 20.0,
        right: c + 42.0,
        bottom: c - 2.0,
    };
    let hub_bot = D2D_RECT_F {
        left: c - 44.0,
        top: c - 1.0,
        right: c + 44.0,
        bottom: c + 20.0,
    };

    if let Some(idx) = state.hovered_slice {
        let tag = format!("SLICE {:02}", idx + 1);
        draw_centered_text(rt, &tag, &state.fmt_mono, &hub_top, &br_accent_txt);
        if let Some(s) = state.slices.get(idx) {
            draw_centered_text(rt, &s.label, &state.fmt_sub, &hub_bot, &br_text);
        }
    } else {
        draw_centered_text(rt, "ACTIONS", &state.fmt_mono, &hub_top, &br_tert);
        draw_centered_text(
            rt,
            &state.profile_label.to_ascii_uppercase(),
            &state.fmt_mono,
            &hub_bot,
            &br_sec,
        );
    }

    let _ = &POINT::default();
    if rt.EndDraw(None, None).is_err() {
        state.rt = None;
    }
}

unsafe fn draw_centered_text(
    rt: &ID2D1HwndRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: &D2D_RECT_F,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    rt.DrawText(&wide, fmt, rect, brush, Default::default(), Default::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_hit_test_sectors() {
        let c = RING_WINDOW_LOGICAL * 0.5;
        // Center deadzone -> None
        assert_eq!(hit_test_ring_slice(c, c), None);
        // 12 o'clock -> Slice 0
        assert_eq!(hit_test_ring_slice(c, c - 110.0), Some(0));
        // 3 o'clock -> Slice 2
        assert_eq!(hit_test_ring_slice(c + 110.0, c), Some(2));
        // 6 o'clock -> Slice 4
        assert_eq!(hit_test_ring_slice(c, c + 110.0), Some(4));
        // 9 o'clock -> Slice 6
        assert_eq!(hit_test_ring_slice(c - 110.0, c), Some(6));
    }
}
