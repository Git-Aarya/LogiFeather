//! Floating radial Actions Ring overlay modeled directly on Logi Options+.
//!
//! Renders detached circular floating bubbles with per-pixel premultiplied alpha, soft drop
//! shadows, an open transparent center around a floating hub, hover scale-up with directional
//! hub pointer arc, nested folders up to 9 sub-bubbles, live scroll-wheel dial bubbles, and
//! both tap-to-toggle and hold-and-flick selection without ever stealing keyboard focus.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::Once;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VIRTUAL_KEY, VK_1, VK_9, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_NUMPAD1,
    VK_NUMPAD9, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::canvas::{SoftwareCanvas, TextAlign::Center};
use super::studio::{bubble_label, slice_glyph};
use super::theme::*;
use super::widgets::{icon, Ui, F};
use super::window::{display_at, MOUSE_LEAVE};
use crate::config::AppConfig;
use crate::types::{
    ActionsRingSlice, RingDialKind, MAX_RING_FOLDER_BUBBLES, MAX_RING_ROOT_BUBBLES,
};

/// A bubble was chosen; [`ActionsRingOverlay::take_choice`] returns it. `lparam` of every ring
/// message is the HWND of the originating ring window.
pub const WM_ACTIONS_RING_SELECTED: u32 = WM_APP + 44;
pub const WM_ACTIONS_RING_HOVER_TICK: u32 = WM_APP + 45;
pub const WM_ACTIONS_RING_CLOSED: u32 = WM_APP + 46;
pub const WM_ACTIONS_RING_DIAL_STEP: u32 = WM_APP + 47;
pub const WM_ACTIONS_RING_FOLDER_OPEN: u32 = WM_APP + 48;

const OUTER: f32 = 178.0;
const HUB: f32 = 49.0;
const BUBBLES_AT: f32 = 122.0;
const BUBBLE: f32 = 38.0;
const BUBBLE_HOVER: f32 = 43.0;
const SHADOW_PAD: f32 = 14.0;
const CENTER: f32 = OUTER + SHADOW_PAD;
const FOLDER_PAUSE: Duration = Duration::from_millis(220);
const HOLD_FLICK_MIN: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Bubble(usize),
    Hub,
    Outside,
}

/// Maps a point relative to ring center to the floating hub, a radial bubble sector, or outside.
fn spot_at(dx: f32, dy: f32, bubbles: usize) -> Spot {
    let distance = dx.hypot(dy);
    if distance <= HUB {
        Spot::Hub
    } else if distance > OUTER || bubbles == 0 {
        Spot::Outside
    } else {
        let turn = dx.atan2(-dy) / TAU;
        let sector = (turn * bubbles as f32).round() as i32;
        Spot::Bubble(sector.rem_euclid(bubbles as i32) as usize)
    }
}

fn name_bubbles(config: &AppConfig, bubbles: &mut [ActionsRingSlice]) {
    for bubble in bubbles {
        bubble.label = bubble_label(config, bubble);
        name_bubbles(config, &mut bubble.folder_children);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Nothing,
    Changed,
    FolderOpened,
    Chosen,
    DialStepped,
    Closed,
}

#[derive(Debug, PartialEq)]
enum DialStep {
    BuiltIn(RingDialKind, i8),
    Custom(String, i8),
}

struct Ring {
    ui: Ui,
    bubbles: Vec<ActionsRingSlice>,
    title: String,
    path: Vec<usize>,
    pointer: (f32, f32),
    hovered: Spot,
    choice: Option<ActionsRingSlice>,
    // Each posted controller message consumes one step in arrival order.
    pending_steps: VecDeque<DialStep>,
    /// Visual feedback offset (in steps) on the currently scrolled dial bubble.
    dial_visual_ticks: i32,
    opened_at: Instant,
    folder_opened: Option<Instant>,
}

impl Ring {
    fn new(cv: SoftwareCanvas, bubbles: Vec<ActionsRingSlice>, title: String) -> Self {
        Self {
            ui: Ui::new(cv),
            bubbles,
            title,
            path: Vec::new(),
            pointer: (-999.0, -999.0),
            hovered: Spot::Outside,
            choice: None,
            pending_steps: VecDeque::new(),
            dial_visual_ticks: 0,
            opened_at: Instant::now(),
            folder_opened: None,
        }
    }

    fn level(&self, path: &[usize]) -> &[ActionsRingSlice] {
        let root = &self.bubbles;
        path.iter().fold(root, |level, i| &level[*i].folder_children)
    }

    fn entries(&self) -> &[ActionsRingSlice] {
        let level = self.level(&self.path);
        let max = if self.path.is_empty() {
            MAX_RING_ROOT_BUBBLES
        } else {
            MAX_RING_FOLDER_BUBBLES
        };
        &level[..level.len().min(max)]
    }

    fn heading(&self) -> &str {
        match self.path.split_last() {
            Some((folder, parents)) => &self.level(parents)[*folder].label,
            None => &self.title,
        }
    }

    fn spot(&self, (x, y): (f32, f32)) -> Spot {
        spot_at(x - CENTER, y - CENTER, self.entries().len())
    }

    fn hover(&mut self, position: (f32, f32)) -> bool {
        self.pointer = position;
        let old = self.hovered;
        self.rehover();
        if self.hovered != old {
            self.dial_visual_ticks = 0;
            true
        } else {
            false
        }
    }

    fn rehover(&mut self) {
        self.hovered = self.spot(self.pointer);
    }

    fn click(&mut self, position: (f32, f32)) -> Outcome {
        let paused = |opened: Instant| opened.elapsed() < FOLDER_PAUSE;
        if self.folder_opened.is_some_and(paused) {
            return Outcome::Nothing;
        }
        match self.spot(position) {
            Spot::Bubble(i) => self.choose(i),
            Spot::Hub => self.back(),
            Spot::Outside => Outcome::Nothing,
        }
    }

    fn take_dial_step(&mut self) -> Option<(RingDialKind, i8)> {
        let DialStep::BuiltIn(dial, step) = *self.pending_steps.front()? else {
            return None;
        };
        self.pending_steps.pop_front();
        Some((dial, step))
    }

    fn take_custom_dial_step(&mut self) -> Option<(String, i8)> {
        if !matches!(self.pending_steps.front(), Some(DialStep::Custom(..))) {
            return None;
        }
        let DialStep::Custom(id, step) = self.pending_steps.pop_front()? else {
            return None;
        };
        Some((id, step))
    }

    fn wheel(&mut self, delta: i16) -> Outcome {
        let Spot::Bubble(i) = self.hovered else {
            return Outcome::Nothing;
        };
        let Some((dial, custom_id)) = self
            .entries()
            .get(i)
            .map(|b| (b.dial, b.custom_adjustment_id.clone()))
        else {
            return Outcome::Nothing;
        };
        let step = if delta > 0 {
            1i8
        } else if delta < 0 {
            -1i8
        } else {
            return Outcome::Nothing;
        };
        if let Some(dial) = dial {
            self.dial_visual_ticks = (self.dial_visual_ticks + i32::from(step)).clamp(-12, 12);
            self.pending_steps.push_back(DialStep::BuiltIn(dial, step));
            return Outcome::DialStepped;
        }
        if let Some(id) = custom_id {
            self.dial_visual_ticks = (self.dial_visual_ticks + i32::from(step)).clamp(-12, 12);
            self.pending_steps.push_back(DialStep::Custom(id, step));
            return Outcome::DialStepped;
        }
        Outcome::Nothing
    }

    /// Hold-and-Flick release: if held >= 180ms and hovering a bubble, activate it immediately.
    fn release_trigger(&mut self) -> Outcome {
        if self.opened_at.elapsed() < HOLD_FLICK_MIN {
            return Outcome::Nothing;
        }
        match self.hovered {
            Spot::Bubble(i) => self.choose(i),
            _ => Outcome::Nothing,
        }
    }

    fn choose(&mut self, index: usize) -> Outcome {
        let Some(bubble) = self.entries().get(index) else {
            return Outcome::Nothing;
        };
        if bubble.is_folder() {
            self.path.push(index);
            self.folder_opened = Some(Instant::now());
            self.dial_visual_ticks = 0;
            Outcome::FolderOpened
        } else {
            self.choice = Some(bubble.clone());
            Outcome::Chosen
        }
    }

    fn back(&mut self) -> Outcome {
        self.dial_visual_ticks = 0;
        match self.path.pop() {
            Some(_) => Outcome::Changed,
            None => Outcome::Closed,
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) -> Option<Outcome> {
        let max_num = if self.path.is_empty() { 8 } else { 9 };
        match key {
            VK_ESCAPE | VK_BACK => Some(self.back()),
            VIRTUAL_KEY(k) if (VK_1.0..=VK_9.0).contains(&k) => {
                let idx = usize::from(k - VK_1.0);
                if idx < max_num {
                    Some(self.choose(idx))
                } else {
                    Some(Outcome::Nothing)
                }
            }
            VIRTUAL_KEY(k) if (VK_NUMPAD1.0..=VK_NUMPAD9.0).contains(&k) => {
                let idx = usize::from(k - VK_NUMPAD1.0);
                if idx < max_num {
                    Some(self.choose(idx))
                } else {
                    Some(Outcome::Nothing)
                }
            }
            _ => None,
        }
    }

    fn bubble_layout(&self, entries: &[ActionsRingSlice]) -> Vec<(f32, f32, f32, f32)> {
        let count = entries.len().max(1) as f32;
        entries
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let angle = i as f32 / count * TAU;
                let x = CENTER + BUBBLES_AT * angle.sin();
                let y = CENTER - BUBBLES_AT * angle.cos();
                let r = if self.hovered == Spot::Bubble(i) {
                    BUBBLE_HOVER
                } else {
                    BUBBLE
                };
                (x, y, r, angle)
            })
            .collect()
    }

    fn draw(&mut self) {
        let entries = self.entries().to_vec();
        let heading = self.heading().to_owned();
        let layout = self.bubble_layout(&entries);
        let hovered = self.hovered;
        let dial_ticks = self.dial_visual_ticks;
        let in_folder = !self.path.is_empty();

        let ui = &mut self.ui;
        let full = ui.cv.full_rect();
        ui.cv.begin(full);
        ui.begin();
        // Base glass tint (outer pixels become transparent in `compose_floating_alpha`).
        ui.cv.clear(Rgba::hex(0x0B0D12));

        // Delicate luminous ring track linking the 8 floating detached bubbles.
        ui.cv
            .stroke_circle(CENTER, CENTER, BUBBLES_AT, 2.0, Rgba::hex_alpha(0x4A5266, 175));

        let mut hovered_entry: Option<(&ActionsRingSlice, f32)> = None;
        for (i, (bubble, &(x, y, r, angle))) in entries.iter().zip(&layout).enumerate() {
            let active = hovered == Spot::Bubble(i);
            let accent = bubble
                .accent_rgb
                .map(|rgb| Rgba::from_rgb(rgb, 255))
                .unwrap_or(COLOR_ACCENT);

            let (fill, edge, glyph_col, label_col) = if active {
                hovered_entry = Some((bubble, angle));
                (
                    accent,
                    Rgba::hex(0xC6DAFF),
                    COLOR_TEXT_PRIMARY,
                    COLOR_TEXT_PRIMARY,
                )
            } else {
                let idle_edge = if bubble.is_folder() {
                    Rgba::hex_alpha(0x5B8CFF, 210)
                } else if bubble.is_dial() {
                    Rgba::hex_alpha(0x467AFF, 195)
                } else {
                    Rgba::hex(0x2A2F3A)
                };
                (
                    Rgba::hex(0x16181E),
                    idle_edge,
                    COLOR_TEXT_PRIMARY,
                    COLOR_TEXT_SECONDARY,
                )
            };

            ui.cv.fill_circle(x, y, r, fill);
            ui.cv
                .stroke_circle(x, y, r - 0.6, if active { 2.0 } else { 1.2 }, edge);

            // Live dial arc around dial bubbles.
            if bubble.is_dial() {
                let sweep = if active {
                    let frac = ((dial_ticks + 12) as f32 / 24.0).clamp(0.12, 0.92);
                    TAU * frac
                } else {
                    TAU * 0.42
                };
                let dial_col = if active {
                    COLOR_TEXT_PRIMARY
                } else {
                    COLOR_ACCENT_TEXT
                };
                ui.cv
                    .stroke_arc(x, y, r - 4.2, -TAU * 0.25, sweep, 2.2, dial_col);
            } else if bubble.is_folder() {
                // Logi Options+ 3-dot folder indicator near bottom of the bubble.
                for d in [-6.5f32, 0.0, 6.5] {
                    ui.cv.fill_circle(
                        x + d,
                        y + r - 8.5,
                        1.7,
                        if active {
                            COLOR_TEXT_PRIMARY
                        } else {
                            COLOR_ACCENT_TEXT
                        },
                    );
                }
            }

            let glyph = RectF::xywh(x - 20.0, y - 24.0, 40.0, 26.0);
            ui.text(glyph, slice_glyph(bubble), F::IconLarge, glyph_col, Center);
            let label = RectF::xywh(x - (r - 5.0), y + 4.0, (r - 5.0) * 2.0, 16.0);
            ui.text(label, &bubble.label, F::Small, label_col, Center);
        }

        // Detached floating center hub.
        let hub_edge = if hovered == Spot::Hub {
            COLOR_ACCENT_TEXT
        } else {
            Rgba::hex(0x2C313D)
        };
        ui.cv.fill_circle(CENTER, CENTER, HUB, Rgba::hex(0x111318));
        ui.cv.stroke_circle(CENTER, CENTER, HUB - 0.6, 1.4, hub_edge);

        // Directional cobalt pointer arc on hub rim pointing toward the hovered bubble.
        if let Some((_, angle)) = hovered_entry {
            let arc_span = TAU / (entries.len().max(1) as f32 * 1.45);
            ui.cv.stroke_arc(
                CENTER,
                CENTER,
                HUB - 2.2,
                angle - arc_span * 0.5,
                arc_span,
                3.0,
                COLOR_ACCENT_TEXT,
            );
        }

        let hub_line = |y_off: f32| RectF::xywh(CENTER - 42.0, CENTER + y_off, 84.0, 17.0);
        match hovered_entry {
            Some((bubble, _)) => {
                ui.text(hub_line(-14.0), &bubble.label, F::Small, COLOR_TEXT_PRIMARY, Center);
                let sub = if bubble.is_folder() {
                    format!("{} items", bubble.folder_children.len())
                } else if bubble.is_dial() {
                    "Scroll wheel".to_owned()
                } else if !bubble.subtitle.is_empty() {
                    bubble.subtitle.clone()
                } else {
                    bubble.action.short_label()
                };
                ui.text(hub_line(3.0), &sub, F::Small, COLOR_ACCENT_TEXT, Center);
            }
            None => {
                let glyph = if in_folder { icon::BACK } else { icon::CLOSE };
                ui.text(hub_line(-19.0), glyph, F::Icon, COLOR_TEXT_PRIMARY, Center);
                ui.text(hub_line(2.0), &heading, F::Small, COLOR_TEXT_SECONDARY, Center);
            }
        }

        self.compose_floating_alpha(&layout);
    }

    /// Applies Logi Options+ floating detached bubble alpha + soft drop shadows + open transparent
    /// center gap, premultiplying RGB cleanly for Windows `UpdateLayeredWindow`.
    fn compose_floating_alpha(&mut self, layout: &[(f32, f32, f32, f32)]) {
        let cv = &mut self.ui.cv;
        let (width, scale) = (cv.width_px as usize, cv.scale);
        let (cx, cy) = (CENTER * scale, CENTER * scale);
        let hub_r = HUB * scale;
        let track_r = BUBBLES_AT * scale;
        let track_half_w = 5.5 * scale;
        let shadow_reach = 10.0 * scale;
        let bubbles_px: Vec<(f32, f32, f32)> = layout
            .iter()
            .map(|&(x, y, r, _)| (x * scale, y * scale, r * scale))
            .collect();

        for (i, pixel) in cv.pixels().iter_mut().enumerate() {
            let px = (i % width) as f32 + 0.5;
            let py = (i / width) as f32 + 0.5;

            let d_center = (px - cx).hypot(py - cy);
            let mut body_alpha = ((hub_r + 0.5 - d_center).clamp(0.0, 1.0)) * 0.95;
            let mut shadow_alpha = if d_center > hub_r && d_center < hub_r + shadow_reach {
                let t = 1.0 - (d_center - hub_r) / shadow_reach;
                0.38 * t * t
            } else {
                0.0
            };

            // Subtle frosted guide halo ring connecting the floating bubbles.
            let d_track = (d_center - track_r).abs();
            if d_track < track_half_w {
                let t = 1.0 - d_track / track_half_w;
                body_alpha = body_alpha.max(0.24 * t * t);
            }

            // Detached floating bubbles + soft drop shadows.
            for &(bx, by, br) in &bubbles_px {
                let db = (px - bx).hypot(py - by);
                if db <= br + 0.75 {
                    let cov = (br + 0.5 - db).clamp(0.0, 1.0) * 0.97;
                    body_alpha = body_alpha.max(cov);
                } else if db < br + shadow_reach {
                    let t = 1.0 - (db - br) / shadow_reach;
                    shadow_alpha = shadow_alpha.max(0.42 * t * t);
                }
            }

            let out_a = body_alpha.max(shadow_alpha).clamp(0.0, 1.0);
            if out_a <= 0.002 {
                *pixel = 0;
                continue;
            }
            let raw = *pixel;
            // Pure shadow outside solid/frosted shapes renders dark translucent black.
            let color_weight = if body_alpha > 0.001 {
                (body_alpha / out_a).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let a_u8 = (out_a * 255.0).round() as u32;
            let premul = |shift: u32| {
                let ch = ((raw >> shift) & 0xFF) as f32 * color_weight * out_a;
                (ch.round() as u32).min(a_u8)
            };
            *pixel = (a_u8 << 24) | (premul(16) << 16) | (premul(8) << 8) | premul(0);
        }
    }
}

struct Overlay {
    hwnd: HWND,
    controller: HWND,
    ring: Ring,
    left_top: POINT,
    pressed: bool,
    tracking: bool,
    hooks: Vec<HHOOK>,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

fn with_overlay<R>(action: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    OVERLAY.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(action))
}

impl Overlay {
    fn tell_controller(&self, message: u32) {
        unsafe {
            let lparam = LPARAM(self.hwnd.0 as isize);
            let _ = PostMessageW(self.controller, message, WPARAM(0), lparam);
        }
    }

    fn redraw(&mut self) {
        self.ring.draw();
        self.ring.ui.cv.present_layered(self.hwnd, self.left_top);
    }

    fn finish(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Nothing => {}
            Outcome::Changed => {
                self.ring.rehover();
                self.redraw();
            }
            Outcome::FolderOpened => {
                self.ring.rehover();
                self.redraw();
                self.tell_controller(WM_ACTIONS_RING_FOLDER_OPEN);
            }
            Outcome::DialStepped => {
                self.redraw();
                self.tell_controller(WM_ACTIONS_RING_DIAL_STEP);
            }
            Outcome::Chosen => self.tell_controller(WM_ACTIONS_RING_SELECTED),
            Outcome::Closed => self.tell_controller(WM_ACTIONS_RING_CLOSED),
        }
    }

    fn moved(&mut self, position: (f32, f32)) {
        if self.ring.hover(position) {
            if matches!(self.ring.hovered, Spot::Bubble(_)) {
                self.tell_controller(WM_ACTIONS_RING_HOVER_TICK);
            }
            self.redraw();
        }
    }

    fn logical(&self, x: i32, y: i32) -> (f32, f32) {
        let scale = self.ring.ui.cv.scale;
        (x as f32 / scale, y as f32 / scale)
    }

    fn misses(&self, point: POINT) -> bool {
        let position = self.logical(point.x - self.left_top.x, point.y - self.left_top.y);
        self.ring.spot(position) == Spot::Outside
    }
}

pub struct ActionsRingOverlay {
    hwnd: HWND,
}

impl ActionsRingOverlay {
    /// Opens the floating Actions Ring centered around `(x, y)` on screen.
    pub fn show(
        controller: HWND,
        (x, y): (i32, i32),
        config: &AppConfig,
        mut bubbles: Vec<ActionsRingSlice>,
        title: String,
    ) -> Option<Self> {
        static REGISTER: Once = Once::new();
        name_bubbles(config, &mut bubbles);
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            let class_name = w!("LogiFeatherActionsRingClass");
            REGISTER.call_once(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(ring_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: class_name,
                    ..Default::default()
                });
            });

            let (work, scale) = display_at(POINT { x, y });
            let size = (2.0 * CENTER * scale).round() as i32;
            let left_top = POINT {
                x: (x - size / 2).min(work.right - size).max(work.left),
                y: (y - size / 2).min(work.bottom - size).max(work.top),
            };
            let cv = SoftwareCanvas::new(size, size, scale)?;
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
                class_name,
                w!("LogiFeather Actions Ring"),
                WS_POPUP,
                left_top.x,
                left_top.y,
                size,
                size,
                None,
                None,
                hinstance,
                None,
            )
            .ok()?;

            let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), hinstance, 0);
            let clicks = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), hinstance, 0);
            let mut overlay = Overlay {
                hwnd,
                controller,
                ring: Ring::new(cv, bubbles, title),
                left_top,
                pressed: false,
                tracking: false,
                hooks: keys.into_iter().chain(clicks).collect(),
            };
            let start = overlay.logical(x - left_top.x, y - left_top.y);
            overlay.ring.hover(start);
            overlay.redraw();
            OVERLAY.set(Some(overlay));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Some(Self { hwnd })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn take_choice(&mut self) -> Option<ActionsRingSlice> {
        with_overlay(|overlay| overlay.ring.choice.take()).flatten()
    }

    pub fn take_dial_step(&mut self) -> Option<(RingDialKind, i8)> {
        with_overlay(|overlay| overlay.ring.take_dial_step()).flatten()
    }

    pub fn take_custom_dial_step(&mut self) -> Option<(String, i8)> {
        with_overlay(|overlay| overlay.ring.take_custom_dial_step()).flatten()
    }

    /// Called when the physical button that summoned the ring is released (Hold-and-Flick mode).
    /// Returns `true` if releasing triggered an action or opened a folder.
    pub fn release_trigger(&mut self) -> bool {
        with_overlay(|overlay| {
            let outcome = overlay.ring.release_trigger();
            let triggered = !matches!(outcome, Outcome::Nothing);
            overlay.finish(outcome);
            triggered
        })
        .unwrap_or(false)
    }
}

impl Drop for ActionsRingOverlay {
    fn drop(&mut self) {
        let overlay = OVERLAY.take();
        unsafe {
            for hook in overlay.iter().flat_map(|o| &o.hooks) {
                let _ = UnhookWindowsHookEx(*hook);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn ring_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let point = (
        i32::from((lparam.0 & 0xFFFF) as i16),
        i32::from(((lparam.0 >> 16) & 0xFFFF) as i16),
    );
    let handled = match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => with_overlay(|overlay| {
            if !std::mem::replace(&mut overlay.tracking, true) {
                let mut request = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut request);
            }
            let position = overlay.logical(point.0, point.1);
            overlay.moved(position);
        }),
        WM_MOUSEWHEEL => with_overlay(|overlay| {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let outcome = overlay.ring.wheel(delta);
            overlay.finish(outcome);
        }),
        MOUSE_LEAVE => with_overlay(|overlay| {
            overlay.tracking = false;
            overlay.moved((-999.0, -999.0));
        }),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => with_overlay(|overlay| {
            overlay.pressed = true;
            SetCapture(hwnd);
        }),
        WM_LBUTTONUP | WM_RBUTTONUP => with_overlay(|overlay| {
            if std::mem::take(&mut overlay.pressed) {
                let _ = ReleaseCapture();
                let position = overlay.logical(point.0, point.1);
                let outcome = if msg == WM_LBUTTONUP {
                    overlay.ring.click(position)
                } else {
                    overlay.ring.back()
                };
                overlay.finish(outcome);
            }
        }),
        WM_CLOSE => with_overlay(|overlay| overlay.finish(Outcome::Closed)),
        _ => None,
    };
    match handled {
        Some(()) => LRESULT(0),
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 as u32 == WM_KEYDOWN {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let down = |key: &VIRTUAL_KEY| GetAsyncKeyState(key.0.into()) < 0;
        let modifiers = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];
        if !info.flags.contains(LLKHF_INJECTED) && !modifiers.iter().any(down) {
            let used = with_overlay(|overlay| {
                let outcome = overlay.ring.key(VIRTUAL_KEY(info.vkCode as u16))?;
                overlay.finish(outcome);
                Some(())
            });
            if used.flatten().is_some() {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let msg = wparam.0 as u32;
    if code == HC_ACTION as i32 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            with_overlay(|overlay| {
                if overlay.misses(info.pt) {
                    overlay.finish(Outcome::Closed);
                }
            });
        } else if msg == WM_MOUSEWHEEL {
            let delta = ((info.mouseData >> 16) & 0xFFFF) as i16;
            let consumed = with_overlay(|overlay| {
                let outcome = overlay.ring.wheel(delta);
                if !matches!(outcome, Outcome::Nothing) {
                    overlay.finish(outcome);
                    return true;
                }
                false
            });
            if consumed == Some(true) {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: [(f32, f32); 4] = [
        (0.0, -BUBBLES_AT),
        (BUBBLES_AT, 0.0),
        (0.0, BUBBLES_AT),
        (-BUBBLES_AT, 0.0),
    ];

    fn at(bubble: usize) -> (f32, f32) {
        (CENTER + AT[bubble].0, CENTER + AT[bubble].1)
    }

    fn ring(scale: f32) -> Ring {
        let config = AppConfig::default();
        let mut bubbles = config.actions_ring.clone();
        bubbles[0].dial = Some(RingDialKind::Volume);
        bubbles[2].label = "Tools".into();
        let mut children = config.actions_ring.clone();
        children.push(config.actions_ring[0].clone()); // 9 sub-bubbles
        bubbles[2].folder_children = children;
        bubbles[2].folder_children[1].label.clear();
        name_bubbles(&config, &mut bubbles);
        let size = (2.0 * CENTER * scale).round() as i32;
        let cv = SoftwareCanvas::new(size, size, scale).unwrap();
        Ring::new(cv, bubbles, "Code Editors".into())
    }

    #[test]
    fn sectors_start_at_the_top_and_run_clockwise() {
        for (quarter, (dx, dy)) in AT.into_iter().enumerate() {
            assert_eq!(spot_at(dx, dy, 8), Spot::Bubble(quarter * 2));
            assert_eq!(spot_at(dx, dy, 4), Spot::Bubble(quarter));
            assert_eq!(spot_at(dx, dy, 1), Spot::Bubble(0));
        }
        assert_eq!(spot_at(-5.0, -100.0, 8), Spot::Bubble(0));
        assert_eq!(spot_at(-60.0, -80.0, 8), Spot::Bubble(7));
        assert_eq!(spot_at(0.0, 0.0, 8), Spot::Hub);
        assert_eq!(spot_at(0.0, OUTER + 1.0, 8), Spot::Outside);
        assert_eq!(spot_at(0.0, 100.0, 0), Spot::Outside);
    }

    #[test]
    fn folders_support_nine_sub_bubbles_and_lead_back() {
        let mut ring = ring(1.0);
        assert_eq!(ring.click(at(1)), Outcome::FolderOpened);
        assert_eq!((ring.entries().len(), ring.heading()), (9, "Tools"));
        assert_eq!(ring.click(at(1)), Outcome::Nothing);
        ring.folder_opened = None;
        assert_eq!(ring.key(VK_9), Some(Outcome::Chosen));
        assert!(ring.choice.is_some());

        ring.choice = None;
        assert_eq!(ring.click((CENTER, CENTER)), Outcome::Changed);
        assert_eq!((ring.entries().len(), ring.heading()), (8, "Code Editors"));
        assert_eq!(ring.click((CENTER, CENTER)), Outcome::Closed);
    }

    #[test]
    fn dial_wheel_and_hold_flick_work() {
        let mut ring = ring(1.0);
        ring.hover(at(0));
        assert_eq!(ring.wheel(120), Outcome::DialStepped);
        assert_eq!(ring.take_dial_step(), Some((RingDialKind::Volume, 1)));
        assert_eq!(ring.wheel(-120), Outcome::DialStepped);
        assert_eq!(ring.take_dial_step(), Some((RingDialKind::Volume, -1)));

        // Quick release (<180ms) stays open; held release (>=180ms) chooses hovered bubble.
        assert_eq!(ring.release_trigger(), Outcome::Nothing);
        ring.opened_at = Instant::now() - Duration::from_millis(250);
        assert_eq!(ring.release_trigger(), Outcome::Chosen);
        assert!(ring.choice.is_some());
    }

    #[test]
    fn bursts_keep_dial_steps_in_order() {
        let mut ring = ring(1.0);
        ring.hover(at(0));
        ring.wheel(120);
        ring.wheel(-120);
        ring.bubbles[0].dial = None;
        ring.bubbles[0].custom_adjustment_id = Some("dial".into());
        ring.wheel(-120);
        ring.wheel(120);
        assert_eq!(ring.take_custom_dial_step(), None);
        assert_eq!(ring.take_dial_step(), Some((RingDialKind::Volume, 1)));
        assert_eq!(ring.take_dial_step(), Some((RingDialKind::Volume, -1)));
        assert_eq!(ring.take_dial_step(), None);
        assert_eq!(ring.take_custom_dial_step(), Some(("dial".into(), -1)));
        assert_eq!(ring.take_custom_dial_step(), Some(("dial".into(), 1)));
        assert!(ring.pending_steps.is_empty());
    }

    #[test]
    fn custom_adjustment_dial_wheel_emits_custom_step() {
        let mut ring = ring(1.0);
        ring.bubbles[0].dial = None;
        ring.bubbles[0].custom_adjustment_id = Some("my-encoder".to_owned());
        ring.hover(at(0));
        assert_eq!(ring.wheel(120), Outcome::DialStepped);
        assert_eq!(
            ring.take_custom_dial_step(),
            Some(("my-encoder".to_owned(), 1))
        );
        assert_eq!(ring.wheel(-120), Outcome::DialStepped);
        assert_eq!(
            ring.take_custom_dial_step(),
            Some(("my-encoder".to_owned(), -1))
        );
    }

    #[test]
    fn draws_floating_detached_ring_with_transparent_gap_and_valid_premultiplied_alpha() {
        for scale in [1.0, 1.25, 2.0] {
            let mut ring = ring(scale);
            assert!(ring.hover(at(0)));
            ring.draw();
            ring.ui.cv.save_snapshot(&format!("overlay-{scale}"));
            let width = ring.ui.cv.width_px as usize;
            let pixels = ring.ui.cv.pixels();
            // Corners are fully transparent.
            assert_eq!((pixels[0], pixels[width - 1]), (0, 0));
            // Center hub is visible.
            let center_alpha = pixels[width * (width / 2) + width / 2] >> 24;
            assert!(center_alpha >= 230, "hub should be solid, got {center_alpha}");
            // Gap between hub (49) and bubbles (122 - 43 = 79) at r=66 has transparent openness!
            let gap_x = ((CENTER + 66.0) * scale) as usize;
            let gap_y = (CENTER * scale) as usize;
            let gap_alpha = pixels[gap_y * width + gap_x] >> 24;
            assert!(gap_alpha < 30, "open gap between hub and bubbles should be transparent, got {gap_alpha}");
            // Windows premultiplied alpha invariant holds for every single pixel.
            for pixel in pixels {
                let [b, g, r, a] = pixel.to_le_bytes();
                assert!(b.max(g).max(r) <= a);
            }
        }
    }
}
