use std::ffi::c_void;
use std::sync::Once;

use windows::core::{w, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1Factory, ID2D1GeometrySink, ID2D1HwndRenderTarget,
    ID2D1PathGeometry, ID2D1SolidColorBrush, D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_IMMEDIATELY,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_ISOLATED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW,
    PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    SystemParametersInfoW, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCAPTION, IDC_ARROW,
    SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SW_SHOW, WM_CLOSE, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN,
    WM_PAINT, WM_SIZE, WNDCLASSW, WS_EX_APPWINDOW, WS_POPUP, WS_SYSMENU,
};

use crate::catalog::cid_to_logical_trigger;
use crate::config::{trigger_to_key, AppConfig};
use crate::types::{
    DeviceControlAction, DeviceKind, DeviceSnapshot, HapticWaveform, HardwareCommand,
    LogicalTrigger, MediaAction, OnboardMode, RemapAction, RgbEffectKind, SysAction, WheelMode,
};
use crate::ui::theme::*;

/// Posted to the main controller HWND whenever the user clicks a control or finishes dragging a slider.
pub const WM_DECK_INTERACTION: u32 = 0x8000 + 42;
/// Posted to the main controller HWND when the user clicks Close (`✕`) or presses `Esc` so the controller drops `ControlDeckWindow` and trims RAM!
pub const WM_DECK_REQUEST_CLOSE: u32 = 0x8000 + 43;

const DECK_WIDTH_LOGICAL: f32 = 528.0;
const DECK_HEIGHT_LOGICAL: f32 = 700.0;
const HEADER_H: f32 = 54.0;
const FOOTER_H: f32 = 34.0;

static REGISTER_DECK_CLASS: Once = Once::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckTab {
    Device,
    Remaps,
    ActionsRing,
    Settings,
}

impl DeckTab {
    pub fn all() -> &'static [(DeckTab, &'static str)] {
        &[
            (Self::Device, "DEVICE"),
            (Self::Remaps, "REMAPS"),
            (Self::ActionsRing, "ACTIONS RING"),
            (Self::Settings, "SETTINGS"),
        ]
    }
}

#[derive(Debug, Clone)]
pub enum DeckEvent {
    Hardware(HardwareCommand),
    SaveDeviceHardware {
        device_id: String,
        cmd: HardwareCommand,
    },
    SetRemapBinding {
        profile_idx: Option<usize>,
        trigger: LogicalTrigger,
        action: RemapAction,
    },
    ToggleAppProfile {
        profile_idx: usize,
        enabled: bool,
    },
    SetAppProfileDpi {
        profile_idx: usize,
        dpi: Option<u16>,
    },
    SetRingSliceAction {
        profile_idx: Option<usize>,
        slice_idx: usize,
        action: RemapAction,
    },
    LaunchActionsRingPreview,
    ToggleStartWithWindows,
    ToggleStartMinimized,
    ToggleMasterRemapping,
    TogglePerAppProfiles,
    ToggleActionsRingHaptic,
    ToggleCursorGlow,
    ToggleLowBatteryAlerts,
    SetLowBatteryThreshold(u8),
    SetPollIntervalSecs(u64),
    OpenConfigFile,
    ExportConfigBackup,
    ReloadConfig,
    RefreshDevices,
    QuitApp,
}

#[derive(Debug, Clone)]
enum InternalAction {
    CloseWindow,
    SelectDevice(usize),
    SelectTab(DeckTab),
    SelectRemapScope(Option<usize>),
    ToggleActionPicker(PickerTarget),
    PickAction(RemapAction),
    External(DeckEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PickerTarget {
    Trigger(LogicalTrigger),
    RingSlice(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderKind {
    Dpi { min: u16, max: u16, step: u16 },
    SmartShiftTorque { auto: bool, mode: WheelMode },
    HapticLevel { enabled: bool },
    RgbBrightness { effect: RgbEffectKind, rgb: [u8; 3], speed: u8 },
    RgbSpeed { effect: RgbEffectKind, rgb: [u8; 3], brightness: u8 },
    RgbChannel { channel: usize, effect: RgbEffectKind, rgb: [u8; 3], brightness: u8, speed: u8 },
    LowBatteryThreshold,
    PollInterval,
}

#[derive(Clone)]
struct HitRegion {
    rect: D2D_RECT_F,
    action: InternalAction,
}

#[derive(Clone)]
struct SliderRegion {
    rect: D2D_RECT_F,
    device_id: String,
    kind: SliderKind,
    min: f32,
    max: f32,
}

pub struct ControlDeckWindow {
    hwnd: HWND,
    state_ptr: *mut DeckState,
}

struct DeckState {
    controller_hwnd: HWND,
    dpi_scale: f32,
    width_logical: f32,
    height_logical: f32,
    snapshots: Vec<DeviceSnapshot>,
    config: AppConfig,
    startup_registered: bool,
    foreground_exe: Option<String>,
    active_profile_name: Option<String>,
    status_banner: Option<String>,
    selected_device_idx: usize,
    active_tab: DeckTab,
    /// `None` = Global bindings, `Some(i)` = `config.app_profiles[i]`
    remap_scope: Option<usize>,
    open_picker: Option<PickerTarget>,
    scroll_y: f32,
    max_scroll_y: f32,
    mouse_x: f32,
    mouse_y: f32,
    dragging_slider: Option<(SliderRegion, f32)>,
    pending_events: Vec<DeckEvent>,
    hit_regions: Vec<HitRegion>,
    slider_regions: Vec<SliderRegion>,

    // Direct2D & DirectWrite resources (dropped completely when window closes!)
    d2d_factory: ID2D1Factory,
    _dwrite: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    logo_left: ID2D1PathGeometry,
    logo_center: ID2D1PathGeometry,
    logo_right: ID2D1PathGeometry,
    round_stroke: Option<windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
    fmt_wordmark: IDWriteTextFormat,
    fmt_h2: IDWriteTextFormat,
    fmt_big_num: IDWriteTextFormat,
    fmt_card_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_pill: IDWriteTextFormat,
    fmt_eyebrow: IDWriteTextFormat,
    fmt_mono_right: IDWriteTextFormat,
}

impl ControlDeckWindow {
    pub fn open(
        controller_hwnd: HWND,
        snapshots: Vec<DeviceSnapshot>,
        config: AppConfig,
        startup_registered: bool,
        foreground_exe: Option<String>,
        active_profile_name: Option<String>,
        status_banner: Option<String>,
    ) -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            let class_name = w!("LogiFeatherControlDeckClass");
            REGISTER_DECK_CLASS.call_once(|| {
                let wc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(deck_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
            });

            let sys_dpi = GetDpiForSystem().max(96) as f32;
            let scale = sys_dpi / 96.0;
            let win_w = (DECK_WIDTH_LOGICAL * scale).round() as i32;
            let win_h = (DECK_HEIGHT_LOGICAL * scale).round() as i32;

            let mut work_area = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work_area as *mut RECT as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            let margin = (14.0 * scale).round() as i32;
            let pos_x = (work_area.right - win_w - margin).max(work_area.left + 8);
            let pos_y = (work_area.bottom - win_h - margin).max(work_area.top + 8);

            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED).ok()?;

            let logo_left = build_polygon_geometry(&d2d_factory, LOGO_LEFT_WING)?;
            let logo_center = build_polygon_geometry(&d2d_factory, LOGO_CENTER_BODY)?;
            let logo_right = build_polygon_geometry(&d2d_factory, LOGO_RIGHT_WING)?;

            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let round_stroke = d2d_factory.CreateStrokeStyle(&stroke_props, None).ok();

            let fmt_wordmark = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                15.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_h2 = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                20.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_big_num = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                28.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;
            let fmt_card_title = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                14.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_body = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                13.0,
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_small = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                11.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_pill = create_fmt(
                &dwrite,
                w!("Segoe UI"),
                12.0,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let fmt_eyebrow = create_fmt(
                &dwrite,
                w!("Consolas"),
                11.0,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            let fmt_mono_right = create_fmt(
                &dwrite,
                w!("Consolas"),
                11.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            )?;

            let boxed = Box::new(DeckState {
                controller_hwnd,
                dpi_scale: scale,
                width_logical: DECK_WIDTH_LOGICAL,
                height_logical: DECK_HEIGHT_LOGICAL,
                snapshots,
                config,
                startup_registered,
                foreground_exe,
                active_profile_name,
                status_banner,
                selected_device_idx: 0,
                active_tab: DeckTab::Device,
                remap_scope: None,
                open_picker: None,
                scroll_y: 0.0,
                max_scroll_y: 0.0,
                mouse_x: -999.0,
                mouse_y: -999.0,
                dragging_slider: None,
                pending_events: Vec::new(),
                hit_regions: Vec::with_capacity(64),
                slider_regions: Vec::with_capacity(12),
                d2d_factory,
                _dwrite: dwrite,
                rt: None,
                logo_left,
                logo_center,
                logo_right,
                round_stroke,
                fmt_wordmark,
                fmt_h2,
                fmt_big_num,
                fmt_card_title,
                fmt_body,
                fmt_small,
                fmt_pill,
                fmt_eyebrow,
                fmt_mono_right,
            });
            let state_ptr = Box::into_raw(boxed);

            let hwnd_res = CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name,
                w!("LogiFeather"),
                WS_POPUP | WS_SYSMENU,
                pos_x,
                pos_y,
                win_w,
                win_h,
                None,
                None,
                hinstance,
                None,
            );

            let Ok(hwnd) = hwnd_res else {
                drop(Box::from_raw(state_ptr));
                return None;
            };

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

            // Apply Windows 11 Obsidian Dark Mode, rounded geometry & `#23252B` subtle border
            let dark: BOOL = true.into();
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const c_void,
                std::mem::size_of::<BOOL>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const c_void,
                std::mem::size_of_val(&corner) as u32,
            );
            let border_colorref: u32 = 0x002B_2523; // BGR for `#23252B`
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_colorref as *const _ as *const c_void,
                4,
            );
            let caption_colorref: u32 = 0x0000_0000;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &caption_colorref as *const _ as *const c_void,
                4,
            );

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);

            Some(Self { hwnd, state_ptr })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn bring_to_front(&self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn sync_state(
        &mut self,
        snapshots: Vec<DeviceSnapshot>,
        config: AppConfig,
        startup_registered: bool,
        foreground_exe: Option<String>,
        active_profile_name: Option<String>,
        status_banner: Option<String>,
    ) {
        if self.state_ptr.is_null() {
            return;
        }
        unsafe {
            let st = &mut *self.state_ptr;
            st.snapshots = snapshots;
            if st.selected_device_idx >= st.snapshots.len() && !st.snapshots.is_empty() {
                st.selected_device_idx = 0;
            }
            st.config = config;
            st.startup_registered = startup_registered;
            st.foreground_exe = foreground_exe;
            st.active_profile_name = active_profile_name;
            st.status_banner = status_banner;
            if !self.hwnd.is_invalid() {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn drain_events(&mut self) -> Vec<DeckEvent> {
        if self.state_ptr.is_null() {
            return Vec::new();
        }
        unsafe {
            let st = &mut *self.state_ptr;
            st.pending_events.drain(..).collect()
        }
    }

    fn destroy_all(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() {
                let _ = ReleaseCapture();
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
                self.hwnd = HWND::default();
            }
            if !self.state_ptr.is_null() {
                // Dropping `Box<DeckState>` releases ID2D1HwndRenderTarget, ID2D1Factory, DirectWrite formats, and geometries!
                drop(Box::from_raw(self.state_ptr));
                self.state_ptr = std::ptr::null_mut();
            }
        }
        trim_working_set_to_tray();
    }
}

impl Drop for ControlDeckWindow {
    fn drop(&mut self) {
        self.destroy_all();
    }
}

unsafe fn create_fmt(
    dwrite: &IDWriteFactory,
    family: PCWSTR,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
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
    let _ = fmt.SetTextAlignment(align);
    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    Some(fmt)
}

unsafe fn build_polygon_geometry(
    factory: &ID2D1Factory,
    pts: &[(f32, f32)],
) -> Option<ID2D1PathGeometry> {
    let geom = factory.CreatePathGeometry().ok()?;
    let sink: ID2D1GeometrySink = geom.Open().ok()?;
    if let Some(&(x0, y0)) = pts.first() {
        sink.BeginFigure(D2D_POINT_2F { x: x0, y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
        for &(x, y) in &pts[1..] {
            sink.AddLine(D2D_POINT_2F { x, y });
        }
        let _ = D2D1_BEZIER_SEGMENT::default();
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
    sink.Close().ok()?;
    Some(geom)
}

fn pt_in_rect(x: f32, y: f32, r: &D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe extern "system" fn deck_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DeckState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CLOSE => {
            let _ = PostMessageW(
                state.controller_hwnd,
                WM_DECK_REQUEST_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                if state.open_picker.is_some() {
                    state.open_picker = None;
                    let _ = InvalidateRect(hwnd, None, false);
                } else {
                    let _ = PostMessageW(
                        state.controller_hwnd,
                        WM_DECK_REQUEST_CLOSE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let w_px = (lparam.0 & 0xFFFF) as u32;
            let h_px = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w_px > 0 && h_px > 0 {
                state.width_logical = w_px as f32 / state.dpi_scale;
                state.height_logical = h_px as f32 / state.dpi_scale;
                if let Some(rt) = &state.rt {
                    let _ = rt.Resize(&D2D_SIZE_U {
                        width: w_px,
                        height: h_px,
                    });
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let step = (delta / 120.0) * 44.0;
            let new_scroll = (state.scroll_y - step).clamp(0.0, state.max_scroll_y);
            if (new_scroll - state.scroll_y).abs() > 0.5 {
                state.scroll_y = new_scroll;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            state.mouse_x = px / state.dpi_scale;
            state.mouse_y = py / state.dpi_scale;

            let preview_update = if let Some((ref slider, ref mut val)) = state.dragging_slider {
                let frac = ((state.mouse_x - slider.rect.left)
                    / (slider.rect.right - slider.rect.left).max(1.0))
                .clamp(0.0, 1.0);
                *val = slider.min + frac * (slider.max - slider.min);
                Some((slider.kind, slider.device_id.clone(), *val))
            } else {
                None
            };
            if let Some((skind, sdev, sval)) = preview_update {
                apply_slider_live_preview(state, skind, &sdev, sval);
                let _ = InvalidateRect(hwnd, None, false);
            } else if state.config.general.cursor_glow_effects {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let lx = px / state.dpi_scale;
            let ly = py / state.dpi_scale;
            state.mouse_x = lx;
            state.mouse_y = ly;

            // 1. Check interactive sliders first
            for s in state.slider_regions.clone() {
                let hit_rect = D2D_RECT_F {
                    left: s.rect.left - 8.0,
                    top: s.rect.top - 10.0,
                    right: s.rect.right + 8.0,
                    bottom: s.rect.bottom + 10.0,
                };
                if pt_in_rect(lx, ly, &hit_rect) {
                    let frac =
                        ((lx - s.rect.left) / (s.rect.right - s.rect.left).max(1.0)).clamp(0.0, 1.0);
                    let v = s.min + frac * (s.max - s.min);
                    apply_slider_live_preview(state, s.kind, &s.device_id, v);
                    state.dragging_slider = Some((s, v));
                    let _ = SetCapture(hwnd);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }

            // 2. Check button / pill / card hit regions (reverse order so foreground popups win)
            if let Some(hit) = state
                .hit_regions
                .iter()
                .rev()
                .find(|h| pt_in_rect(lx, ly, &h.rect))
                .cloned()
            {
                handle_internal_action(hwnd, state, hit.action);
                return LRESULT(0);
            }

            // 3. Top header drag bar (`ly < HEADER_H`) allows dragging the borderless window smoothly!
            if ly < HEADER_H {
                let _ = ReleaseCapture();
                let _ = SendMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(0),
                );
                return LRESULT(0);
            }

            if state.open_picker.is_some() {
                state.open_picker = None;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some((slider, final_val)) = state.dragging_slider.take() {
                let _ = ReleaseCapture();
                commit_slider_release(state, &slider, final_val);
                let _ = PostMessageW(
                    state.controller_hwnd,
                    WM_DECK_INTERACTION,
                    WPARAM(0),
                    LPARAM(0),
                );
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_deck(hwnd, state);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle_internal_action(hwnd: HWND, state: &mut DeckState, action: InternalAction) {
    match action {
        InternalAction::CloseWindow => {
            let _ = PostMessageW(
                state.controller_hwnd,
                WM_DECK_REQUEST_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        InternalAction::SelectDevice(idx) => {
            state.selected_device_idx = idx;
            state.scroll_y = 0.0;
            state.open_picker = None;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::SelectTab(tab) => {
            state.active_tab = tab;
            state.scroll_y = 0.0;
            state.open_picker = None;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::SelectRemapScope(scope) => {
            state.remap_scope = scope;
            state.open_picker = None;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::ToggleActionPicker(target) => {
            if state.open_picker.as_ref() == Some(&target) {
                state.open_picker = None;
            } else {
                state.open_picker = Some(target);
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::PickAction(chosen) => {
            if let Some(target) = state.open_picker.take() {
                match target {
                    PickerTarget::Trigger(trig) => {
                        state.pending_events.push(DeckEvent::SetRemapBinding {
                            profile_idx: state.remap_scope,
                            trigger: trig,
                            action: chosen,
                        });
                    }
                    PickerTarget::RingSlice(slice_idx) => {
                        state.pending_events.push(DeckEvent::SetRingSliceAction {
                            profile_idx: state.remap_scope,
                            slice_idx,
                            action: chosen,
                        });
                    }
                }
                let _ = PostMessageW(
                    state.controller_hwnd,
                    WM_DECK_INTERACTION,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::External(ev) => {
            state.pending_events.push(ev);
            let _ = PostMessageW(
                state.controller_hwnd,
                WM_DECK_INTERACTION,
                WPARAM(0),
                LPARAM(0),
            );
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn apply_slider_live_preview(state: &mut DeckState, kind: SliderKind, dev_id: &str, raw: f32) {
    match kind {
        SliderKind::Dpi { min, max, step } => {
            let s = step.max(1) as f32;
            let snapped = (min as f32 + ((raw - min as f32) / s).round() * s)
                .round()
                .clamp(min as f32, max as f32) as u16;
            if let Some(d) = state.snapshots.iter_mut().find(|d| d.id == dev_id) {
                if let Some(dpi) = &mut d.dpi {
                    dpi.current_dpi = snapped;
                }
            }
        }
        SliderKind::SmartShiftTorque { .. } => {
            let v = raw.round().clamp(1.0, 50.0) as u8;
            if let Some(d) = state.snapshots.iter_mut().find(|d| d.id == dev_id) {
                if let Some(ss) = &mut d.smartshift {
                    ss.threshold = v;
                }
            }
        }
        SliderKind::HapticLevel { .. } => {
            let v = raw.round().clamp(0.0, 100.0) as u8;
            if let Some(d) = state.snapshots.iter_mut().find(|d| d.id == dev_id) {
                if let Some(hp) = &mut d.haptic {
                    hp.level = v;
                }
            }
        }
        SliderKind::RgbBrightness { .. } => {
            let v = raw.round().clamp(0.0, 100.0) as u8;
            if let Some(d) = state.snapshots.iter_mut().find(|d| d.id == dev_id) {
                if let Some(lt) = &mut d.lighting {
                    lt.brightness = v;
                }
            }
        }
        SliderKind::RgbSpeed { .. } => {
            let v = raw.round().clamp(1.0, 10.0) as u8;
            if let Some(d) = state.snapshots.iter_mut().find(|d| d.id == dev_id) {
                if let Some(lt) = &mut d.lighting {
                    lt.speed = v;
                }
            }
        }
        SliderKind::RgbChannel { channel, .. } => {
            let v = raw.round().clamp(0.0, 255.0) as u8;
            if let Some(d) = state.snapshots.iter_mut().find(|d| d.id == dev_id) {
                if let Some(lt) = &mut d.lighting {
                    if channel < 3 {
                        lt.rgb[channel] = v;
                    }
                }
            }
        }
        SliderKind::LowBatteryThreshold => {
            state.config.general.low_battery_threshold = raw.round().clamp(5.0, 45.0) as u8;
        }
        SliderKind::PollInterval => {
            state.config.general.poll_interval_secs = (raw.round() as u64).clamp(30, 300);
        }
    }
}

fn commit_slider_release(state: &mut DeckState, slider: &SliderRegion, raw: f32) {
    let id = slider.device_id.clone();
    match slider.kind {
        SliderKind::Dpi { min, max, step } => {
            let s = step.max(1) as f32;
            let dpi = (min as f32 + ((raw - min as f32) / s).round() * s)
                .round()
                .clamp(min as f32, max as f32) as u16;
            state.pending_events.push(DeckEvent::SaveDeviceHardware {
                device_id: id.clone(),
                cmd: HardwareCommand::SetDpi {
                    device_id: id,
                    dpi,
                },
            });
        }
        SliderKind::SmartShiftTorque { auto, mode } => {
            let threshold = raw.round().clamp(1.0, 50.0) as u8;
            state.pending_events.push(DeckEvent::SaveDeviceHardware {
                device_id: id.clone(),
                cmd: HardwareCommand::SetSmartShift {
                    device_id: id,
                    mode,
                    auto_disengage: auto,
                    threshold,
                },
            });
        }
        SliderKind::HapticLevel { enabled } => {
            let level = raw.round().clamp(0.0, 100.0) as u8;
            state.pending_events.push(DeckEvent::SaveDeviceHardware {
                device_id: id.clone(),
                cmd: HardwareCommand::SetHaptic {
                    device_id: id,
                    enabled,
                    level,
                },
            });
        }
        SliderKind::RgbBrightness { effect, rgb, speed } => {
            let brightness = raw.round().clamp(0.0, 100.0) as u8;
            state.pending_events.push(DeckEvent::SaveDeviceHardware {
                device_id: id.clone(),
                cmd: HardwareCommand::SetLighting {
                    device_id: id,
                    effect,
                    rgb,
                    brightness,
                    speed,
                },
            });
        }
        SliderKind::RgbSpeed {
            effect,
            rgb,
            brightness,
        } => {
            let speed = raw.round().clamp(1.0, 10.0) as u8;
            state.pending_events.push(DeckEvent::SaveDeviceHardware {
                device_id: id.clone(),
                cmd: HardwareCommand::SetLighting {
                    device_id: id,
                    effect,
                    rgb,
                    brightness,
                    speed,
                },
            });
        }
        SliderKind::RgbChannel {
            channel,
            effect,
            mut rgb,
            brightness,
            speed,
        } => {
            if channel < 3 {
                rgb[channel] = raw.round().clamp(0.0, 255.0) as u8;
            }
            state.pending_events.push(DeckEvent::SaveDeviceHardware {
                device_id: id.clone(),
                cmd: HardwareCommand::SetLighting {
                    device_id: id,
                    effect,
                    rgb,
                    brightness,
                    speed,
                },
            });
        }
        SliderKind::LowBatteryThreshold => {
            let pct = raw.round().clamp(5.0, 45.0) as u8;
            state
                .pending_events
                .push(DeckEvent::SetLowBatteryThreshold(pct));
        }
        SliderKind::PollInterval => {
            let secs = ((raw / 15.0).round() * 15.0).clamp(30.0, 300.0) as u64;
            state
                .pending_events
                .push(DeckEvent::SetPollIntervalSecs(secs));
        }
    }
}

struct Brushes {
    bg: ID2D1SolidColorBrush,
    surface: ID2D1SolidColorBrush,
    raised: ID2D1SolidColorBrush,
    hover: ID2D1SolidColorBrush,
    border: ID2D1SolidColorBrush,
    text: ID2D1SolidColorBrush,
    sec: ID2D1SolidColorBrush,
    tert: ID2D1SolidColorBrush,
    accent: ID2D1SolidColorBrush,
    accent_txt: ID2D1SolidColorBrush,
    accent_soft: ID2D1SolidColorBrush,
    success: ID2D1SolidColorBrush,
    success_soft: ID2D1SolidColorBrush,
    warning: ID2D1SolidColorBrush,
    error: ID2D1SolidColorBrush,
    error_soft: ID2D1SolidColorBrush,
    silver_mid: ID2D1SolidColorBrush,
}

impl Brushes {
    unsafe fn create(rt: &ID2D1HwndRenderTarget) -> Option<Self> {
        Some(Self {
            bg: rt.CreateSolidColorBrush(&COLOR_BG, None).ok()?,
            surface: rt.CreateSolidColorBrush(&COLOR_SURFACE, None).ok()?,
            raised: rt.CreateSolidColorBrush(&COLOR_SURFACE_RAISED, None).ok()?,
            hover: rt.CreateSolidColorBrush(&COLOR_SURFACE_HOVER, None).ok()?,
            border: rt.CreateSolidColorBrush(&COLOR_BORDER, None).ok()?,
            text: rt.CreateSolidColorBrush(&COLOR_TEXT_PRIMARY, None).ok()?,
            sec: rt.CreateSolidColorBrush(&COLOR_TEXT_SECONDARY, None).ok()?,
            tert: rt.CreateSolidColorBrush(&COLOR_TEXT_TERTIARY, None).ok()?,
            accent: rt.CreateSolidColorBrush(&COLOR_ACCENT, None).ok()?,
            accent_txt: rt.CreateSolidColorBrush(&COLOR_ACCENT_TEXT, None).ok()?,
            accent_soft: rt.CreateSolidColorBrush(&COLOR_ACCENT_SOFT, None).ok()?,
            success: rt.CreateSolidColorBrush(&COLOR_SUCCESS, None).ok()?,
            success_soft: rt.CreateSolidColorBrush(&COLOR_SUCCESS_SOFT, None).ok()?,
            warning: rt.CreateSolidColorBrush(&COLOR_WARNING, None).ok()?,
            error: rt.CreateSolidColorBrush(&COLOR_ERROR, None).ok()?,
            error_soft: rt.CreateSolidColorBrush(&COLOR_ERROR_SOFT, None).ok()?,
            silver_mid: rt.CreateSolidColorBrush(&rgb_hex(0xD2DAE8), None).ok()?,
        })
    }
}

unsafe fn paint_deck(hwnd: HWND, state: &mut DeckState) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w_px = (rc.right - rc.left).max(1) as u32;
    let h_px = (rc.bottom - rc.top).max(1) as u32;

    if state.rt.is_none() {
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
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
            state.rt = Some(rt);
        }
    }

    let Some(rt_clone) = state.rt.clone() else {
        return;
    };
    let rt = &rt_clone;
    let Some(br) = Brushes::create(rt) else {
        return;
    };

    state.hit_regions.clear();
    state.slider_regions.clear();

    let w = state.width_logical;
    let h = state.height_logical;
    let pad = 18.0f32;

    rt.BeginDraw();
    rt.SetTransform(&Matrix3x2::identity());
    rt.Clear(Some(&COLOR_BG));

    // -----------------------------------------------------------------------
    // 1. Fixed Top Navigation Bar (Archytas Origami Mark + Profile Pill + Controls)
    // -----------------------------------------------------------------------
    draw_top_header(rt, state, &br, w, pad);

    // -----------------------------------------------------------------------
    // 2. Device Switcher Strip + Primary 4-Tab Bar (`y: 56..140`)
    // -----------------------------------------------------------------------
    let mut top_cursor = HEADER_H + 4.0;
    top_cursor = draw_device_strip(rt, state, &br, w, pad, top_cursor);
    top_cursor = draw_tab_bar(rt, state, &br, w, pad, top_cursor + 8.0);

    let scroll_top = top_cursor + 10.0;
    let scroll_bottom = h - FOOTER_H - 4.0;

    // Clip scrollable body viewport cleanly between tab bar and telemetry footer
    let clip_rect = D2D_RECT_F {
        left: 0.0,
        top: scroll_top,
        right: w,
        bottom: scroll_bottom,
    };
    rt.PushAxisAlignedClip(&clip_rect, Default::default());

    let mut cy = scroll_top - state.scroll_y;
    match state.active_tab {
        DeckTab::Device => {
            cy = draw_device_tab(rt, state, &br, w, pad, cy, scroll_top, scroll_bottom);
        }
        DeckTab::Remaps => {
            cy = draw_remaps_tab(rt, state, &br, w, pad, cy, scroll_top, scroll_bottom);
        }
        DeckTab::ActionsRing => {
            cy = draw_actions_ring_tab(rt, state, &br, w, pad, cy, scroll_top, scroll_bottom);
        }
        DeckTab::Settings => {
            cy = draw_settings_tab(rt, state, &br, w, pad, cy, scroll_top, scroll_bottom);
        }
    }

    let content_h = (cy + state.scroll_y) - scroll_top;
    let viewport_h = (scroll_bottom - scroll_top).max(1.0);
    state.max_scroll_y = (content_h - viewport_h + 14.0).max(0.0);
    state.scroll_y = state.scroll_y.clamp(0.0, state.max_scroll_y);

    // Subtle thin cobalt/border scrollbar thumb when scrollable
    if state.max_scroll_y > 2.0 {
        let thumb_h = ((viewport_h / content_h.max(1.0)) * viewport_h).clamp(28.0, viewport_h);
        let frac = state.scroll_y / state.max_scroll_y;
        let thumb_y = scroll_top + frac * (viewport_h - thumb_h);
        let sb = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: w - 6.0,
                top: thumb_y,
                right: w - 3.0,
                bottom: thumb_y + thumb_h,
            },
            radiusX: 1.5,
            radiusY: 1.5,
        };
        rt.FillRoundedRectangle(&sb, &br.border);
    }

    rt.PopAxisAlignedClip();

    // Filter out hit regions that scrolled outside the visible viewport so header/footer clicks never collide
    state.hit_regions.retain(|hr| {
        if hr.rect.bottom <= scroll_top + 0.5 || hr.rect.top >= scroll_bottom - 0.5 {
            // Keep fixed header / tab / device-strip buttons (`top < scroll_top`) and footer buttons
            hr.rect.bottom <= scroll_top + 0.5 || hr.rect.top >= scroll_bottom - 0.5
        } else {
            true
        }
    });

    // -----------------------------------------------------------------------
    // 3. Fixed Telemetry Footer (`RAM X.X MB • ZERO ELECTRON`)
    // -----------------------------------------------------------------------
    draw_telemetry_footer(rt, state, &br, w, h, pad);

    let _ = D2D_SIZE_F::default();
    if rt.EndDraw(None, None).is_err() {
        state.rt = None;
    }
}

unsafe fn draw_top_header(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
) {
    // Draw Archytas 3-facet origami mark at `(pad, 19.0)` with height `13.0px`
    let logo_h = 13.0f32;
    let scale = logo_h / LOGO_VIEWBOX_H;
    let logo_w = LOGO_VIEWBOX_W * scale;
    let logo_transform = Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: pad,
        M32: 20.0,
    };
    rt.SetTransform(&logo_transform);
    rt.FillGeometry(&state.logo_left, &br.text, None);
    rt.FillGeometry(&state.logo_center, &br.silver_mid, None);
    rt.FillGeometry(&state.logo_right, &br.accent_txt, None);
    rt.SetTransform(&Matrix3x2::identity());

    let title_x = pad + logo_w + 10.0;
    draw_text(
        rt,
        "LOGIFEATHER",
        &state.fmt_wordmark,
        D2D_RECT_F {
            left: title_x,
            top: 12.0,
            right: title_x + 130.0,
            bottom: 42.0,
        },
        &br.text,
    );

    // Active foreground profile indicator pill (Archytas Pill component style)
    let prof_label = state
        .active_profile_name
        .as_deref()
        .unwrap_or("Global");
    let pill_w = (prof_label.len() as f32 * 7.2 + 34.0).clamp(78.0, 165.0);
    let pill_rect = D2D_RECT_F {
        left: title_x + 114.0,
        top: 14.0,
        right: title_x + 114.0 + pill_w,
        bottom: 40.0,
    };
    let pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_rect,
        radiusX: 13.0,
        radiusY: 13.0,
    };
    rt.FillRoundedRectangle(&pill_rr, &br.surface);
    rt.DrawRoundedRectangle(&pill_rr, &br.border, 1.0, None);
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: pill_rect.left + 12.0,
                y: 27.0,
            },
            radiusX: 3.2,
            radiusY: 3.2,
        },
        if state.active_profile_name.is_some() {
            &br.success
        } else {
            &br.accent
        },
    );
    draw_text(
        rt,
        prof_label,
        &state.fmt_small,
        D2D_RECT_F {
            left: pill_rect.left + 21.0,
            top: pill_rect.top,
            right: pill_rect.right - 8.0,
            bottom: pill_rect.bottom,
        },
        &br.sec,
    );

    // Right buttons: Refresh (`↻`) and Close (`✕`)
    let close_rect = D2D_RECT_F {
        left: w - pad - 30.0,
        top: 13.0,
        right: w - pad,
        bottom: 41.0,
    };
    draw_pill_button(
        rt,
        state,
        br,
        close_rect,
        "✕",
        false,
        InternalAction::CloseWindow,
    );

    let refresh_rect = D2D_RECT_F {
        left: close_rect.left - 36.0,
        top: 13.0,
        right: close_rect.left - 6.0,
        bottom: 41.0,
    };
    draw_pill_button(
        rt,
        state,
        br,
        refresh_rect,
        "↻",
        false,
        InternalAction::External(DeckEvent::RefreshDevices),
    );

    // Subtle bottom hairline
    rt.DrawLine(
        D2D_POINT_2F {
            x: 0.0,
            y: HEADER_H,
        },
        D2D_POINT_2F { x: w, y: HEADER_H },
        &br.border,
        1.0,
        None,
    );
}

unsafe fn draw_device_strip(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
    top: f32,
) -> f32 {
    if state.snapshots.is_empty() {
        return top;
    }
    let count = state.snapshots.len();
    let gap = 8.0f32;
    let avail = w - 2.0 * pad;
    let item_w = ((avail - gap * (count.saturating_sub(1) as f32)) / (count as f32)).clamp(112.0, avail);
    let h = 42.0f32;

    for i in 0..count {
        let left = pad + (i as f32) * (item_w + gap);
        if left + 40.0 > w - pad + 2.0 {
            break;
        }
        let rect = D2D_RECT_F {
            left,
            top,
            right: (left + item_w).min(w - pad),
            bottom: top + h,
        };
        let selected = i == state.selected_device_idx;
        let hovered = pt_in_rect(state.mouse_x, state.mouse_y, &rect);
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: 11.0,
            radiusY: 11.0,
        };

        if selected {
            rt.FillRoundedRectangle(&rr, &br.accent_soft);
            rt.DrawRoundedRectangle(&rr, &br.accent, 1.3, None);
        } else {
            rt.FillRoundedRectangle(&rr, if hovered { &br.hover } else { &br.surface });
            rt.DrawRoundedRectangle(&rr, &br.border, 1.0, None);
        }

        let d_name = state.snapshots[i].name.clone();
        let d_online = state.snapshots[i].online;
        let d_transport = state.snapshots[i].transport.badge_label();
        let bat_str = if !d_online {
            "ASLEEP".to_string()
        } else if let Some(b) = &state.snapshots[i].battery {
            let bolt = if b.charging.is_charging() { "⚡" } else { "" };
            format!("{}%{bolt}", b.percentage)
        } else {
            "WIRED".to_string()
        };

        draw_text(
            rt,
            &d_name,
            &state.fmt_card_title,
            D2D_RECT_F {
                left: rect.left + 11.0,
                top: rect.top + 3.0,
                right: rect.right - 48.0,
                bottom: rect.top + 23.0,
            },
            &br.text,
        );
        draw_text(
            rt,
            d_transport,
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: rect.left + 11.0,
                top: rect.top + 22.0,
                right: rect.right - 48.0,
                bottom: rect.bottom - 3.0,
            },
            if selected { &br.accent_txt } else { &br.tert },
        );
        draw_text(
            rt,
            &bat_str,
            &state.fmt_mono_right,
            D2D_RECT_F {
                left: rect.right - 58.0,
                top: rect.top + 4.0,
                right: rect.right - 10.0,
                bottom: rect.bottom - 4.0,
            },
            if !d_online {
                &br.tert
            } else {
                &br.success
            },
        );

        state.hit_regions.push(HitRegion {
            rect,
            action: InternalAction::SelectDevice(i),
        });
    }

    top + h
}

unsafe fn draw_tab_bar(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
    top: f32,
) -> f32 {
    let bar_h = 34.0f32;
    let bar_rect = D2D_RECT_F {
        left: pad,
        top,
        right: w - pad,
        bottom: top + bar_h,
    };
    let bar_rr = D2D1_ROUNDED_RECT {
        rect: bar_rect,
        radiusX: 17.0,
        radiusY: 17.0,
    };
    rt.FillRoundedRectangle(&bar_rr, &br.surface);
    rt.DrawRoundedRectangle(&bar_rr, &br.border, 1.0, None);

    let tabs = DeckTab::all();
    let seg_w = (bar_rect.right - bar_rect.left - 6.0) / (tabs.len() as f32);
    for (idx, &(tab, label)) in tabs.iter().enumerate() {
        let s_left = bar_rect.left + 3.0 + (idx as f32) * seg_w;
        let seg_rect = D2D_RECT_F {
            left: s_left,
            top: top + 3.0,
            right: s_left + seg_w,
            bottom: top + bar_h - 3.0,
        };
        let active = state.active_tab == tab;
        let hovered = pt_in_rect(state.mouse_x, state.mouse_y, &seg_rect);
        if active {
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: seg_rect,
                    radiusX: 14.0,
                    radiusY: 14.0,
                },
                &br.accent,
            );
        } else if hovered {
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: seg_rect,
                    radiusX: 14.0,
                    radiusY: 14.0,
                },
                &br.raised,
            );
        }

        let wide: Vec<u16> = label.encode_utf16().collect();
        let _ = state.fmt_eyebrow.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        rt.DrawText(
            &wide,
            &state.fmt_eyebrow,
            &seg_rect,
            if active { &br.text } else { &br.sec },
            Default::default(),
            Default::default(),
        );
        let _ = state.fmt_eyebrow.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);

        state.hit_regions.push(HitRegion {
            rect: seg_rect,
            action: InternalAction::SelectTab(tab),
        });
    }

    top + bar_h
}

/// Draws an Archytas Studio `GlowCard` (`#0F1013` rounded surface + cursor-tracking radial cobalt border & ambient halo!).
unsafe fn draw_glow_card(
    rt: &ID2D1HwndRenderTarget,
    state: &DeckState,
    br: &Brushes,
    rect: D2D_RECT_F,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: CARD_RADIUS,
        radiusY: CARD_RADIUS,
    };
    rt.FillRoundedRectangle(&rr, &br.surface);

    if state.config.general.cursor_glow_effects {
        let mx = state.mouse_x;
        let my = state.mouse_y;
        let near_x = mx.clamp(rect.left, rect.right);
        let near_y = my.clamp(rect.top, rect.bottom);
        let dist_sq = (mx - near_x).powi(2) + (my - near_y).powi(2);

        if dist_sq < 260.0 * 260.0 {
            // Soft surface glow (`rgba(0,71,255,0.16)` -> `transparent` over 280px radius)
            let fill_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba_hex(0x0047FF, 0.16),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: COLOR_TRANSPARENT_ACCENT,
                },
            ];
            if let Ok(gsc) =
                rt.CreateGradientStopCollection(&fill_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            {
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: D2D_POINT_2F { x: mx, y: my },
                    gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                    radiusX: 280.0,
                    radiusY: 280.0,
                };
                if let Ok(rad_fill) = rt.CreateRadialGradientBrush(&props, None, &gsc) {
                    rt.FillRoundedRectangle(&rr, &rad_fill);
                }
            }

            // Crisp cursor-lit 1px cobalt border stroke (`#1A5CFF` -> `#23252B` over 230px radius)
            let border_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgb_hex(0x2B6BFF),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: COLOR_BORDER,
                },
            ];
            if let Ok(gsc) = rt.CreateGradientStopCollection(
                &border_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: D2D_POINT_2F { x: mx, y: my },
                    gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                    radiusX: 230.0,
                    radiusY: 230.0,
                };
                if let Ok(rad_border) = rt.CreateRadialGradientBrush(&props, None, &gsc) {
                    rt.DrawRoundedRectangle(&rr, &rad_border, 1.1, None);
                    return;
                }
            }
        }
    }

    rt.DrawRoundedRectangle(&rr, &br.border, 1.0, None);
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_archytas_slider(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    track_rect: D2D_RECT_F,
    val: f32,
    min: f32,
    max: f32,
    device_id: &str,
    kind: SliderKind,
    viewport_top: f32,
    viewport_bot: f32,
) {
    let frac = ((val - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
    let cy = (track_rect.top + track_rect.bottom) * 0.5;
    let bar_h = 6.0f32;
    let full_bar = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: track_rect.left,
            top: cy - bar_h * 0.5,
            right: track_rect.right,
            bottom: cy + bar_h * 0.5,
        },
        radiusX: 3.0,
        radiusY: 3.0,
    };
    rt.FillRoundedRectangle(&full_bar, &br.raised);

    let thumb_x = track_rect.left + frac * (track_rect.right - track_rect.left);
    if thumb_x > track_rect.left + 1.0 {
        let fill_bar = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: track_rect.left,
                top: cy - bar_h * 0.5,
                right: thumb_x,
                bottom: cy + bar_h * 0.5,
            },
            radiusX: 3.0,
            radiusY: 3.0,
        };
        rt.FillRoundedRectangle(&fill_bar, &br.accent);
    }

    let hover_box = D2D_RECT_F {
        left: track_rect.left - 8.0,
        top: cy - 13.0,
        right: track_rect.right + 8.0,
        bottom: cy + 13.0,
    };
    let is_dragging = state
        .dragging_slider
        .as_ref()
        .map(|(s, _)| s.kind == kind)
        .unwrap_or(false);
    let hovered = is_dragging || pt_in_rect(state.mouse_x, state.mouse_y, &hover_box);

    // Signature Archytas 6px `--accent-soft` spread ring around thumb on hover/drag!
    if hovered {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: thumb_x, y: cy },
                radiusX: 14.0,
                radiusY: 14.0,
            },
            &br.accent_soft,
        );
    }
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: thumb_x, y: cy },
            radiusX: 8.5,
            radiusY: 8.5,
        },
        &br.text,
    );

    if cy >= viewport_top && cy <= viewport_bot {
        state.slider_regions.push(SliderRegion {
            rect: track_rect,
            device_id: device_id.to_string(),
            kind,
            min,
            max,
        });
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_pill_button(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    rect: D2D_RECT_F,
    label: &str,
    active: bool,
    action: InternalAction,
) {
    let hovered = pt_in_rect(state.mouse_x, state.mouse_y, &rect);
    let radius = ((rect.bottom - rect.top) * 0.5).min(PILL_RADIUS);
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    };

    if active {
        rt.FillRoundedRectangle(&rr, &br.accent);
    } else {
        rt.FillRoundedRectangle(&rr, if hovered { &br.hover } else { &br.raised });
        rt.DrawRoundedRectangle(&rr, &br.border, 1.0, None);
    }

    draw_text(
        rt,
        label,
        &state.fmt_pill,
        rect,
        if active { &br.text } else { &br.sec },
    );

    state.hit_regions.push(HitRegion { rect, action });
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_toggle_row(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    left: f32,
    right: f32,
    top: f32,
    title: &str,
    subtitle: &str,
    enabled: bool,
    action: InternalAction,
) -> f32 {
    let row_h = if subtitle.is_empty() { 34.0 } else { 44.0 };
    draw_text(
        rt,
        title,
        &state.fmt_body,
        D2D_RECT_F {
            left,
            top,
            right: right - 56.0,
            bottom: top + 22.0,
        },
        &br.text,
    );
    if !subtitle.is_empty() {
        draw_text(
            rt,
            subtitle,
            &state.fmt_small,
            D2D_RECT_F {
                left,
                top: top + 20.0,
                right: right - 56.0,
                bottom: top + row_h,
            },
            &br.tert,
        );
    }

    let sw_w = 42.0f32;
    let sw_h = 22.0f32;
    let sw_top = top + (row_h - sw_h) * 0.5 - 1.0;
    let sw_rect = D2D_RECT_F {
        left: right - sw_w,
        top: sw_top,
        right,
        bottom: sw_top + sw_h,
    };
    let sw_rr = D2D1_ROUNDED_RECT {
        rect: sw_rect,
        radiusX: 11.0,
        radiusY: 11.0,
    };
    if enabled {
        rt.FillRoundedRectangle(&sw_rr, &br.accent);
    } else {
        rt.FillRoundedRectangle(&sw_rr, &br.raised);
        rt.DrawRoundedRectangle(&sw_rr, &br.border, 1.0, None);
    }
    let knob_x = if enabled {
        sw_rect.right - 11.0
    } else {
        sw_rect.left + 11.0
    };
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: knob_x,
                y: sw_top + 11.0,
            },
            radiusX: 7.5,
            radiusY: 7.5,
        },
        &br.text,
    );

    state.hit_regions.push(HitRegion {
        rect: D2D_RECT_F {
            left,
            top,
            right,
            bottom: top + row_h,
        },
        action,
    });

    top + row_h
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_device_tab(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
    mut y: f32,
    vp_top: f32,
    vp_bot: f32,
) -> f32 {
    if state.snapshots.is_empty() {
        let card = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + 150.0,
        };
        draw_glow_card(rt, state, br, card);
        draw_text(
            rt,
            "NO LOGITECH PERIPHERALS DETECTED",
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: card.left + 18.0,
                top: card.top + 18.0,
                right: card.right - 18.0,
                bottom: card.top + 36.0,
            },
            &br.accent_txt,
        );
        draw_text(
            rt,
            "Connect any Logitech LIGHTSPEED, Logi Bolt, Unifying, USB, or Bluetooth LE peripheral.",
            &state.fmt_small,
            D2D_RECT_F {
                left: card.left + 18.0,
                top: card.top + 44.0,
                right: card.right - 18.0,
                bottom: card.top + 74.0,
            },
            &br.sec,
        );
        draw_pill_button(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: card.left + 18.0,
                top: card.top + 92.0,
                right: card.left + 178.0,
                bottom: card.top + 126.0,
            },
            "Scan Hardware Now",
            true,
            InternalAction::External(DeckEvent::RefreshDevices),
        );
        return card.bottom + 14.0;
    }

    let dev = state.snapshots[state.selected_device_idx].clone();
    let cl = pad + 18.0;
    let cr = w - pad - 18.0;

    // -----------------------------------------------------------------------
    // Card 1: Device Hero Telemetry + Battery + Easy-Switch Hosts
    // -----------------------------------------------------------------------
    let has_hosts = dev.host_switch.is_some();
    let has_conflict = dev.sharing_conflict.is_some();
    let hero_h = 114.0
        + if has_hosts { 44.0 } else { 0.0 }
        + if !dev.online || has_conflict { 34.0 } else { 0.0 };
    let hero_card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + hero_h,
    };
    draw_glow_card(rt, state, br, hero_card);

    let proto_str = dev
        .protocol_version
        .map(|(maj, min)| format!(" • HID++ {maj}.{min}"))
        .unwrap_or_default();
    let fw_str = dev
        .firmware_version
        .as_deref()
        .map(|f| format!(" • {f}"))
        .unwrap_or_default();
    let eyebrow = format!(
        "{} • {}{}{}",
        dev.transport.badge_label(),
        dev.kind.label().to_ascii_uppercase(),
        proto_str,
        fw_str
    );
    draw_text(
        rt,
        &eyebrow,
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: y + 14.0,
            right: cr - 96.0,
            bottom: y + 32.0,
        },
        &br.accent_txt,
    );
    draw_text(
        rt,
        &dev.name,
        &state.fmt_h2,
        D2D_RECT_F {
            left: cl,
            top: y + 34.0,
            right: cr - 104.0,
            bottom: y + 64.0,
        },
        &br.text,
    );

    // Big tabular battery readout on the right
    if let Some(bat) = &dev.battery {
        let pct_str = format!("{}%", bat.percentage);
        let bat_brush = if bat.percentage <= state.config.general.low_battery_threshold {
            &br.error
        } else if bat.charging.is_charging() {
            &br.accent_txt
        } else {
            &br.text
        };
        draw_text(
            rt,
            &pct_str,
            &state.fmt_big_num,
            D2D_RECT_F {
                left: cr - 115.0,
                top: y + 14.0,
                right: cr,
                bottom: y + 54.0,
            },
            bat_brush,
        );
        draw_text(
            rt,
            bat.charging.status_label(),
            &state.fmt_mono_right,
            D2D_RECT_F {
                left: cr - 140.0,
                top: y + 52.0,
                right: cr,
                bottom: y + 70.0,
            },
            &br.sec,
        );

        // Segmented Archytas HourBar-style battery progress bar (20 crisp segments)
        let segs = 20;
        let seg_gap = 3.0f32;
        let total_w = cr - cl;
        let seg_w = (total_w - seg_gap * (segs as f32 - 1.0)) / (segs as f32);
        let lit_segs = ((bat.percentage as usize * segs + 49) / 100).clamp(1, segs);
        for s in 0..segs {
            let sx = cl + (s as f32) * (seg_w + seg_gap);
            let sr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: sx,
                    top: y + 82.0,
                    right: sx + seg_w,
                    bottom: y + 90.0,
                },
                radiusX: 2.0,
                radiusY: 2.0,
            };
            let fill: &ID2D1SolidColorBrush = if s < lit_segs {
                if bat.percentage <= state.config.general.low_battery_threshold {
                    &br.error
                } else if bat.charging.is_charging() {
                    &br.accent
                } else {
                    &br.success
                }
            } else {
                &br.raised
            };
            rt.FillRoundedRectangle(&sr, fill);
        }
    } else {
        let label = if dev.online { "DIRECT" } else { "SLEEPING" };
        draw_text(
            rt,
            label,
            &state.fmt_mono_right,
            D2D_RECT_F {
                left: cr - 120.0,
                top: y + 24.0,
                right: cr,
                bottom: y + 54.0,
            },
            if dev.online { &br.success } else { &br.tert },
        );
        let status_desc = if dev.online {
            "USB / Continuous Power — Zero battery drain"
        } else {
            "Device is in wireless power-save sleep. Move mouse or press any key to wake."
        };
        draw_text(
            rt,
            status_desc,
            &state.fmt_small,
            D2D_RECT_F {
                left: cl,
                top: y + 72.0,
                right: cr,
                bottom: y + 96.0,
            },
            &br.sec,
        );
    }

    let mut inner_y = y + 102.0;
    if let Some(conflict) = &dev.sharing_conflict {
        draw_text(
            rt,
            conflict,
            &state.fmt_small,
            D2D_RECT_F {
                left: cl,
                top: inner_y,
                right: cr,
                bottom: inner_y + 24.0,
            },
            &br.warning,
        );
        inner_y += 28.0;
    } else if !dev.online {
        draw_pill_button(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: cl,
                top: inner_y + 2.0,
                right: cl + 165.0,
                bottom: inner_y + 30.0,
            },
            "Probe & Wake Slot",
            false,
            InternalAction::External(DeckEvent::RefreshDevices),
        );
        inner_y += 34.0;
    }

    // Easy-Switch Host buttons (`1 / 2 / 3`)
    if let Some(hs) = &dev.host_switch {
        draw_text(
            rt,
            "EASY-SWITCH HOST",
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: inner_y + 6.0,
                right: cl + 140.0,
                bottom: inner_y + 34.0,
            },
            &br.tert,
        );
        let pill_w = 78.0f32;
        for h in 0..hs.num_hosts {
            let px = cr - ((hs.num_hosts - h) as f32) * (pill_w + 6.0) + 6.0;
            let host_label = hs
                .host_names
                .get(h as usize)
                .cloned()
                .unwrap_or_else(|| format!("Host {}", h + 1));
            draw_pill_button(
                rt,
                state,
                br,
                D2D_RECT_F {
                    left: px,
                    top: inner_y + 4.0,
                    right: px + pill_w,
                    bottom: inner_y + 32.0,
                },
                &host_label,
                h == hs.current_host,
                InternalAction::External(DeckEvent::Hardware(HardwareCommand::SwitchHost {
                    device_id: Some(dev.id.clone()),
                    host_index: h,
                })),
            );
        }
    }

    y = hero_card.bottom + 12.0;

    // -----------------------------------------------------------------------
    // Card 2: Sensor, DPI & Polling Rate (if supported by device)
    // -----------------------------------------------------------------------
    if dev.dpi.is_some() || dev.report_rate.is_some() {
        let card_h = match (&dev.dpi, &dev.report_rate) {
            (Some(_), Some(_)) => 192.0,
            (Some(_), None) => 142.0,
            (None, Some(_)) => 88.0,
            (None, None) => 0.0,
        };
        let card = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + card_h,
        };
        draw_glow_card(rt, state, br, card);

        let mut ry = y + 14.0;
        draw_text(
            rt,
            "SENSOR & PRECISION",
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cl + 180.0,
                bottom: ry + 20.0,
            },
            &br.tert,
        );

        if let Some(dpi) = &dev.dpi {
            let live_dpi = state
                .dragging_slider
                .as_ref()
                .and_then(|(s, v)| match s.kind {
                    SliderKind::Dpi { min, max, step } if s.device_id == dev.id => {
                        let st = step.max(1) as f32;
                        Some(
                            (min as f32 + ((v - min as f32) / st).round() * st)
                                .clamp(min as f32, max as f32) as u16,
                        )
                    }
                    _ => None,
                })
                .unwrap_or(dpi.current_dpi);

            draw_text(
                rt,
                &format!("{live_dpi} DPI"),
                &state.fmt_mono_right,
                D2D_RECT_F {
                    left: cr - 120.0,
                    top: ry,
                    right: cr,
                    bottom: ry + 20.0,
                },
                &br.accent_txt,
            );
            ry += 28.0;

            // Preset stage pills
            let count = dpi.presets.len().max(1);
            let gap = 6.0f32;
            let pw = ((cr - cl) - gap * (count as f32 - 1.0)) / (count as f32);
            for (idx, &stage_val) in dpi.presets.iter().enumerate() {
                let lx = cl + (idx as f32) * (pw + gap);
                draw_pill_button(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: lx,
                        top: ry,
                        right: lx + pw,
                        bottom: ry + 30.0,
                    },
                    &stage_val.to_string(),
                    stage_val == live_dpi,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetDpi {
                            device_id: dev.id.clone(),
                            dpi: stage_val,
                        },
                    }),
                );
            }
            ry += 40.0;

            // Fine Archytas range slider
            draw_archytas_slider(
                rt,
                state,
                br,
                D2D_RECT_F {
                    left: cl + 4.0,
                    top: ry,
                    right: cr - 4.0,
                    bottom: ry + 24.0,
                },
                live_dpi as f32,
                dpi.min_dpi as f32,
                dpi.max_dpi as f32,
                &dev.id,
                SliderKind::Dpi {
                    min: dpi.min_dpi,
                    max: dpi.max_dpi,
                    step: dpi.step_dpi,
                },
                vp_top,
                vp_bot,
            );
            ry += 34.0;
        } else {
            ry += 26.0;
        }

        if let Some(rr_state) = &dev.report_rate {
            draw_text(
                rt,
                "Report Rate",
                &state.fmt_body,
                D2D_RECT_F {
                    left: cl,
                    top: ry,
                    right: cl + 110.0,
                    bottom: ry + 30.0,
                },
                &br.sec,
            );
            let rates: Vec<u16> = rr_state.supported_hz.iter().copied().take(5).collect();
            let pw = 64.0f32;
            for (i, &hz) in rates.iter().enumerate() {
                let lx = cr - ((rates.len() - i) as f32) * (pw + 5.0) + 5.0;
                let lbl = if hz >= 1000 && hz % 1000 == 0 {
                    format!("{}K Hz", hz / 1000)
                } else {
                    format!("{hz} Hz")
                };
                draw_pill_button(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: lx,
                        top: ry + 1.0,
                        right: lx + pw,
                        bottom: ry + 29.0,
                    },
                    &lbl,
                    hz == rr_state.current_hz,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetReportRate {
                            device_id: dev.id.clone(),
                            hz,
                        },
                    }),
                );
            }
        }

        y = card.bottom + 12.0;
    }

    // -----------------------------------------------------------------------
    // Card 3: MagSpeed SmartShift, Smooth Hi-Res Wheel & Thumbwheel (MX Mice!)
    // -----------------------------------------------------------------------
    if dev.smartshift.is_some() || dev.hires_scroll.is_some() || dev.thumbwheel.is_some() {
        let mut card_h = 46.0f32;
        if dev.smartshift.is_some() {
            card_h += 116.0;
        }
        if dev.hires_scroll.is_some() {
            card_h += 72.0;
        }
        if dev.thumbwheel.is_some() {
            card_h += 36.0;
        }

        let card = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + card_h,
        };
        draw_glow_card(rt, state, br, card);

        let mut ry = y + 14.0;
        draw_text(
            rt,
            "MAGSPEED & SCROLLING",
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cr,
                bottom: ry + 20.0,
            },
            &br.tert,
        );
        ry += 26.0;

        if let Some(ss) = &dev.smartshift {
            draw_text(
                rt,
                "Wheel Mode",
                &state.fmt_body,
                D2D_RECT_F {
                    left: cl,
                    top: ry,
                    right: cl + 120.0,
                    bottom: ry + 30.0,
                },
                &br.text,
            );
            for (idx, mode) in [WheelMode::Ratchet, WheelMode::FreeSpin].into_iter().enumerate() {
                let lx = cr - (2 - idx) as f32 * 104.0 + 6.0;
                draw_pill_button(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: lx,
                        top: ry + 1.0,
                        right: lx + 98.0,
                        bottom: ry + 29.0,
                    },
                    mode.label(),
                    ss.wheel_mode == mode,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetSmartShift {
                            device_id: dev.id.clone(),
                            mode,
                            auto_disengage: ss.auto_disengage,
                            threshold: ss.threshold,
                        },
                    }),
                );
            }
            ry += 36.0;

            ry = draw_toggle_row(
                rt,
                state,
                br,
                cl,
                cr,
                ry,
                "SmartShift Auto Free-Spin",
                "",
                ss.auto_disengage,
                InternalAction::External(DeckEvent::SaveDeviceHardware {
                    device_id: dev.id.clone(),
                    cmd: HardwareCommand::SetSmartShift {
                        device_id: dev.id.clone(),
                        mode: WheelMode::Ratchet,
                        auto_disengage: !ss.auto_disengage,
                        threshold: ss.threshold,
                    },
                }),
            );

            draw_text(
                rt,
                "Torque Sensitivity",
                &state.fmt_small,
                D2D_RECT_F {
                    left: cl,
                    top: ry + 2.0,
                    right: cl + 130.0,
                    bottom: ry + 22.0,
                },
                &br.sec,
            );
            draw_text(
                rt,
                &format!("{}/50", ss.threshold),
                &state.fmt_mono_right,
                D2D_RECT_F {
                    left: cr - 60.0,
                    top: ry + 2.0,
                    right: cr,
                    bottom: ry + 22.0,
                },
                &br.accent_txt,
            );
            draw_archytas_slider(
                rt,
                state,
                br,
                D2D_RECT_F {
                    left: cl + 134.0,
                    top: ry,
                    right: cr - 58.0,
                    bottom: ry + 24.0,
                },
                ss.threshold as f32,
                1.0,
                50.0,
                &dev.id,
                SliderKind::SmartShiftTorque {
                    auto: ss.auto_disengage,
                    mode: ss.wheel_mode,
                },
                vp_top,
                vp_bot,
            );
            ry += 32.0;
        }

        if let Some(hr) = &dev.hires_scroll {
            ry = draw_toggle_row(
                rt,
                state,
                br,
                cl,
                cr,
                ry,
                "Smooth High-Resolution Scroll",
                "",
                hr.hires_enabled,
                InternalAction::External(DeckEvent::SaveDeviceHardware {
                    device_id: dev.id.clone(),
                    cmd: HardwareCommand::SetHiResScroll {
                        device_id: dev.id.clone(),
                        hires_enabled: !hr.hires_enabled,
                        inverted: hr.inverted,
                    },
                }),
            );
            ry = draw_toggle_row(
                rt,
                state,
                br,
                cl,
                cr,
                ry,
                "Natural (Inverted) Vertical Scroll",
                "",
                hr.inverted,
                InternalAction::External(DeckEvent::SaveDeviceHardware {
                    device_id: dev.id.clone(),
                    cmd: HardwareCommand::SetHiResScroll {
                        device_id: dev.id.clone(),
                        hires_enabled: hr.hires_enabled,
                        inverted: !hr.inverted,
                    },
                }),
            );
        }

        if let Some(tw) = &dev.thumbwheel {
            let _ = draw_toggle_row(
                rt,
                state,
                br,
                cl,
                cr,
                ry,
                "Invert Horizontal Thumbwheel",
                "",
                tw.inverted,
                InternalAction::External(DeckEvent::SaveDeviceHardware {
                    device_id: dev.id.clone(),
                    cmd: HardwareCommand::SetThumbwheel {
                        device_id: dev.id.clone(),
                        inverted: !tw.inverted,
                        diverted: tw.diverted,
                    },
                }),
            );
        }

        y = card.bottom + 12.0;
    }

    // -----------------------------------------------------------------------
    // Card 4: MX Master 4 Haptic Sense Engine (`0x19B0`)
    // -----------------------------------------------------------------------
    if let Some(hp) = &dev.haptic {
        let card_h = 182.0f32;
        let card = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + card_h,
        };
        draw_glow_card(rt, state, br, card);

        let mut ry = y + 14.0;
        draw_text(
            rt,
            "HAPTIC SENSE ENGINE (0x19B0)",
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cr,
                bottom: ry + 20.0,
            },
            &br.accent_txt,
        );
        ry += 24.0;

        ry = draw_toggle_row(
            rt,
            state,
            br,
            cl,
            cr,
            ry,
            "Tactile Haptic Feedback",
            "",
            hp.enabled,
            InternalAction::External(DeckEvent::SaveDeviceHardware {
                device_id: dev.id.clone(),
                cmd: HardwareCommand::SetHaptic {
                    device_id: dev.id.clone(),
                    enabled: !hp.enabled,
                    level: hp.level,
                },
            }),
        );

        draw_text(
            rt,
            "Intensity",
            &state.fmt_small,
            D2D_RECT_F {
                left: cl,
                top: ry + 2.0,
                right: cl + 80.0,
                bottom: ry + 22.0,
            },
            &br.sec,
        );
        draw_text(
            rt,
            &format!("{}%", hp.level),
            &state.fmt_mono_right,
            D2D_RECT_F {
                left: cr - 52.0,
                top: ry + 2.0,
                right: cr,
                bottom: ry + 22.0,
            },
            &br.accent_txt,
        );
        draw_archytas_slider(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: cl + 82.0,
                top: ry,
                right: cr - 52.0,
                bottom: ry + 24.0,
            },
            hp.level as f32,
            0.0,
            100.0,
            &dev.id,
            SliderKind::HapticLevel {
                enabled: hp.enabled,
            },
            vp_top,
            vp_bot,
        );
        ry += 32.0;

        // Live Waveform Test Buttons (2 rows x 3 columns)
        let presets = &HapticWaveform::all_presets()[..6];
        let cols = 3usize;
        let gap = 6.0f32;
        let btn_w = ((cr - cl) - gap * 2.0) / 3.0;
        for (i, &wf) in presets.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let bx = cl + (col as f32) * (btn_w + gap);
            let by = ry + (row as f32) * 32.0;
            draw_pill_button(
                rt,
                state,
                br,
                D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + btn_w,
                    bottom: by + 27.0,
                },
                wf.label(),
                false,
                InternalAction::External(DeckEvent::Hardware(
                    HardwareCommand::PlayHapticWaveform {
                        device_id: Some(dev.id.clone()),
                        waveform: wf,
                    },
                )),
            );
        }

        y = card.bottom + 12.0;
    }

    // -----------------------------------------------------------------------
    // Card 5: LIGHTSYNC RGB & Backlight (`0x8071` G515 TKL / `0x8070` G Pro / `0x1982` MX Keys)
    // -----------------------------------------------------------------------
    if let Some(lt) = &dev.lighting {
        let is_rgb = lt.protocol != crate::types::LightingProtocol::Backlight1982;
        let card_h = if is_rgb { 282.0 } else { 126.0 };
        let card = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + card_h,
        };
        draw_glow_card(rt, state, br, card);

        let mut ry = y + 14.0;
        draw_text(
            rt,
            if is_rgb {
                "LIGHTSYNC RGB ENGINE"
            } else {
                "KEYBOARD BACKLIGHT"
            },
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cr - 80.0,
                bottom: ry + 20.0,
            },
            &br.tert,
        );
        draw_text(
            rt,
            &format!("#{:02X}{:02X}{:02X}", lt.rgb[0], lt.rgb[1], lt.rgb[2]),
            &state.fmt_mono_right,
            D2D_RECT_F {
                left: cr - 90.0,
                top: ry,
                right: cr,
                bottom: ry + 20.0,
            },
            &br.accent_txt,
        );
        ry += 26.0;

        // Effect Mode Pills (`Static`, `Breathing`, `Cycle`, `Wave`, `Off`)
        let effects: &[RgbEffectKind] = if is_rgb {
            RgbEffectKind::all()
        } else {
            &[RgbEffectKind::Static, RgbEffectKind::Off]
        };
        let gap = 6.0f32;
        let ew = ((cr - cl) - gap * (effects.len() as f32 - 1.0)) / (effects.len() as f32);
        for (i, &eff) in effects.iter().enumerate() {
            let ex = cl + (i as f32) * (ew + gap);
            draw_pill_button(
                rt,
                state,
                br,
                D2D_RECT_F {
                    left: ex,
                    top: ry,
                    right: ex + ew,
                    bottom: ry + 29.0,
                },
                eff.label(),
                lt.effect == eff,
                InternalAction::External(DeckEvent::SaveDeviceHardware {
                    device_id: dev.id.clone(),
                    cmd: HardwareCommand::SetLighting {
                        device_id: dev.id.clone(),
                        effect: eff,
                        rgb: lt.rgb,
                        brightness: lt.brightness,
                        speed: lt.speed,
                    },
                }),
            );
        }
        ry += 38.0;

        if is_rgb {
            // 8 Curated Swatch Circles
            let sw_count = RGB_SWATCH_PRESETS.len();
            let step_x = (cr - cl) / (sw_count as f32);
            for (i, &(_name, swatch_rgb)) in RGB_SWATCH_PRESETS.iter().enumerate() {
                let cx = cl + step_x * (i as f32 + 0.5);
                let cy_sw = ry + 13.0;
                let selected = lt.rgb == swatch_rgb && lt.effect != RgbEffectKind::Off;
                if selected {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy_sw },
                            radiusX: 14.0,
                            radiusY: 14.0,
                        },
                        &br.text,
                        1.6,
                        None,
                    );
                }
                if let Ok(sw_br) = rt.CreateSolidColorBrush(&rgb_bytes(swatch_rgb, 1.0), None) {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy_sw },
                            radiusX: 10.5,
                            radiusY: 10.5,
                        },
                        &sw_br,
                    );
                }
                state.hit_regions.push(HitRegion {
                    rect: D2D_RECT_F {
                        left: cx - 15.0,
                        top: cy_sw - 15.0,
                        right: cx + 15.0,
                        bottom: cy_sw + 15.0,
                    },
                    action: InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetLighting {
                            device_id: dev.id.clone(),
                            effect: if lt.effect == RgbEffectKind::Off {
                                RgbEffectKind::Static
                            } else {
                                lt.effect
                            },
                            rgb: swatch_rgb,
                            brightness: lt.brightness.max(25),
                            speed: lt.speed,
                        },
                    }),
                });
            }
            ry += 34.0;

            // Custom R / G / B sliders
            for (ch_idx, ch_label) in [(0usize, "R"), (1, "G"), (2, "B")] {
                draw_text(
                    rt,
                    ch_label,
                    &state.fmt_eyebrow,
                    D2D_RECT_F {
                        left: cl,
                        top: ry,
                        right: cl + 20.0,
                        bottom: ry + 22.0,
                    },
                    &br.sec,
                );
                draw_text(
                    rt,
                    &lt.rgb[ch_idx].to_string(),
                    &state.fmt_mono_right,
                    D2D_RECT_F {
                        left: cr - 42.0,
                        top: ry,
                        right: cr,
                        bottom: ry + 22.0,
                    },
                    &br.sec,
                );
                draw_archytas_slider(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: cl + 24.0,
                        top: ry,
                        right: cr - 46.0,
                        bottom: ry + 22.0,
                    },
                    lt.rgb[ch_idx] as f32,
                    0.0,
                    255.0,
                    &dev.id,
                    SliderKind::RgbChannel {
                        channel: ch_idx,
                        effect: lt.effect,
                        rgb: lt.rgb,
                        brightness: lt.brightness,
                        speed: lt.speed,
                    },
                    vp_top,
                    vp_bot,
                );
                ry += 25.0;
            }
            ry += 4.0;
        }

        // Brightness slider
        draw_text(
            rt,
            "Brightness",
            &state.fmt_small,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cl + 85.0,
                bottom: ry + 22.0,
            },
            &br.sec,
        );
        draw_text(
            rt,
            &format!("{}%", lt.brightness),
            &state.fmt_mono_right,
            D2D_RECT_F {
                left: cr - 50.0,
                top: ry,
                right: cr,
                bottom: ry + 22.0,
            },
            &br.accent_txt,
        );
        draw_archytas_slider(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: cl + 90.0,
                top: ry,
                right: cr - 54.0,
                bottom: ry + 22.0,
            },
            lt.brightness as f32,
            0.0,
            100.0,
            &dev.id,
            SliderKind::RgbBrightness {
                effect: lt.effect,
                rgb: lt.rgb,
                speed: lt.speed,
            },
            vp_top,
            vp_bot,
        );
        ry += 28.0;

        if is_rgb {
            draw_text(
                rt,
                "Effect Speed",
                &state.fmt_small,
                D2D_RECT_F {
                    left: cl,
                    top: ry,
                    right: cl + 85.0,
                    bottom: ry + 22.0,
                },
                &br.sec,
            );
            draw_text(
                rt,
                &format!("{}/10", lt.speed),
                &state.fmt_mono_right,
                D2D_RECT_F {
                    left: cr - 50.0,
                    top: ry,
                    right: cr,
                    bottom: ry + 22.0,
                },
                &br.sec,
            );
            draw_archytas_slider(
                rt,
                state,
                br,
                D2D_RECT_F {
                    left: cl + 90.0,
                    top: ry,
                    right: cr - 54.0,
                    bottom: ry + 22.0,
                },
                lt.speed as f32,
                1.0,
                10.0,
                &dev.id,
                SliderKind::RgbSpeed {
                    effect: lt.effect,
                    rgb: lt.rgb,
                    brightness: lt.brightness,
                },
                vp_top,
                vp_bot,
            );
        }

        y = card.bottom + 12.0;
    }

    // -----------------------------------------------------------------------
    // Card 6: Keyboard Controls & Onboard Memory Profiles (`0x8100`, `0x40A3`, `0x4522`)
    // -----------------------------------------------------------------------
    if dev.keyboard_features.is_some() || dev.onboard_profiles.is_some() {
        let mut card_h = 48.0f32;
        if let Some(kf) = &dev.keyboard_features {
            if kf.fn_inverted.is_some() {
                card_h += 36.0;
            }
            if kf.game_mode_enabled.is_some() {
                card_h += 36.0;
            }
        }
        if dev.onboard_profiles.is_some() {
            card_h += 74.0;
        }

        let card = D2D_RECT_F {
            left: pad,
            top: y,
            right: w - pad,
            bottom: y + card_h,
        };
        draw_glow_card(rt, state, br, card);

        let mut ry = y + 14.0;
        draw_text(
            rt,
            "HARDWARE KEYS & ONBOARD MEMORY",
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cr,
                bottom: ry + 20.0,
            },
            &br.tert,
        );
        ry += 26.0;

        if let Some(kf) = &dev.keyboard_features {
            if let Some(fn_inv) = kf.fn_inverted {
                ry = draw_toggle_row(
                    rt,
                    state,
                    br,
                    cl,
                    cr,
                    ry,
                    "Standard F1–F12 Primary (Fn Inversion)",
                    "",
                    fn_inv,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetFnInversion {
                            device_id: dev.id.clone(),
                            inverted: !fn_inv,
                        },
                    }),
                );
            }
            if let Some(gm) = kf.game_mode_enabled {
                ry = draw_toggle_row(
                    rt,
                    state,
                    br,
                    cl,
                    cr,
                    ry,
                    "Game Mode (Lock Windows & Menu Keys)",
                    "",
                    gm,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetGameMode {
                            device_id: dev.id.clone(),
                            enabled: !gm,
                        },
                    }),
                );
            }
        }

        if let Some(op) = &dev.onboard_profiles {
            draw_text(
                rt,
                "Control Mode",
                &state.fmt_body,
                D2D_RECT_F {
                    left: cl,
                    top: ry + 2.0,
                    right: cl + 120.0,
                    bottom: ry + 30.0,
                },
                &br.text,
            );
            for (i, mode) in [OnboardMode::OnboardMemory, OnboardMode::SoftwareControl]
                .into_iter()
                .enumerate()
            {
                let lx = cr - (2 - i) as f32 * 132.0 + 6.0;
                draw_pill_button(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: lx,
                        top: ry + 2.0,
                        right: lx + 126.0,
                        bottom: ry + 30.0,
                    },
                    mode.label(),
                    op.mode == mode,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetOnboardMode {
                            device_id: dev.id.clone(),
                            mode,
                            slot: op.active_slot,
                        },
                    }),
                );
            }
            ry += 36.0;

            draw_text(
                rt,
                "Onboard Profile Slot",
                &state.fmt_small,
                D2D_RECT_F {
                    left: cl,
                    top: ry + 2.0,
                    right: cl + 150.0,
                    bottom: ry + 28.0,
                },
                &br.sec,
            );
            let slots = op.slot_count.clamp(1, 4);
            for slot in 1..=slots {
                let lx = cr - ((slots - slot + 1) as f32) * 56.0 + 6.0;
                draw_pill_button(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: lx,
                        top: ry + 2.0,
                        right: lx + 50.0,
                        bottom: ry + 28.0,
                    },
                    &format!("P{slot}"),
                    op.active_slot == slot && op.mode == OnboardMode::OnboardMemory,
                    InternalAction::External(DeckEvent::SaveDeviceHardware {
                        device_id: dev.id.clone(),
                        cmd: HardwareCommand::SetOnboardMode {
                            device_id: dev.id.clone(),
                            mode: OnboardMode::OnboardMemory,
                            slot,
                        },
                    }),
                );
            }
        }

        y = card.bottom + 12.0;
    }

    let _ = DeviceKind::Mouse;
    y
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_remaps_tab(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
    mut y: f32,
    _vp_top: f32,
    _vp_bot: f32,
) -> f32 {
    let cl = pad + 16.0;
    let cr = w - pad - 16.0;

    // 1. Profile Scope Selector Card (`Global` + Per-App Profiles)
    let prof_count = state.config.app_profiles.len() + 1;
    let rows = prof_count.div_ceil(3);
    let extra_h = if state.remap_scope.is_some() { 76.0 } else { 0.0 };
    let scope_card_h = 52.0 + (rows as f32) * 34.0 + extra_h;
    let scope_card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + scope_card_h,
    };
    draw_glow_card(rt, state, br, scope_card);

    let mut ry = y + 14.0;
    draw_text(
        rt,
        "PROFILE SCOPE (GLOBAL OR PER-APPLICATION)",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: ry,
            right: cr,
            bottom: ry + 20.0,
        },
        &br.accent_txt,
    );
    ry += 26.0;

    let cols = 3usize;
    let gap = 6.0f32;
    let btn_w = ((cr - cl) - gap * 2.0) / 3.0;
    draw_pill_button(
        rt,
        state,
        br,
        D2D_RECT_F {
            left: cl,
            top: ry,
            right: cl + btn_w,
            bottom: ry + 28.0,
        },
        "Global Default",
        state.remap_scope.is_none(),
        InternalAction::SelectRemapScope(None),
    );

    let prof_names: Vec<(usize, String, bool)> = state
        .config
        .app_profiles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let dot = if p.enabled { "● " } else { "" };
            (i, format!("{dot}{}", p.name), p.enabled)
        })
        .collect();

    for (i, label, _en) in prof_names {
        let slot = i + 1;
        let col = slot % cols;
        let row = slot / cols;
        let bx = cl + (col as f32) * (btn_w + gap);
        let by = ry + (row as f32) * 34.0;
        draw_pill_button(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: bx,
                top: by,
                right: bx + btn_w,
                bottom: by + 28.0,
            },
            &label,
            state.remap_scope == Some(i),
            InternalAction::SelectRemapScope(Some(i)),
        );
    }
    ry += (rows as f32) * 34.0 + 6.0;

    if let Some(p_idx) = state.remap_scope {
        if let Some(prof) = state.config.app_profiles.get(p_idx).cloned() {
            let exes = prof.executables.join(", ");
            ry = draw_toggle_row(
                rt,
                state,
                br,
                cl,
                cr,
                ry,
                &format!("Enable {} Profile", prof.name),
                &format!("Matches: {exes}"),
                prof.enabled,
                InternalAction::External(DeckEvent::ToggleAppProfile {
                    profile_idx: p_idx,
                    enabled: !prof.enabled,
                }),
            );

            // Optional Per-App DPI Override quick pills
            draw_text(
                rt,
                "App DPI:",
                &state.fmt_small,
                D2D_RECT_F {
                    left: cl,
                    top: ry + 2.0,
                    right: cl + 70.0,
                    bottom: ry + 26.0,
                },
                &br.sec,
            );
            let dpi_opts: &[(Option<u16>, &str)] = &[
                (None, "Keep"),
                (Some(800), "800"),
                (Some(1600), "1600"),
                (Some(3200), "3200"),
            ];
            for (k, &(d_opt, d_lbl)) in dpi_opts.iter().enumerate() {
                let lx = cl + 72.0 + (k as f32) * 64.0;
                draw_pill_button(
                    rt,
                    state,
                    br,
                    D2D_RECT_F {
                        left: lx,
                        top: ry + 1.0,
                        right: lx + 58.0,
                        bottom: ry + 26.0,
                    },
                    d_lbl,
                    prof.dpi_override == d_opt,
                    InternalAction::External(DeckEvent::SetAppProfileDpi {
                        profile_idx: p_idx,
                        dpi: d_opt,
                    }),
                );
            }
        }
    }

    y = scope_card.bottom + 12.0;

    // 2. Build trigger list (standard mouse triggers + any discovered G-keys / divertable controls on selected device)
    let mut triggers: Vec<LogicalTrigger> = LogicalTrigger::common_mouse_triggers().to_vec();
    if let Some(dev) = state.snapshots.get(state.selected_device_idx) {
        for ctrl in &dev.controls {
            if ctrl.divertable {
                if let Some(lt) = cid_to_logical_trigger(ctrl.cid) {
                    if !triggers.contains(&lt) {
                        triggers.push(lt);
                    }
                }
            }
        }
    }

    let picker_open_for_trigger = matches!(state.open_picker, Some(PickerTarget::Trigger(_)));
    let picker_h = if picker_open_for_trigger { 214.0 } else { 0.0 };
    let bind_card_h = 48.0 + (triggers.len() as f32) * 38.0 + picker_h;
    let bind_card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + bind_card_h,
    };
    draw_glow_card(rt, state, br, bind_card);

    let mut by = y + 14.0;
    draw_text(
        rt,
        "BUTTON, KEY & 4-WAY GESTURE BINDINGS",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: by,
            right: cr,
            bottom: by + 20.0,
        },
        &br.tert,
    );
    by += 26.0;

    for trig in triggers {
        let key = trigger_to_key(trig);
        let cur_action = match state.remap_scope {
            Some(p_idx) => state
                .config
                .app_profiles
                .get(p_idx)
                .and_then(|p| p.bindings.get(&key))
                .cloned()
                .unwrap_or(RemapAction::Passthrough),
            None => state
                .config
                .global_bindings
                .get(&key)
                .cloned()
                .unwrap_or(RemapAction::Passthrough),
        };

        let trig_name = match trig {
            LogicalTrigger::GKey(n) => format!("G-Key G{n}"),
            LogicalTrigger::HidppCid(cid) => format!("Control 0x{cid:04X}"),
            other => other.label().to_string(),
        };
        draw_text(
            rt,
            &trig_name,
            &state.fmt_body,
            D2D_RECT_F {
                left: cl,
                top: by,
                right: cl + 215.0,
                bottom: by + 32.0,
            },
            &br.text,
        );

        let is_open = state.open_picker == Some(PickerTarget::Trigger(trig));
        let is_custom = !matches!(cur_action, RemapAction::Passthrough);
        let btn_rect = D2D_RECT_F {
            left: cr - 205.0,
            top: by + 2.0,
            right: cr,
            bottom: by + 31.0,
        };
        draw_pill_button(
            rt,
            state,
            br,
            btn_rect,
            &cur_action.short_label(),
            is_open || is_custom,
            InternalAction::ToggleActionPicker(PickerTarget::Trigger(trig)),
        );
        by += 38.0;

        if is_open {
            by = draw_inline_action_picker(rt, state, br, cl, cr, by);
        }
    }

    bind_card.bottom + 12.0
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_actions_ring_tab(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
    mut y: f32,
    _vp_top: f32,
    _vp_bot: f32,
) -> f32 {
    let cl = pad + 18.0;
    let cr = w - pad - 18.0;

    // 1. Hero Launcher & Haptic Detent Card
    let hero = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + 132.0,
    };
    draw_glow_card(rt, state, br, hero);

    draw_text(
        rt,
        "MX MASTER 4 RADIAL OVERLAY",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: y + 14.0,
            right: cr - 170.0,
            bottom: y + 32.0,
        },
        &br.accent_txt,
    );
    draw_text(
        rt,
        "8-Slice Zero-RAM Direct2D Ring",
        &state.fmt_card_title,
        D2D_RECT_F {
            left: cl,
            top: y + 34.0,
            right: cr - 175.0,
            bottom: y + 58.0,
        },
        &br.text,
    );
    draw_pill_button(
        rt,
        state,
        br,
        D2D_RECT_F {
            left: cr - 166.0,
            top: y + 18.0,
            right: cr,
            bottom: y + 54.0,
        },
        "Launch Ring Now",
        true,
        InternalAction::External(DeckEvent::LaunchActionsRingPreview),
    );

    let _ = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        y + 72.0,
        "Haptic Detent Click on Slice Sweep",
        "Plays a crisp 0x19B0 tactile pulse when crossing each wedge",
        state.config.general.actions_ring_haptic,
        InternalAction::External(DeckEvent::ToggleActionsRingHaptic),
    );

    y = hero.bottom + 12.0;

    // 2. 8-Slice Radial Action Editor Card
    let picker_open = matches!(state.open_picker, Some(PickerTarget::RingSlice(_)));
    let card_h = 52.0 + 8.0 * 38.0 + if picker_open { 214.0 } else { 0.0 };
    let card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + card_h,
    };
    draw_glow_card(rt, state, br, card);

    let mut ry = y + 14.0;
    draw_text(
        rt,
        "8 RADIAL SLICES (CLOCKWISE FROM 12 O'CLOCK)",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: ry,
            right: cr,
            bottom: ry + 20.0,
        },
        &br.tert,
    );
    ry += 28.0;

    let compass = ["12:00 N", "01:30 NE", "03:00 E", "04:30 SE", "06:00 S", "07:30 SW", "09:00 W", "10:30 NW"];
    let slices = state.config.actions_ring.clone();
    for (idx, slice) in slices.iter().enumerate().take(8) {
        draw_text(
            rt,
            &format!("0{}  {}", idx + 1, compass[idx]),
            &state.fmt_eyebrow,
            D2D_RECT_F {
                left: cl,
                top: ry,
                right: cl + 100.0,
                bottom: ry + 30.0,
            },
            &br.accent_txt,
        );
        draw_text(
            rt,
            &slice.label,
            &state.fmt_body,
            D2D_RECT_F {
                left: cl + 102.0,
                top: ry,
                right: cr - 195.0,
                bottom: ry + 30.0,
            },
            &br.text,
        );

        let is_open = state.open_picker == Some(PickerTarget::RingSlice(idx));
        draw_pill_button(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: cr - 190.0,
                top: ry + 1.0,
                right: cr,
                bottom: ry + 30.0,
            },
            &slice.action.short_label(),
            is_open,
            InternalAction::ToggleActionPicker(PickerTarget::RingSlice(idx)),
        );
        ry += 38.0;

        if is_open {
            ry = draw_inline_action_picker(rt, state, br, cl, cr, ry);
        }
    }

    card.bottom + 12.0
}

unsafe fn draw_inline_action_picker(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    cl: f32,
    cr: f32,
    top: f32,
) -> f32 {
    let box_rect = D2D_RECT_F {
        left: cl,
        top,
        right: cr,
        bottom: top + 204.0,
    };
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: box_rect,
            radiusX: 12.0,
            radiusY: 12.0,
        },
        &br.bg,
    );
    rt.DrawRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: box_rect,
            radiusX: 12.0,
            radiusY: 12.0,
        },
        &br.accent,
        1.0,
        None,
    );

    let presets: Vec<(&str, RemapAction)> = vec![
        ("Default", RemapAction::Passthrough),
        ("Actions Ring", RemapAction::OpenActionsRing),
        (
            "4-Way Gesture",
            RemapAction::Gesture {
                click: Box::new(RemapAction::System {
                    action: SysAction::TaskView,
                }),
                up: Box::new(RemapAction::System {
                    action: SysAction::MaximizeWindow,
                }),
                down: Box::new(RemapAction::System {
                    action: SysAction::ShowDesktop,
                }),
                left: Box::new(RemapAction::System {
                    action: SysAction::VirtualDesktopLeft,
                }),
                right: Box::new(RemapAction::System {
                    action: SysAction::VirtualDesktopRight,
                }),
                threshold_px: 38,
            },
        ),
        (
            "Copy",
            RemapAction::System {
                action: SysAction::Copy,
            },
        ),
        (
            "Paste",
            RemapAction::System {
                action: SysAction::Paste,
            },
        ),
        (
            "Undo",
            RemapAction::System {
                action: SysAction::Undo,
            },
        ),
        (
            "Redo",
            RemapAction::System {
                action: SysAction::Redo,
            },
        ),
        (
            "Prev Tab",
            RemapAction::System {
                action: SysAction::PrevTab,
            },
        ),
        (
            "Next Tab",
            RemapAction::System {
                action: SysAction::NextTab,
            },
        ),
        (
            "Close Tab",
            RemapAction::System {
                action: SysAction::CloseTab,
            },
        ),
        (
            "Task View",
            RemapAction::System {
                action: SysAction::TaskView,
            },
        ),
        (
            "Show Desktop",
            RemapAction::System {
                action: SysAction::ShowDesktop,
            },
        ),
        (
            "Desktop Left",
            RemapAction::System {
                action: SysAction::VirtualDesktopLeft,
            },
        ),
        (
            "Desktop Right",
            RemapAction::System {
                action: SysAction::VirtualDesktopRight,
            },
        ),
        (
            "Screen Snip",
            RemapAction::System {
                action: SysAction::ScreenshotSnip,
            },
        ),
        (
            "Play / Pause",
            RemapAction::Media {
                action: MediaAction::PlayPause,
            },
        ),
        (
            "Volume Up",
            RemapAction::Media {
                action: MediaAction::VolumeUp,
            },
        ),
        (
            "Volume Down",
            RemapAction::Media {
                action: MediaAction::VolumeDown,
            },
        ),
        (
            "Cycle DPI",
            RemapAction::Device {
                action: DeviceControlAction::CycleDpi,
            },
        ),
        (
            "SmartShift",
            RemapAction::Device {
                action: DeviceControlAction::ToggleSmartShift,
            },
        ),
    ];

    let cols = 4usize;
    let gap = 5.0f32;
    let inner_l = cl + 8.0;
    let inner_r = cr - 8.0;
    let cell_w = ((inner_r - inner_l) - gap * 3.0) / 4.0;
    for (i, (lbl, act)) in presets.into_iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let bx = inner_l + (col as f32) * (cell_w + gap);
        let by = top + 9.0 + (row as f32) * 38.0;
        draw_pill_button(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: bx,
                top: by,
                right: bx + cell_w,
                bottom: by + 31.0,
            },
            lbl,
            false,
            InternalAction::PickAction(act),
        );
    }

    box_rect.bottom + 10.0
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_settings_tab(
    rt: &ID2D1HwndRenderTarget,
    state: &mut DeckState,
    br: &Brushes,
    w: f32,
    pad: f32,
    mut y: f32,
    vp_top: f32,
    vp_bot: f32,
) -> f32 {
    let cl = pad + 18.0;
    let cr = w - pad - 18.0;

    // 1. System & Startup Card
    let sys_card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + 266.0,
    };
    draw_glow_card(rt, state, br, sys_card);

    let mut ry = y + 14.0;
    draw_text(
        rt,
        "SYSTEM & RUNTIME",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: ry,
            right: cr,
            bottom: ry + 20.0,
        },
        &br.tert,
    );
    ry += 26.0;

    ry = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        ry,
        "Start with Windows",
        "Registers HKCU\\...\\Run (--minimized), zero background services",
        state.startup_registered,
        InternalAction::External(DeckEvent::ToggleStartWithWindows),
    );
    ry = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        ry,
        "Start Minimized in System Tray",
        "Zero GUI memory allocated at boot until tray icon is clicked",
        state.config.general.start_minimized,
        InternalAction::External(DeckEvent::ToggleStartMinimized),
    );
    ry = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        ry,
        "Enable Button & Gesture Remapping",
        "Unloads Win32 low-level hooks completely when turned off",
        state.config.general.enable_remapping,
        InternalAction::External(DeckEvent::ToggleMasterRemapping),
    );
    ry = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        ry,
        "Automatic Per-App Profile Switching",
        "Event-driven foreground detector (0.0% idle CPU)",
        state.config.general.enable_per_app_profiles,
        InternalAction::External(DeckEvent::TogglePerAppProfiles),
    );
    let _ = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        ry,
        "Archytas Cursor-Tracking Cobalt Card Glow",
        "",
        state.config.general.cursor_glow_effects,
        InternalAction::External(DeckEvent::ToggleCursorGlow),
    );

    y = sys_card.bottom + 12.0;

    // 2. Battery & Polling Card
    let bat_card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + 148.0,
    };
    draw_glow_card(rt, state, br, bat_card);

    let mut by = y + 14.0;
    draw_text(
        rt,
        "POWER & BATTERY TELEMETRY",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: by,
            right: cr,
            bottom: by + 20.0,
        },
        &br.tert,
    );
    by += 24.0;

    by = draw_toggle_row(
        rt,
        state,
        br,
        cl,
        cr,
        by,
        "Low-Battery Windows Toast Notification",
        "",
        state.config.general.low_battery_notifications,
        InternalAction::External(DeckEvent::ToggleLowBatteryAlerts),
    );

    draw_text(
        rt,
        "Alert Threshold",
        &state.fmt_small,
        D2D_RECT_F {
            left: cl,
            top: by,
            right: cl + 115.0,
            bottom: by + 24.0,
        },
        &br.sec,
    );
    draw_text(
        rt,
        &format!("{}%", state.config.general.low_battery_threshold),
        &state.fmt_mono_right,
        D2D_RECT_F {
            left: cr - 52.0,
            top: by,
            right: cr,
            bottom: by + 24.0,
        },
        &br.accent_txt,
    );
    draw_archytas_slider(
        rt,
        state,
        br,
        D2D_RECT_F {
            left: cl + 120.0,
            top: by,
            right: cr - 58.0,
            bottom: by + 24.0,
        },
        state.config.general.low_battery_threshold as f32,
        5.0,
        45.0,
        "",
        SliderKind::LowBatteryThreshold,
        vp_top,
        vp_bot,
    );
    by += 30.0;

    draw_text(
        rt,
        "Poll Interval",
        &state.fmt_small,
        D2D_RECT_F {
            left: cl,
            top: by,
            right: cl + 115.0,
            bottom: by + 24.0,
        },
        &br.sec,
    );
    draw_text(
        rt,
        &format!("{}s", state.config.general.poll_interval_secs),
        &state.fmt_mono_right,
        D2D_RECT_F {
            left: cr - 52.0,
            top: by,
            right: cr,
            bottom: by + 24.0,
        },
        &br.sec,
    );
    draw_archytas_slider(
        rt,
        state,
        br,
        D2D_RECT_F {
            left: cl + 120.0,
            top: by,
            right: cr - 58.0,
            bottom: by + 24.0,
        },
        state.config.general.poll_interval_secs as f32,
        30.0,
        300.0,
        "",
        SliderKind::PollInterval,
        vp_top,
        vp_bot,
    );

    y = bat_card.bottom + 12.0;

    // 3. Config Storage & Actions Card
    let cfg_card = D2D_RECT_F {
        left: pad,
        top: y,
        right: w - pad,
        bottom: y + 124.0,
    };
    draw_glow_card(rt, state, br, cfg_card);

    let cfg_path_str = crate::config::config_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "%APPDATA%\\LogiFeather\\config.toml".to_string());
    draw_text(
        rt,
        "CONFIGURATION STORAGE",
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: cl,
            top: y + 14.0,
            right: cr,
            bottom: y + 32.0,
        },
        &br.tert,
    );
    draw_text(
        rt,
        &cfg_path_str,
        &state.fmt_small,
        D2D_RECT_F {
            left: cl,
            top: y + 34.0,
            right: cr,
            bottom: y + 56.0,
        },
        &br.sec,
    );

    let gap = 8.0f32;
    let bw = ((cr - cl) - gap * 3.0) / 4.0;
    let actions = [
        ("Open TOML", DeckEvent::OpenConfigFile, false),
        ("Export Copy", DeckEvent::ExportConfigBackup, false),
        ("Reload", DeckEvent::ReloadConfig, false),
        ("Quit App", DeckEvent::QuitApp, true),
    ];
    for (i, (lbl, ev, highlight)) in actions.into_iter().enumerate() {
        let bx = cl + (i as f32) * (bw + gap);
        draw_pill_button(
            rt,
            state,
            br,
            D2D_RECT_F {
                left: bx,
                top: y + 72.0,
                right: bx + bw,
                bottom: y + 104.0,
            },
            lbl,
            highlight,
            InternalAction::External(ev),
        );
    }

    cfg_card.bottom + 12.0
}

unsafe fn draw_telemetry_footer(
    rt: &ID2D1HwndRenderTarget,
    state: &DeckState,
    br: &Brushes,
    w: f32,
    h: f32,
    pad: f32,
) {
    let top = h - FOOTER_H;
    rt.DrawLine(
        D2D_POINT_2F { x: 0.0, y: top },
        D2D_POINT_2F { x: w, y: top },
        &br.border,
        1.0,
        None,
    );

    let (priv_mb, _ws_mb) = current_memory_stats_mb();
    let online_count = state.snapshots.iter().filter(|d| d.online).count();
    let total_count = state.snapshots.len();

    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: pad + 4.0,
                y: top + FOOTER_H * 0.5,
            },
            radiusX: 3.2,
            radiusY: 3.2,
        },
        if priv_mb < 15.0 {
            &br.success
        } else {
            &br.accent
        },
    );

    let left_text = if let Some(banner) = &state.status_banner {
        banner.clone()
    } else {
        let app_tag = state
            .foreground_exe
            .as_deref()
            .map(|e| format!(" • FG: {e}"))
            .unwrap_or_default();
        format!("{online_count}/{total_count} ONLINE{app_tag}")
    };
    draw_text(
        rt,
        &left_text.to_ascii_uppercase(),
        &state.fmt_eyebrow,
        D2D_RECT_F {
            left: pad + 14.0,
            top,
            right: w - 185.0,
            bottom: h,
        },
        if state.status_banner.is_some() {
            &br.warning
        } else {
            &br.tert
        },
    );

    let mem_str = format!("RAM {priv_mb:.1} MB • NATIVE D2D");
    draw_text(
        rt,
        &mem_str,
        &state.fmt_mono_right,
        D2D_RECT_F {
            left: w - 195.0,
            top,
            right: w - pad,
            bottom: h,
        },
        &br.sec,
    );

    let _ = &state.round_stroke;
    let _ = &br.error_soft;
    let _ = &br.success_soft;
    let _: Option<&ID2D1Brush> = None;
    let _ = D2D1_COLOR_F::default();
}

unsafe fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    brush: &ID2D1SolidColorBrush,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    rt.DrawText(
        &wide,
        fmt,
        &rect,
        brush,
        Default::default(),
        Default::default(),
    );
}
