use std::ffi::c_void;
use std::sync::Once;

use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_OEM_2, VK_OEM_4,
    VK_OEM_6, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RETURN,
    VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW,
    PostMessageW, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    SystemParametersInfoW, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCAPTION, IDC_ARROW,
    SPI_GETWORKAREA, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_CLOSE, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN,
    WM_PAINT, WM_SIZE, WM_SYSKEYDOWN, WNDCLASSW, WS_EX_APPWINDOW, WS_POPUP, WS_SYSMENU,
};

use crate::catalog::cid_to_logical_trigger;
use crate::config::{trigger_to_key, AppConfig};
use crate::types::{
    DeviceControlAction, DeviceSnapshot, HapticWaveform, HardwareCommand, KeyMod, LogicalTrigger,
    MediaAction, OnboardMode, RemapAction, RgbEffectKind, SysAction, WheelMode,
};
use crate::ui::canvas::{FontHandle, SoftwareCanvas, TextAlign};
use crate::ui::theme::*;

pub const WM_DECK_INTERACTION: u32 = 0x8000 + 42;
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
    StartKeyCapture,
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
    Dpi {
        min: u16,
        max: u16,
        step: u16,
    },
    SmartShiftTorque {
        auto: bool,
        mode: WheelMode,
    },
    HapticLevel {
        enabled: bool,
    },
    RgbBrightness {
        effect: RgbEffectKind,
        rgb: [u8; 3],
        speed: u8,
    },
    RgbSpeed {
        effect: RgbEffectKind,
        rgb: [u8; 3],
        brightness: u8,
    },
    RgbChannel {
        channel: usize,
        effect: RgbEffectKind,
        rgb: [u8; 3],
        brightness: u8,
        speed: u8,
    },
    LowBatteryThreshold,
    PollInterval,
}

#[derive(Clone)]
struct HitRegion {
    rect: RectF,
    action: InternalAction,
}

#[derive(Clone)]
struct SliderRegion {
    rect: RectF,
    device_id: String,
    kind: SliderKind,
    min: f32,
    max: f32,
}

pub struct ControlDeckWindow {
    hwnd: HWND,
    state_ptr: *mut DeckState,
}

struct DeckFonts {
    wordmark: FontHandle,
    h2: FontHandle,
    big_num: FontHandle,
    card_title: FontHandle,
    body: FontHandle,
    small: FontHandle,
    pill: FontHandle,
    eyebrow: FontHandle,
}

impl DeckFonts {
    fn new(scale: f32) -> Self {
        Self {
            wordmark: FontHandle::new("Segoe UI", 15.5, 700, scale),
            h2: FontHandle::new("Segoe UI", 21.0, 600, scale),
            big_num: FontHandle::new("Segoe UI", 29.0, 600, scale),
            card_title: FontHandle::new("Segoe UI", 14.0, 600, scale),
            body: FontHandle::new("Segoe UI", 13.5, 400, scale),
            small: FontHandle::new("Segoe UI", 12.0, 500, scale),
            pill: FontHandle::new("Segoe UI", 12.5, 500, scale),
            eyebrow: FontHandle::new("Consolas", 11.5, 500, scale),
        }
    }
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
    remap_scope: Option<usize>,
    open_picker: Option<PickerTarget>,
    recording_key: bool,
    scroll_y: f32,
    max_scroll_y: f32,
    scroll_viewport_top: f32,
    scroll_viewport_bottom: f32,
    mouse_x: f32,
    mouse_y: f32,
    dragging_slider: Option<(SliderRegion, f32)>,
    pending_events: Vec<DeckEvent>,
    hit_regions: Vec<HitRegion>,
    slider_regions: Vec<SliderRegion>,
    canvas: SoftwareCanvas,
    fonts: DeckFonts,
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

            let canvas = SoftwareCanvas::new(win_w, win_h, scale)?;
            let fonts = DeckFonts::new(scale);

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
                recording_key: false,
                scroll_y: 0.0,
                max_scroll_y: 0.0,
                scroll_viewport_top: 0.0,
                scroll_viewport_bottom: DECK_HEIGHT_LOGICAL,
                mouse_x: -999.0,
                mouse_y: -999.0,
                dragging_slider: None,
                pending_events: Vec::new(),
                hit_regions: Vec::with_capacity(64),
                slider_regions: Vec::with_capacity(12),
                canvas,
                fonts,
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
            let border_colorref: u32 = 0x002B_2523;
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

fn vk_to_key_name(vk: u16) -> Option<String> {
    if (b'A' as u16..=b'Z' as u16).contains(&vk) || (b'0' as u16..=b'9' as u16).contains(&vk) {
        return Some((vk as u8 as char).to_string());
    }
    if (VK_F1.0..=VK_F1.0 + 23).contains(&vk) {
        return Some(format!("F{}", vk - VK_F1.0 + 1));
    }
    Some(
        match windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk) {
            VK_TAB => "Tab",
            VK_RETURN => "Enter",
            VK_SPACE => "Space",
            VK_BACK => "Backspace",
            VK_DELETE => "Delete",
            VK_INSERT => "Insert",
            VK_HOME => "Home",
            VK_END => "End",
            VK_PRIOR => "PageUp",
            VK_NEXT => "PageDown",
            VK_UP => "Up",
            VK_DOWN => "Down",
            VK_LEFT => "Left",
            VK_RIGHT => "Right",
            VK_OEM_PLUS => "=",
            VK_OEM_MINUS => "-",
            VK_OEM_PERIOD => ".",
            VK_OEM_COMMA => ",",
            VK_OEM_2 => "/",
            VK_OEM_4 => "[",
            VK_OEM_6 => "]",
            _ => return None,
        }
        .to_string(),
    )
}

unsafe fn current_key_modifiers() -> Vec<KeyMod> {
    let mut mods = Vec::new();
    if (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 {
        mods.push(KeyMod::Ctrl);
    }
    if (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 {
        mods.push(KeyMod::Shift);
    }
    if (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 {
        mods.push(KeyMod::Alt);
    }
    if (GetKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
        || (GetKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0
    {
        mods.push(KeyMod::Win);
    }
    mods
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
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u16;
            if state.recording_key {
                if vk == VK_ESCAPE.0 {
                    state.recording_key = false;
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if let Some(key_name) = vk_to_key_name(vk) {
                    let modifiers = current_key_modifiers();
                    state.recording_key = false;
                    handle_internal_action(
                        hwnd,
                        state,
                        InternalAction::PickAction(RemapAction::KeyChord {
                            modifiers,
                            key: key_name,
                        }),
                    );
                }
                return LRESULT(0);
            }

            if vk == VK_ESCAPE.0 {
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
            let w_px = (lparam.0 & 0xFFFF) as i32;
            let h_px = ((lparam.0 >> 16) & 0xFFFF) as i32;
            if w_px > 0 && h_px > 0 {
                state.width_logical = w_px as f32 / state.dpi_scale;
                state.height_logical = h_px as f32 / state.dpi_scale;
                state.canvas.ensure_size(w_px, h_px, state.dpi_scale);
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

            // 1. Interactive sliders (strictly clamped to the active scroll viewport)
            for s in state.slider_regions.clone() {
                let raw_hit = RectF::new(
                    s.rect.left - 8.0,
                    s.rect.top - 10.0,
                    s.rect.right + 8.0,
                    s.rect.bottom + 10.0,
                );
                if let Some(hit_rect) = clip_rect_vertical(
                    raw_hit,
                    state.scroll_viewport_top,
                    state.scroll_viewport_bottom,
                ) {
                    if hit_rect.contains(lx, ly) {
                        let frac = ((lx - s.rect.left) / (s.rect.right - s.rect.left).max(1.0))
                            .clamp(0.0, 1.0);
                        let v = s.min + frac * (s.max - s.min);
                        apply_slider_live_preview(state, s.kind, &s.device_id, v);
                        state.dragging_slider = Some((s, v));
                        let _ = SetCapture(hwnd);
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }
                }
            }

            // 2. Buttons / pills / toggles
            if let Some(hit) = state
                .hit_regions
                .iter()
                .rev()
                .find(|h| h.rect.contains(lx, ly))
                .cloned()
            {
                handle_internal_action(hwnd, state, hit.action);
                return LRESULT(0);
            }

            // 3. Top header drag bar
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
                state.recording_key = false;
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
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_deck(hwnd, state);
            state.canvas.present(hdc);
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
            state.recording_key = false;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::SelectTab(tab) => {
            state.active_tab = tab;
            state.scroll_y = 0.0;
            state.open_picker = None;
            state.recording_key = false;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::SelectRemapScope(scope) => {
            state.remap_scope = scope;
            state.open_picker = None;
            state.recording_key = false;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::ToggleActionPicker(target) => {
            state.recording_key = false;
            if state.open_picker.as_ref() == Some(&target) {
                state.open_picker = None;
            } else {
                state.open_picker = Some(target);
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::StartKeyCapture => {
            state.recording_key = !state.recording_key;
            let _ = InvalidateRect(hwnd, None, false);
        }
        InternalAction::PickAction(chosen) => {
            state.recording_key = false;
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

unsafe fn paint_deck(hwnd: HWND, state: &mut DeckState) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w_px = (rc.right - rc.left).max(1);
    let h_px = (rc.bottom - rc.top).max(1);
    state.canvas.ensure_size(w_px, h_px, state.dpi_scale);

    state.hit_regions.clear();
    state.slider_regions.clear();

    let w = state.width_logical;
    let h = state.height_logical;
    let pad = 18.0f32;

    state.canvas.clear(COLOR_BG);

    // 1. Fixed Top Header Bar (Original LogiFeather Feather Mark + Wordmark + Profile Pill)
    draw_top_header(state, w, pad);

    // 2. Connected Device Strip + 4-Tab Segmented Control
    let mut top_cursor = HEADER_H + 4.0;
    top_cursor = draw_device_strip(state, w, pad, top_cursor);
    top_cursor = draw_tab_bar(state, w, pad, top_cursor + 8.0);

    let scroll_top = top_cursor + 10.0;
    let scroll_bottom = h - FOOTER_H - 4.0;
    state.scroll_viewport_top = scroll_top;
    state.scroll_viewport_bottom = scroll_bottom;
    let fixed_hit_count = state.hit_regions.len();

    state
        .canvas
        .set_clip(RectF::new(0.0, scroll_top, w, scroll_bottom));

    let mut cy = scroll_top - state.scroll_y;
    match state.active_tab {
        DeckTab::Device => {
            cy = draw_device_tab(state, w, pad, cy, scroll_top, scroll_bottom);
        }
        DeckTab::Remaps => {
            cy = draw_remaps_tab(state, w, pad, cy);
        }
        DeckTab::ActionsRing => {
            cy = draw_actions_ring_tab(state, w, pad, cy);
        }
        DeckTab::Settings => {
            cy = draw_settings_tab(state, w, pad, cy, scroll_top, scroll_bottom);
        }
    }

    let content_h = (cy + state.scroll_y) - scroll_top;
    let viewport_h = (scroll_bottom - scroll_top).max(1.0);
    state.max_scroll_y = (content_h - viewport_h + 14.0).max(0.0);
    state.scroll_y = state.scroll_y.clamp(0.0, state.max_scroll_y);

    if state.max_scroll_y > 2.0 {
        let thumb_h = ((viewport_h / content_h.max(1.0)) * viewport_h).clamp(28.0, viewport_h);
        let frac = state.scroll_y / state.max_scroll_y;
        let thumb_y = scroll_top + frac * (viewport_h - thumb_h);
        state.canvas.fill_rounded_rect(
            RectF::new(w - 6.0, thumb_y, w - 3.0, thumb_y + thumb_h),
            1.5,
            COLOR_BORDER,
        );
    }

    let mut clipped_hits = Vec::with_capacity(state.hit_regions.len());
    for (idx, mut hit) in state.hit_regions.drain(..).enumerate() {
        if idx < fixed_hit_count {
            clipped_hits.push(hit);
        } else if let Some(clipped) = clip_rect_vertical(hit.rect, scroll_top, scroll_bottom) {
            hit.rect = clipped;
            clipped_hits.push(hit);
        }
    }
    state.hit_regions = clipped_hits;

    state.slider_regions = state
        .slider_regions
        .drain(..)
        .filter_map(|mut s| {
            clip_rect_vertical(s.rect, scroll_top, scroll_bottom).map(|clipped| {
                s.rect = clipped;
                s
            })
        })
        .collect();

    state.canvas.reset_clip();

    // 3. Fixed Telemetry Footer
    draw_telemetry_footer(state, w, h, pad);
}

fn draw_top_header(state: &mut DeckState, w: f32, pad: f32) {
    // Original LogiFeather minimal feather icon (`18 x 18` logical box)
    let icon_rect = RectF::new(pad, 17.5, pad + 18.0, 35.5);
    state.canvas.draw_feather_mark(icon_rect);

    let title_x = pad + 25.0;
    state.canvas.draw_text(
        "LOGIFEATHER",
        &state.fonts.wordmark,
        RectF::new(title_x, 12.0, title_x + 130.0, 42.0),
        COLOR_TEXT_PRIMARY,
        TextAlign::Left,
    );

    let prof_label = state.active_profile_name.as_deref().unwrap_or("Global");
    let pill_w = (prof_label.len() as f32 * 7.2 + 34.0).clamp(78.0, 165.0);
    let pill_rect = RectF::new(
        title_x + 114.0,
        14.0,
        title_x + 114.0 + pill_w,
        40.0,
    );
    state.canvas.fill_rounded_rect(pill_rect, 13.0, COLOR_SURFACE);
    state
        .canvas
        .stroke_rounded_rect(pill_rect, 13.0, 1.0, COLOR_BORDER);
    state.canvas.fill_circle(
        pill_rect.left + 12.0,
        27.0,
        3.2,
        if state.active_profile_name.is_some() {
            COLOR_SUCCESS
        } else {
            COLOR_ACCENT
        },
    );
    state.canvas.draw_text(
        prof_label,
        &state.fonts.small,
        RectF::new(
            pill_rect.left + 21.0,
            pill_rect.top,
            pill_rect.right - 8.0,
            pill_rect.bottom,
        ),
        COLOR_TEXT_SECONDARY,
        TextAlign::Left,
    );

    let close_rect = RectF::new(w - pad - 30.0, 13.0, w - pad, 41.0);
    draw_pill_button(state, close_rect, "✕", false, InternalAction::CloseWindow);

    let refresh_rect = RectF::new(close_rect.left - 36.0, 13.0, close_rect.left - 6.0, 41.0);
    draw_pill_button(
        state,
        refresh_rect,
        "↻",
        false,
        InternalAction::External(DeckEvent::RefreshDevices),
    );

    state
        .canvas
        .draw_line(0.0, HEADER_H, w, HEADER_H, 1.0, COLOR_BORDER);
}

fn draw_device_strip(state: &mut DeckState, w: f32, pad: f32, top: f32) -> f32 {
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
        let rect = RectF::new(left, top, (left + item_w).min(w - pad), top + h);
        let selected = i == state.selected_device_idx;
        let hovered = rect.contains(state.mouse_x, state.mouse_y);

        if selected {
            state.canvas.fill_rounded_rect(rect, 11.0, COLOR_ACCENT_SOFT);
            state
                .canvas
                .stroke_rounded_rect(rect, 11.0, 1.2, COLOR_ACCENT);
        } else {
            state.canvas.fill_rounded_rect(
                rect,
                11.0,
                if hovered {
                    COLOR_SURFACE_HOVER
                } else {
                    COLOR_SURFACE
                },
            );
            state.canvas.stroke_rounded_rect(rect, 11.0, 1.0, COLOR_BORDER);
        }

        let d_name = state.snapshots[i].name.clone();
        let d_online = state.snapshots[i].online;
        let d_transport = state.snapshots[i].transport.badge_label();
        let bat_str = if let Some(b) = &state.snapshots[i].battery {
            let suffix = if !d_online {
                " zZ"
            } else if b.charging.is_charging() {
                "⚡"
            } else {
                ""
            };
            format!("{}%{suffix}", b.percentage)
        } else if !d_online {
            "STANDBY".to_string()
        } else {
            "WIRED".to_string()
        };

        state.canvas.draw_text(
            &d_name,
            &state.fonts.card_title,
            RectF::new(rect.left + 11.0, rect.top + 3.0, rect.right - 56.0, rect.top + 23.0),
            COLOR_TEXT_PRIMARY,
            TextAlign::Left,
        );
        state.canvas.draw_text(
            d_transport,
            &state.fonts.eyebrow,
            RectF::new(
                rect.left + 11.0,
                rect.top + 22.0,
                rect.right - 56.0,
                rect.bottom - 3.0,
            ),
            if selected {
                COLOR_ACCENT_TEXT
            } else {
                COLOR_TEXT_TERTIARY
            },
            TextAlign::Left,
        );
        state.canvas.draw_text(
            &bat_str,
            &state.fonts.eyebrow,
            RectF::new(
                rect.right - 64.0,
                rect.top + 4.0,
                rect.right - 10.0,
                rect.bottom - 4.0,
            ),
            if !d_online {
                COLOR_TEXT_SECONDARY
            } else {
                COLOR_SUCCESS
            },
            TextAlign::Right,
        );

        state.hit_regions.push(HitRegion {
            rect,
            action: InternalAction::SelectDevice(i),
        });
    }

    top + h
}

fn draw_tab_bar(state: &mut DeckState, w: f32, pad: f32, top: f32) -> f32 {
    let bar_h = 34.0f32;
    let bar_rect = RectF::new(pad, top, w - pad, top + bar_h);
    state
        .canvas
        .fill_rounded_rect(bar_rect, 17.0, COLOR_SURFACE);
    state
        .canvas
        .stroke_rounded_rect(bar_rect, 17.0, 1.0, COLOR_BORDER);

    let tabs = DeckTab::all();
    let seg_w = (bar_rect.right - bar_rect.left - 6.0) / (tabs.len() as f32);
    for (idx, &(tab, label)) in tabs.iter().enumerate() {
        let s_left = bar_rect.left + 3.0 + (idx as f32) * seg_w;
        let seg_rect = RectF::new(s_left, top + 3.0, s_left + seg_w, top + bar_h - 3.0);
        let active = state.active_tab == tab;
        let hovered = seg_rect.contains(state.mouse_x, state.mouse_y);
        if active {
            state
                .canvas
                .fill_rounded_rect(seg_rect, 14.0, COLOR_ACCENT);
        } else if hovered {
            state
                .canvas
                .fill_rounded_rect(seg_rect, 14.0, COLOR_SURFACE_RAISED);
        }

        state.canvas.draw_text(
            label,
            &state.fonts.eyebrow,
            seg_rect,
            if active {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_SECONDARY
            },
            TextAlign::Center,
        );

        state.hit_regions.push(HitRegion {
            rect: seg_rect,
            action: InternalAction::SelectTab(tab),
        });
    }

    top + bar_h
}

fn draw_glow_card(state: &mut DeckState, rect: RectF) {
    let cursor = state
        .config
        .general
        .cursor_glow_effects
        .then_some((state.mouse_x, state.mouse_y));
    state
        .canvas
        .draw_glow_card(rect, CARD_RADIUS, COLOR_SURFACE, COLOR_BORDER, cursor);
}

#[allow(clippy::too_many_arguments)]
fn draw_range_slider(
    state: &mut DeckState,
    track_rect: RectF,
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
    let full_bar = RectF::new(
        track_rect.left,
        cy - bar_h * 0.5,
        track_rect.right,
        cy + bar_h * 0.5,
    );
    state
        .canvas
        .fill_rounded_rect(full_bar, 3.0, COLOR_SURFACE_RAISED);

    let thumb_x = track_rect.left + frac * (track_rect.right - track_rect.left);
    if thumb_x > track_rect.left + 1.0 {
        state.canvas.fill_rounded_rect(
            RectF::new(track_rect.left, cy - bar_h * 0.5, thumb_x, cy + bar_h * 0.5),
            3.0,
            COLOR_ACCENT,
        );
    }

    let hover_box = RectF::new(
        track_rect.left - 8.0,
        cy - 13.0,
        track_rect.right + 8.0,
        cy + 13.0,
    );
    let is_dragging = state
        .dragging_slider
        .as_ref()
        .map(|(s, _)| s.kind == kind)
        .unwrap_or(false);
    let hovered = is_dragging || hover_box.contains(state.mouse_x, state.mouse_y);

    if hovered {
        state
            .canvas
            .fill_circle(thumb_x, cy, 14.0, COLOR_ACCENT_RING);
    }
    state
        .canvas
        .fill_circle(thumb_x, cy, 8.5, COLOR_TEXT_PRIMARY);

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

fn draw_pill_button(
    state: &mut DeckState,
    rect: RectF,
    label: &str,
    active: bool,
    action: InternalAction,
) {
    let hovered = rect.contains(state.mouse_x, state.mouse_y);
    let radius = (rect.height() * 0.5).min(PILL_RADIUS);

    if active {
        state.canvas.fill_rounded_rect(
            rect,
            radius,
            if hovered {
                COLOR_ACCENT_HOVER
            } else {
                COLOR_ACCENT
            },
        );
    } else {
        state.canvas.fill_rounded_rect(
            rect,
            radius,
            if hovered {
                COLOR_SURFACE_HOVER
            } else {
                COLOR_SURFACE_RAISED
            },
        );
        state
            .canvas
            .stroke_rounded_rect(rect, radius, 1.0, COLOR_BORDER);
    }

    state.canvas.draw_text(
        label,
        &state.fonts.pill,
        rect,
        if active {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TEXT_SECONDARY
        },
        TextAlign::Center,
    );

    let scroll_top = HEADER_H + 56.0;
    let scroll_bot = state.height_logical - FOOTER_H - 4.0;
    let visible = rect.bottom <= scroll_top
        || rect.top >= scroll_bot
        || (rect.bottom > scroll_top + 2.0 && rect.top < scroll_bot - 2.0);
    if visible {
        state.hit_regions.push(HitRegion { rect, action });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    state: &mut DeckState,
    left: f32,
    right: f32,
    top: f32,
    title: &str,
    subtitle: &str,
    enabled: bool,
    action: InternalAction,
) -> f32 {
    let row_h = if subtitle.is_empty() { 34.0 } else { 44.0 };
    state.canvas.draw_text(
        title,
        &state.fonts.body,
        RectF::new(left, top, right - 56.0, top + 22.0),
        COLOR_TEXT_PRIMARY,
        TextAlign::Left,
    );
    if !subtitle.is_empty() {
        state.canvas.draw_text(
            subtitle,
            &state.fonts.small,
            RectF::new(left, top + 20.0, right - 56.0, top + row_h),
            COLOR_TEXT_TERTIARY,
            TextAlign::Left,
        );
    }

    let sw_w = 42.0f32;
    let sw_h = 22.0f32;
    let sw_top = top + (row_h - sw_h) * 0.5 - 1.0;
    let sw_rect = RectF::new(right - sw_w, sw_top, right, sw_top + sw_h);
    if enabled {
        state.canvas.fill_rounded_rect(sw_rect, 11.0, COLOR_ACCENT);
    } else {
        state
            .canvas
            .fill_rounded_rect(sw_rect, 11.0, COLOR_SURFACE_RAISED);
        state
            .canvas
            .stroke_rounded_rect(sw_rect, 11.0, 1.0, COLOR_BORDER);
    }
    let knob_x = if enabled {
        sw_rect.right - 11.0
    } else {
        sw_rect.left + 11.0
    };
    state
        .canvas
        .fill_circle(knob_x, sw_top + 11.0, 7.5, COLOR_TEXT_PRIMARY);

    let scroll_top = HEADER_H + 56.0;
    let scroll_bot = state.height_logical - FOOTER_H - 4.0;
    if top + row_h > scroll_top + 2.0 && top < scroll_bot - 2.0 {
        state.hit_regions.push(HitRegion {
            rect: RectF::new(left, top, right, top + row_h),
            action,
        });
    }

    top + row_h
}

fn draw_device_tab(
    state: &mut DeckState,
    w: f32,
    pad: f32,
    mut y: f32,
    vp_top: f32,
    vp_bot: f32,
) -> f32 {
    if state.snapshots.is_empty() {
        let card = RectF::new(pad, y, w - pad, y + 150.0);
        draw_glow_card(state, card);
        state.canvas.draw_text(
            "NO LOGITECH PERIPHERALS DETECTED",
            &state.fonts.eyebrow,
            RectF::new(card.left + 18.0, card.top + 18.0, card.right - 18.0, card.top + 36.0),
            COLOR_ACCENT_TEXT,
            TextAlign::Left,
        );
        state.canvas.draw_text(
            "Connect any LIGHTSPEED, Logi Bolt, Unifying, USB, or Bluetooth LE peripheral.",
            &state.fonts.small,
            RectF::new(card.left + 18.0, card.top + 44.0, card.right - 18.0, card.top + 74.0),
            COLOR_TEXT_SECONDARY,
            TextAlign::Left,
        );
        draw_pill_button(
            state,
            RectF::new(
                card.left + 18.0,
                card.top + 92.0,
                card.left + 178.0,
                card.top + 126.0,
            ),
            "Scan Hardware Now",
            true,
            InternalAction::External(DeckEvent::RefreshDevices),
        );
        return card.bottom + 14.0;
    }

    let dev = state.snapshots[state.selected_device_idx].clone();
    let cl = pad + 18.0;
    let cr = w - pad - 18.0;

    // Card 1: Device Hero Telemetry + Battery + Easy-Switch Hosts
    let has_hosts = dev.host_switch.is_some();
    let has_conflict = dev.sharing_conflict.is_some();
    let hero_h = 114.0
        + if has_hosts { 44.0 } else { 0.0 }
        + if !dev.online || has_conflict { 34.0 } else { 0.0 };
    let hero_card = RectF::new(pad, y, w - pad, y + hero_h);
    draw_glow_card(state, hero_card);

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
    state.canvas.draw_text(
        &eyebrow,
        &state.fonts.eyebrow,
        RectF::new(cl, y + 14.0, cr - 96.0, y + 32.0),
        COLOR_ACCENT_TEXT,
        TextAlign::Left,
    );
    state.canvas.draw_text(
        &dev.name,
        &state.fonts.h2,
        RectF::new(cl, y + 34.0, cr - 104.0, y + 64.0),
        COLOR_TEXT_PRIMARY,
        TextAlign::Left,
    );

    if let Some(bat) = &dev.battery {
        let pct_str = format!("{}%", bat.percentage);
        let bat_col = if bat.percentage <= state.config.general.low_battery_threshold {
            COLOR_ERROR
        } else if bat.charging.is_charging() {
            COLOR_ACCENT_TEXT
        } else {
            COLOR_TEXT_PRIMARY
        };
        state.canvas.draw_text(
            &pct_str,
            &state.fonts.big_num,
            RectF::new(cr - 115.0, y + 14.0, cr, y + 54.0),
            bat_col,
            TextAlign::Right,
        );
        let sub_status = if !dev.online {
            "Standby (Cached)"
        } else {
            bat.charging.status_label()
        };
        state.canvas.draw_text(
            sub_status,
            &state.fonts.eyebrow,
            RectF::new(cr - 150.0, y + 52.0, cr, y + 70.0),
            COLOR_TEXT_SECONDARY,
            TextAlign::Right,
        );

        // 20-segment crisp battery bar
        let segs = 20;
        let seg_gap = 3.0f32;
        let total_w = cr - cl;
        let seg_w = (total_w - seg_gap * (segs as f32 - 1.0)) / (segs as f32);
        let lit_segs = ((bat.percentage as usize * segs + 49) / 100).clamp(1, segs);
        for s in 0..segs {
            let sx = cl + (s as f32) * (seg_w + seg_gap);
            let fill = if s < lit_segs {
                if bat.percentage <= state.config.general.low_battery_threshold {
                    COLOR_ERROR
                } else if bat.charging.is_charging() {
                    COLOR_ACCENT
                } else {
                    COLOR_SUCCESS
                }
            } else {
                COLOR_SURFACE_RAISED
            };
            state.canvas.fill_rounded_rect(
                RectF::new(sx, y + 82.0, sx + seg_w, y + 90.0),
                2.0,
                fill,
            );
        }
    } else {
        let label = if dev.online { "DIRECT" } else { "STANDBY" };
        state.canvas.draw_text(
            label,
            &state.fonts.eyebrow,
            RectF::new(cr - 120.0, y + 24.0, cr, y + 54.0),
            if dev.online {
                COLOR_SUCCESS
            } else {
                COLOR_TEXT_TERTIARY
            },
            TextAlign::Right,
        );
        let status_desc = if dev.online {
            "USB / Continuous Power — Zero battery drain"
        } else {
            "Wireless power-save standby. Move mouse or tap any key to wake."
        };
        state.canvas.draw_text(
            status_desc,
            &state.fonts.small,
            RectF::new(cl, y + 72.0, cr, y + 96.0),
            COLOR_TEXT_SECONDARY,
            TextAlign::Left,
        );
    }

    let mut inner_y = y + 102.0;
    if let Some(conflict) = &dev.sharing_conflict {
        state.canvas.draw_text(
            conflict,
            &state.fonts.small,
            RectF::new(cl, inner_y, cr, inner_y + 24.0),
            COLOR_WARNING,
            TextAlign::Left,
        );
        inner_y += 28.0;
    } else if !dev.online {
        draw_pill_button(
            state,
            RectF::new(cl, inner_y + 2.0, cl + 165.0, inner_y + 30.0),
            "Wake & Sync Now",
            false,
            InternalAction::External(DeckEvent::RefreshDevices),
        );
        inner_y += 34.0;
    }

    if let Some(hs) = &dev.host_switch {
        state.canvas.draw_text(
            "EASY-SWITCH",
            &state.fonts.eyebrow,
            RectF::new(cl, inner_y + 6.0, cl + 110.0, inner_y + 34.0),
            COLOR_TEXT_TERTIARY,
            TextAlign::Left,
        );
        let pill_w = 104.0f32;
        for h in 0..hs.num_hosts {
            let px = cr - ((hs.num_hosts - h) as f32) * (pill_w + 6.0) + 6.0;
            let host_label = hs
                .host_names
                .get(h as usize)
                .map(|n| {
                    let trimmed: String = n.chars().take(12).collect();
                    format!("{}: {trimmed}", h + 1)
                })
                .unwrap_or_else(|| format!("Host {}", h + 1));
            draw_pill_button(
                state,
                RectF::new(px, inner_y + 4.0, px + pill_w, inner_y + 32.0),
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

    // Card 2: Sensor, DPI & Polling Rate
    if dev.dpi.is_some() || dev.report_rate.is_some() {
        let card_h = match (&dev.dpi, &dev.report_rate) {
            (Some(_), Some(_)) => 192.0,
            (Some(_), None) => 142.0,
            (None, Some(_)) => 88.0,
            (None, None) => 0.0,
        };
        let card = RectF::new(pad, y, w - pad, y + card_h);
        draw_glow_card(state, card);

        let mut ry = y + 14.0;
        state.canvas.draw_text(
            "SENSOR & PRECISION",
            &state.fonts.eyebrow,
            RectF::new(cl, ry, cl + 180.0, ry + 20.0),
            COLOR_TEXT_TERTIARY,
            TextAlign::Left,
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

            state.canvas.draw_text(
                &format!("{live_dpi} DPI"),
                &state.fonts.eyebrow,
                RectF::new(cr - 120.0, ry, cr, ry + 20.0),
                COLOR_ACCENT_TEXT,
                TextAlign::Right,
            );
            ry += 28.0;

            let count = dpi.presets.len().max(1);
            let gap = 6.0f32;
            let pw = ((cr - cl) - gap * (count as f32 - 1.0)) / (count as f32);
            for (idx, &stage_val) in dpi.presets.iter().enumerate() {
                let lx = cl + (idx as f32) * (pw + gap);
                draw_pill_button(
                    state,
                    RectF::new(lx, ry, lx + pw, ry + 30.0),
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

            draw_range_slider(
                state,
                RectF::new(cl + 4.0, ry, cr - 4.0, ry + 24.0),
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
            state.canvas.draw_text(
                "Report Rate",
                &state.fonts.body,
                RectF::new(cl, ry, cl + 110.0, ry + 30.0),
                COLOR_TEXT_SECONDARY,
                TextAlign::Left,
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
                    state,
                    RectF::new(lx, ry + 1.0, lx + pw, ry + 29.0),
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

    // Card 3: MagSpeed SmartShift, Smooth Hi-Res Wheel & Thumbwheel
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

        let card = RectF::new(pad, y, w - pad, y + card_h);
        draw_glow_card(state, card);

        let mut ry = y + 14.0;
        state.canvas.draw_text(
            "MAGSPEED & SCROLLING",
            &state.fonts.eyebrow,
            RectF::new(cl, ry, cr, ry + 20.0),
            COLOR_TEXT_TERTIARY,
            TextAlign::Left,
        );
        ry += 26.0;

        if let Some(ss) = &dev.smartshift {
            state.canvas.draw_text(
                "Wheel Mode",
                &state.fonts.body,
                RectF::new(cl, ry, cl + 120.0, ry + 30.0),
                COLOR_TEXT_PRIMARY,
                TextAlign::Left,
            );
            for (idx, mode) in [WheelMode::Ratchet, WheelMode::FreeSpin].into_iter().enumerate() {
                let lx = cr - (2 - idx) as f32 * 104.0 + 6.0;
                draw_pill_button(
                    state,
                    RectF::new(lx, ry + 1.0, lx + 98.0, ry + 29.0),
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
                state,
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

            state.canvas.draw_text(
                "Torque Sensitivity",
                &state.fonts.small,
                RectF::new(cl, ry + 2.0, cl + 130.0, ry + 22.0),
                COLOR_TEXT_SECONDARY,
                TextAlign::Left,
            );
            state.canvas.draw_text(
                &format!("{}/50", ss.threshold),
                &state.fonts.eyebrow,
                RectF::new(cr - 60.0, ry + 2.0, cr, ry + 22.0),
                COLOR_ACCENT_TEXT,
                TextAlign::Right,
            );
            draw_range_slider(
                state,
                RectF::new(cl + 134.0, ry, cr - 58.0, ry + 24.0),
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
                state,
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
                state,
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
                state,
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

    // Card 4: MX Master 4 Haptic Sense Engine (`0x19B0`)
    if let Some(hp) = &dev.haptic {
        let card = RectF::new(pad, y, w - pad, y + 182.0);
        draw_glow_card(state, card);

        let mut ry = y + 14.0;
        state.canvas.draw_text(
            "HAPTIC SENSE ENGINE (0x19B0)",
            &state.fonts.eyebrow,
            RectF::new(cl, ry, cr, ry + 20.0),
            COLOR_ACCENT_TEXT,
            TextAlign::Left,
        );
        ry += 24.0;

        ry = draw_toggle_row(
            state,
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

        state.canvas.draw_text(
            "Intensity",
            &state.fonts.small,
            RectF::new(cl, ry + 2.0, cl + 80.0, ry + 22.0),
            COLOR_TEXT_SECONDARY,
            TextAlign::Left,
        );
        state.canvas.draw_text(
            &format!("{}%", hp.level),
            &state.fonts.eyebrow,
            RectF::new(cr - 52.0, ry + 2.0, cr, ry + 22.0),
            COLOR_ACCENT_TEXT,
            TextAlign::Right,
        );
        draw_range_slider(
            state,
            RectF::new(cl + 82.0, ry, cr - 52.0, ry + 24.0),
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
                state,
                RectF::new(bx, by, bx + btn_w, by + 27.0),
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

    // Card 5: LIGHTSYNC RGB & Backlight
    if let Some(lt) = &dev.lighting {
        let is_rgb = lt.protocol != crate::types::LightingProtocol::Backlight1982;
        let card_h = if is_rgb { 282.0 } else { 126.0 };
        let card = RectF::new(pad, y, w - pad, y + card_h);
        draw_glow_card(state, card);

        let mut ry = y + 14.0;
        state.canvas.draw_text(
            if is_rgb {
                "LIGHTSYNC RGB ENGINE"
            } else {
                "KEYBOARD BACKLIGHT"
            },
            &state.fonts.eyebrow,
            RectF::new(cl, ry, cr - 80.0, ry + 20.0),
            COLOR_TEXT_TERTIARY,
            TextAlign::Left,
        );
        state.canvas.draw_text(
            &format!("#{:02X}{:02X}{:02X}", lt.rgb[0], lt.rgb[1], lt.rgb[2]),
            &state.fonts.eyebrow,
            RectF::new(cr - 90.0, ry, cr, ry + 20.0),
            COLOR_ACCENT_TEXT,
            TextAlign::Right,
        );
        ry += 26.0;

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
                state,
                RectF::new(ex, ry, ex + ew, ry + 29.0),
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
            let sw_count = RGB_SWATCH_PRESETS.len();
            let step_x = (cr - cl) / (sw_count as f32);
            for (i, &(_name, swatch_rgb)) in RGB_SWATCH_PRESETS.iter().enumerate() {
                let cx = cl + step_x * (i as f32 + 0.5);
                let cy_sw = ry + 13.0;
                let selected = lt.rgb == swatch_rgb && lt.effect != RgbEffectKind::Off;
                if selected {
                    state
                        .canvas
                        .stroke_circle(cx, cy_sw, 14.0, 1.6, COLOR_TEXT_PRIMARY);
                }
                state
                    .canvas
                    .fill_circle(cx, cy_sw, 10.5, Rgba::from_rgb(swatch_rgb, 255));
                if cy_sw >= vp_top && cy_sw <= vp_bot {
                    state.hit_regions.push(HitRegion {
                        rect: RectF::new(cx - 15.0, cy_sw - 15.0, cx + 15.0, cy_sw + 15.0),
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
            }
            ry += 34.0;

            for (ch_idx, ch_label) in [(0usize, "R"), (1, "G"), (2, "B")] {
                state.canvas.draw_text(
                    ch_label,
                    &state.fonts.eyebrow,
                    RectF::new(cl, ry, cl + 20.0, ry + 22.0),
                    COLOR_TEXT_SECONDARY,
                    TextAlign::Left,
                );
                state.canvas.draw_text(
                    &lt.rgb[ch_idx].to_string(),
                    &state.fonts.eyebrow,
                    RectF::new(cr - 42.0, ry, cr, ry + 22.0),
                    COLOR_TEXT_SECONDARY,
                    TextAlign::Right,
                );
                draw_range_slider(
                    state,
                    RectF::new(cl + 24.0, ry, cr - 46.0, ry + 22.0),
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

        state.canvas.draw_text(
            "Brightness",
            &state.fonts.small,
            RectF::new(cl, ry, cl + 85.0, ry + 22.0),
            COLOR_TEXT_SECONDARY,
            TextAlign::Left,
        );
        state.canvas.draw_text(
            &format!("{}%", lt.brightness),
            &state.fonts.eyebrow,
            RectF::new(cr - 50.0, ry, cr, ry + 22.0),
            COLOR_ACCENT_TEXT,
            TextAlign::Right,
        );
        draw_range_slider(
            state,
            RectF::new(cl + 90.0, ry, cr - 54.0, ry + 22.0),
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
            state.canvas.draw_text(
                "Effect Speed",
                &state.fonts.small,
                RectF::new(cl, ry, cl + 85.0, ry + 22.0),
                COLOR_TEXT_SECONDARY,
                TextAlign::Left,
            );
            state.canvas.draw_text(
                &format!("{}/10", lt.speed),
                &state.fonts.eyebrow,
                RectF::new(cr - 50.0, ry, cr, ry + 22.0),
                COLOR_TEXT_SECONDARY,
                TextAlign::Right,
            );
            draw_range_slider(
                state,
                RectF::new(cl + 90.0, ry, cr - 54.0, ry + 22.0),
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

    // Card 6: Keyboard Hardware Keys & Onboard Memory Profiles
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

        let card = RectF::new(pad, y, w - pad, y + card_h);
        draw_glow_card(state, card);

        let mut ry = y + 14.0;
        state.canvas.draw_text(
            "HARDWARE KEYS & ONBOARD MEMORY",
            &state.fonts.eyebrow,
            RectF::new(cl, ry, cr, ry + 20.0),
            COLOR_TEXT_TERTIARY,
            TextAlign::Left,
        );
        ry += 26.0;

        if let Some(kf) = &dev.keyboard_features {
            if let Some(fn_inv) = kf.fn_inverted {
                ry = draw_toggle_row(
                    state,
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
                    state,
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
            state.canvas.draw_text(
                "Control Mode",
                &state.fonts.body,
                RectF::new(cl, ry + 2.0, cl + 120.0, ry + 30.0),
                COLOR_TEXT_PRIMARY,
                TextAlign::Left,
            );
            for (i, mode) in [OnboardMode::OnboardMemory, OnboardMode::SoftwareControl]
                .into_iter()
                .enumerate()
            {
                let lx = cr - (2 - i) as f32 * 132.0 + 6.0;
                draw_pill_button(
                    state,
                    RectF::new(lx, ry + 2.0, lx + 126.0, ry + 30.0),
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

            state.canvas.draw_text(
                "Onboard Profile Slot",
                &state.fonts.small,
                RectF::new(cl, ry + 2.0, cl + 150.0, ry + 28.0),
                COLOR_TEXT_SECONDARY,
                TextAlign::Left,
            );
            let slots = op.slot_count.clamp(1, 4);
            for slot in 1..=slots {
                let lx = cr - ((slots - slot + 1) as f32) * 56.0 + 6.0;
                draw_pill_button(
                    state,
                    RectF::new(lx, ry + 2.0, lx + 50.0, ry + 28.0),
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

    y
}

fn draw_remaps_tab(state: &mut DeckState, w: f32, pad: f32, mut y: f32) -> f32 {
    let cl = pad + 16.0;
    let cr = w - pad - 16.0;

    let prof_count = state.config.app_profiles.len() + 1;
    let rows = prof_count.div_ceil(3);
    let extra_h = if state.remap_scope.is_some() { 76.0 } else { 0.0 };
    let scope_card_h = 52.0 + (rows as f32) * 34.0 + extra_h;
    let scope_card = RectF::new(pad, y, w - pad, y + scope_card_h);
    draw_glow_card(state, scope_card);

    let mut ry = y + 14.0;
    state.canvas.draw_text(
        "PROFILE SCOPE (GLOBAL OR PER-APPLICATION)",
        &state.fonts.eyebrow,
        RectF::new(cl, ry, cr, ry + 20.0),
        COLOR_ACCENT_TEXT,
        TextAlign::Left,
    );
    ry += 26.0;

    let cols = 3usize;
    let gap = 6.0f32;
    let btn_w = ((cr - cl) - gap * 2.0) / 3.0;
    draw_pill_button(
        state,
        RectF::new(cl, ry, cl + btn_w, ry + 28.0),
        "Global Default",
        state.remap_scope.is_none(),
        InternalAction::SelectRemapScope(None),
    );

    let prof_names: Vec<(usize, String)> = state
        .config
        .app_profiles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let dot = if p.enabled { "● " } else { "" };
            (i, format!("{dot}{}", p.name))
        })
        .collect();

    for (i, label) in prof_names {
        let slot = i + 1;
        let col = slot % cols;
        let row = slot / cols;
        let bx = cl + (col as f32) * (btn_w + gap);
        let by = ry + (row as f32) * 34.0;
        draw_pill_button(
            state,
            RectF::new(bx, by, bx + btn_w, by + 28.0),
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
                state,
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

            state.canvas.draw_text(
                "App DPI:",
                &state.fonts.small,
                RectF::new(cl, ry + 2.0, cl + 70.0, ry + 26.0),
                COLOR_TEXT_SECONDARY,
                TextAlign::Left,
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
                    state,
                    RectF::new(lx, ry + 1.0, lx + 58.0, ry + 26.0),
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
    let picker_h = if picker_open_for_trigger { 252.0 } else { 0.0 };
    let bind_card_h = 48.0 + (triggers.len() as f32) * 38.0 + picker_h;
    let bind_card = RectF::new(pad, y, w - pad, y + bind_card_h);
    draw_glow_card(state, bind_card);

    let mut by = y + 14.0;
    state.canvas.draw_text(
        "BUTTON, KEY & 4-WAY GESTURE BINDINGS",
        &state.fonts.eyebrow,
        RectF::new(cl, by, cr, by + 20.0),
        COLOR_TEXT_TERTIARY,
        TextAlign::Left,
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
        state.canvas.draw_text(
            &trig_name,
            &state.fonts.body,
            RectF::new(cl, by, cl + 215.0, by + 32.0),
            COLOR_TEXT_PRIMARY,
            TextAlign::Left,
        );

        let is_open = state.open_picker == Some(PickerTarget::Trigger(trig));
        let is_custom = !matches!(cur_action, RemapAction::Passthrough);
        draw_pill_button(
            state,
            RectF::new(cr - 205.0, by + 2.0, cr, by + 31.0),
            &cur_action.short_label(),
            is_open || is_custom,
            InternalAction::ToggleActionPicker(PickerTarget::Trigger(trig)),
        );
        by += 38.0;

        if is_open {
            by = draw_inline_action_picker(state, cl, cr, by);
        }
    }

    bind_card.bottom + 12.0
}

fn draw_actions_ring_tab(state: &mut DeckState, w: f32, pad: f32, mut y: f32) -> f32 {
    let cl = pad + 18.0;
    let cr = w - pad - 18.0;

    let hero = RectF::new(pad, y, w - pad, y + 132.0);
    draw_glow_card(state, hero);

    state.canvas.draw_text(
        "MX MASTER 4 RADIAL OVERLAY",
        &state.fonts.eyebrow,
        RectF::new(cl, y + 14.0, cr - 170.0, y + 32.0),
        COLOR_ACCENT_TEXT,
        TextAlign::Left,
    );
    state.canvas.draw_text(
        "8-Slice Zero-RAM Radial Ring",
        &state.fonts.card_title,
        RectF::new(cl, y + 34.0, cr - 175.0, y + 58.0),
        COLOR_TEXT_PRIMARY,
        TextAlign::Left,
    );
    draw_pill_button(
        state,
        RectF::new(cr - 166.0, y + 18.0, cr, y + 54.0),
        "Launch Ring Now",
        true,
        InternalAction::External(DeckEvent::LaunchActionsRingPreview),
    );

    let _ = draw_toggle_row(
        state,
        cl,
        cr,
        y + 72.0,
        "Haptic Detent Click on Slice Sweep",
        "Plays a crisp 0x19B0 tactile pulse when crossing each wedge",
        state.config.general.actions_ring_haptic,
        InternalAction::External(DeckEvent::ToggleActionsRingHaptic),
    );

    y = hero.bottom + 12.0;

    let picker_open = matches!(state.open_picker, Some(PickerTarget::RingSlice(_)));
    let card_h = 52.0 + 8.0 * 38.0 + if picker_open { 252.0 } else { 0.0 };
    let card = RectF::new(pad, y, w - pad, y + card_h);
    draw_glow_card(state, card);

    let mut ry = y + 14.0;
    state.canvas.draw_text(
        "8 RADIAL SLICES (CLOCKWISE FROM 12 O'CLOCK)",
        &state.fonts.eyebrow,
        RectF::new(cl, ry, cr, ry + 20.0),
        COLOR_TEXT_TERTIARY,
        TextAlign::Left,
    );
    ry += 28.0;

    let compass = [
        "12:00 N", "01:30 NE", "03:00 E", "04:30 SE", "06:00 S", "07:30 SW", "09:00 W", "10:30 NW",
    ];
    let slices = state.config.actions_ring.clone();
    for (idx, slice) in slices.iter().enumerate().take(8) {
        state.canvas.draw_text(
            &format!("0{}  {}", idx + 1, compass[idx]),
            &state.fonts.eyebrow,
            RectF::new(cl, ry, cl + 100.0, ry + 30.0),
            COLOR_ACCENT_TEXT,
            TextAlign::Left,
        );
        state.canvas.draw_text(
            &slice.label,
            &state.fonts.body,
            RectF::new(cl + 102.0, ry, cr - 195.0, ry + 30.0),
            COLOR_TEXT_PRIMARY,
            TextAlign::Left,
        );

        let is_open = state.open_picker == Some(PickerTarget::RingSlice(idx));
        draw_pill_button(
            state,
            RectF::new(cr - 190.0, ry + 1.0, cr, ry + 30.0),
            &slice.action.short_label(),
            is_open,
            InternalAction::ToggleActionPicker(PickerTarget::RingSlice(idx)),
        );
        ry += 38.0;

        if is_open {
            ry = draw_inline_action_picker(state, cl, cr, ry);
        }
    }

    card.bottom + 12.0
}

fn draw_inline_action_picker(state: &mut DeckState, cl: f32, cr: f32, top: f32) -> f32 {
    let box_rect = RectF::new(cl, top, cr, top + 242.0);
    state.canvas.fill_rounded_rect(box_rect, 12.0, COLOR_BG);
    state
        .canvas
        .stroke_rounded_rect(box_rect, 12.0, 1.0, COLOR_ACCENT);

    let inner_l = cl + 8.0;
    let inner_r = cr - 8.0;

    // Live interactive shortcut recorder bar at top of picker!
    let rec_label = if state.recording_key {
        "Press any key combination now... (Esc to cancel)"
    } else {
        "Record Custom Keyboard Shortcut..."
    };
    draw_pill_button(
        state,
        RectF::new(inner_l, top + 8.0, inner_r, top + 38.0),
        rec_label,
        state.recording_key,
        InternalAction::StartKeyCapture,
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
    let cell_w = ((inner_r - inner_l) - gap * 3.0) / 4.0;
    for (i, (lbl, act)) in presets.into_iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let bx = inner_l + (col as f32) * (cell_w + gap);
        let by = top + 46.0 + (row as f32) * 38.0;
        draw_pill_button(
            state,
            RectF::new(bx, by, bx + cell_w, by + 31.0),
            lbl,
            false,
            InternalAction::PickAction(act),
        );
    }

    box_rect.bottom + 10.0
}

fn draw_settings_tab(
    state: &mut DeckState,
    w: f32,
    pad: f32,
    mut y: f32,
    vp_top: f32,
    vp_bot: f32,
) -> f32 {
    let cl = pad + 18.0;
    let cr = w - pad - 18.0;

    let sys_card = RectF::new(pad, y, w - pad, y + 266.0);
    draw_glow_card(state, sys_card);

    let mut ry = y + 14.0;
    state.canvas.draw_text(
        "SYSTEM & RUNTIME",
        &state.fonts.eyebrow,
        RectF::new(cl, ry, cr, ry + 20.0),
        COLOR_TEXT_TERTIARY,
        TextAlign::Left,
    );
    ry += 26.0;

    ry = draw_toggle_row(
        state,
        cl,
        cr,
        ry,
        "Start with Windows",
        "Registers HKCU\\...\\Run (--minimized), zero background services",
        state.startup_registered,
        InternalAction::External(DeckEvent::ToggleStartWithWindows),
    );
    ry = draw_toggle_row(
        state,
        cl,
        cr,
        ry,
        "Start Minimized in System Tray",
        "Zero GUI memory allocated at boot until tray icon is clicked",
        state.config.general.start_minimized,
        InternalAction::External(DeckEvent::ToggleStartMinimized),
    );
    ry = draw_toggle_row(
        state,
        cl,
        cr,
        ry,
        "Enable Button & Gesture Remapping",
        "Unloads Win32 low-level hooks completely when turned off",
        state.config.general.enable_remapping,
        InternalAction::External(DeckEvent::ToggleMasterRemapping),
    );
    ry = draw_toggle_row(
        state,
        cl,
        cr,
        ry,
        "Automatic Per-App Profile Switching",
        "Event-driven foreground detector (0.0% idle CPU)",
        state.config.general.enable_per_app_profiles,
        InternalAction::External(DeckEvent::TogglePerAppProfiles),
    );
    let _ = draw_toggle_row(
        state,
        cl,
        cr,
        ry,
        "Cursor-Tracking Cobalt Card Glow",
        "",
        state.config.general.cursor_glow_effects,
        InternalAction::External(DeckEvent::ToggleCursorGlow),
    );

    y = sys_card.bottom + 12.0;

    let bat_card = RectF::new(pad, y, w - pad, y + 148.0);
    draw_glow_card(state, bat_card);

    let mut by = y + 14.0;
    state.canvas.draw_text(
        "POWER & BATTERY TELEMETRY",
        &state.fonts.eyebrow,
        RectF::new(cl, by, cr, by + 20.0),
        COLOR_TEXT_TERTIARY,
        TextAlign::Left,
    );
    by += 24.0;

    by = draw_toggle_row(
        state,
        cl,
        cr,
        by,
        "Low-Battery Windows Toast Notification",
        "",
        state.config.general.low_battery_notifications,
        InternalAction::External(DeckEvent::ToggleLowBatteryAlerts),
    );

    state.canvas.draw_text(
        "Alert Threshold",
        &state.fonts.small,
        RectF::new(cl, by, cl + 115.0, by + 24.0),
        COLOR_TEXT_SECONDARY,
        TextAlign::Left,
    );
    state.canvas.draw_text(
        &format!("{}%", state.config.general.low_battery_threshold),
        &state.fonts.eyebrow,
        RectF::new(cr - 52.0, by, cr, by + 24.0),
        COLOR_ACCENT_TEXT,
        TextAlign::Right,
    );
    draw_range_slider(
        state,
        RectF::new(cl + 120.0, by, cr - 58.0, by + 24.0),
        state.config.general.low_battery_threshold as f32,
        5.0,
        45.0,
        "",
        SliderKind::LowBatteryThreshold,
        vp_top,
        vp_bot,
    );
    by += 30.0;

    state.canvas.draw_text(
        "Poll Interval",
        &state.fonts.small,
        RectF::new(cl, by, cl + 115.0, by + 24.0),
        COLOR_TEXT_SECONDARY,
        TextAlign::Left,
    );
    state.canvas.draw_text(
        &format!("{}s", state.config.general.poll_interval_secs),
        &state.fonts.eyebrow,
        RectF::new(cr - 52.0, by, cr, by + 24.0),
        COLOR_TEXT_SECONDARY,
        TextAlign::Right,
    );
    draw_range_slider(
        state,
        RectF::new(cl + 120.0, by, cr - 58.0, by + 24.0),
        state.config.general.poll_interval_secs as f32,
        30.0,
        300.0,
        "",
        SliderKind::PollInterval,
        vp_top,
        vp_bot,
    );

    y = bat_card.bottom + 12.0;

    let cfg_card = RectF::new(pad, y, w - pad, y + 124.0);
    draw_glow_card(state, cfg_card);

    let cfg_path_str = crate::config::config_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "%APPDATA%\\LogiFeather\\config.toml".to_string());
    state.canvas.draw_text(
        "CONFIGURATION STORAGE",
        &state.fonts.eyebrow,
        RectF::new(cl, y + 14.0, cr, y + 32.0),
        COLOR_TEXT_TERTIARY,
        TextAlign::Left,
    );
    state.canvas.draw_text(
        &cfg_path_str,
        &state.fonts.small,
        RectF::new(cl, y + 34.0, cr, y + 56.0),
        COLOR_TEXT_SECONDARY,
        TextAlign::Left,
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
            state,
            RectF::new(bx, y + 72.0, bx + bw, y + 104.0),
            lbl,
            highlight,
            InternalAction::External(ev),
        );
    }

    cfg_card.bottom + 12.0
}

fn draw_telemetry_footer(state: &mut DeckState, w: f32, h: f32, pad: f32) {
    let top = h - FOOTER_H;
    state
        .canvas
        .draw_line(0.0, top, w, top, 1.0, COLOR_BORDER);

    let (priv_mb, _ws_mb) = current_memory_stats_mb();
    let online_count = state.snapshots.iter().filter(|d| d.online).count();
    let total_count = state.snapshots.len();

    state.canvas.fill_circle(
        pad + 4.0,
        top + FOOTER_H * 0.5,
        3.2,
        if priv_mb < 15.0 {
            COLOR_SUCCESS
        } else {
            COLOR_ACCENT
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
        format!("{online_count}/{total_count} ACTIVE{app_tag}")
    };
    state.canvas.draw_text(
        &left_text.to_ascii_uppercase(),
        &state.fonts.eyebrow,
        RectF::new(pad + 14.0, top, w - 185.0, h),
        if state.status_banner.is_some() {
            COLOR_WARNING
        } else {
            COLOR_TEXT_TERTIARY
        },
        TextAlign::Left,
    );

    let mem_str = format!("RAM {priv_mb:.1} MB • NATIVE");
    state.canvas.draw_text(
        &mem_str,
        &state.fonts.eyebrow,
        RectF::new(w - 195.0, top, w - pad, h),
        COLOR_TEXT_SECONDARY,
        TextAlign::Right,
    );
}

fn clip_rect_vertical(rect: RectF, top: f32, bottom: f32) -> Option<RectF> {
    let clipped_top = rect.top.max(top);
    let clipped_bottom = rect.bottom.min(bottom);
    if clipped_bottom - clipped_top >= 2.0 {
        Some(RectF::new(rect.left, clipped_top, rect.right, clipped_bottom))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_rect_vertical_discards_scrolled_out_controls() {
        let viewport_top = 170.0;
        let viewport_bottom = 660.0;

        // Completely scrolled behind header/tab bar
        let hidden_above = RectF::new(24.0, 110.0, 180.0, 146.0);
        assert!(clip_rect_vertical(hidden_above, viewport_top, viewport_bottom).is_none());

        // Partially scrolled under tab bar: only visible pixels remain clickable
        let partial = RectF::new(24.0, 155.0, 180.0, 195.0);
        let clipped = clip_rect_vertical(partial, viewport_top, viewport_bottom).unwrap();
        assert_eq!(clipped.top, 170.0);
        assert_eq!(clipped.bottom, 195.0);

        // Fully visible inside scroll viewport
        let inside = RectF::new(24.0, 220.0, 180.0, 256.0);
        let unchanged = clip_rect_vertical(inside, viewport_top, viewport_bottom).unwrap();
        assert_eq!(unchanged.top, 220.0);
        assert_eq!(unchanged.bottom, 256.0);
    }
}
