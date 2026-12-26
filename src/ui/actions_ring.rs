//! The Actions Ring that opens at the pointer.
//!
//! It never takes the keyboard focus, so a chosen shortcut goes to the program that was in front.
//! While it is open, hooks pick up its keys and the clicks next to it.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::sync::Once;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VIRTUAL_KEY, VK_1, VK_8, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_NUMPAD1,
    VK_NUMPAD8, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::canvas::{SoftwareCanvas, TextAlign::Center};
use super::studio::{bubble_label, slice_glyph};
use super::theme::*;
use super::widgets::{icon, Ui, F};
use super::window::{display_at, MOUSE_LEAVE};
use crate::config::AppConfig;
use crate::types::ActionsRingSlice;

/// A bubble was chosen; [`ActionsRingOverlay::take_choice`] returns it. `lparam` of this
/// and of the "closed" message is the window of the ring.
pub const WM_ACTIONS_RING_SELECTED: u32 = WM_APP + 44;
pub const WM_ACTIONS_RING_HOVER_TICK: u32 = WM_APP + 45;
pub const WM_ACTIONS_RING_CLOSED: u32 = WM_APP + 46;

const OUTER: f32 = 166.0;
const HUB: f32 = 47.0;
const BUBBLES_AT: f32 = 113.0;
const BUBBLE: f32 = 41.0;
const CENTER: f32 = OUTER + 2.0;
const MAX_BUBBLES: usize = 8;
/// A double-click on a folder must not also choose the bubble that appears under the pointer.
const FOLDER_PAUSE: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Bubble(usize),
    Hub,
    Outside,
}

/// What lies at a distance from the center. Bubbles own their whole sector, the first one at the
/// top and the others clockwise.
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

/// Gives every bubble without a name the name of its action.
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
    Chosen,
    Closed,
}

struct Ring {
    ui: Ui,
    bubbles: Vec<ActionsRingSlice>,
    title: String,
    /// Folders that lead to the entries on screen.
    path: Vec<usize>,
    pointer: (f32, f32),
    hovered: Spot,
    choice: Option<ActionsRingSlice>,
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
            folder_opened: None,
        }
    }

    /// Bubbles of the folder at the end of `path`.
    fn level(&self, path: &[usize]) -> &[ActionsRingSlice] {
        let root = &self.bubbles;
        path.iter().fold(root, |level, i| &level[*i].folder_children)
    }

    fn entries(&self) -> &[ActionsRingSlice] {
        let level = self.level(&self.path);
        &level[..level.len().min(MAX_BUBBLES)]
    }

    /// Name for the hub: the open folder, or whose ring it is.
    fn heading(&self) -> &str {
        match self.path.split_last() {
            Some((folder, parents)) => &self.level(parents)[*folder].label,
            None => &self.title,
        }
    }

    fn spot(&self, (x, y): (f32, f32)) -> Spot {
        spot_at(x - CENTER, y - CENTER, self.entries().len())
    }

    /// Returns whether the pointer went to something else.
    fn hover(&mut self, position: (f32, f32)) -> bool {
        self.pointer = position;
        let old = self.hovered;
        self.rehover();
        self.hovered != old
    }

    /// Finds out what is under the pointer after the bubbles have changed.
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

    fn choose(&mut self, index: usize) -> Outcome {
        let Some(bubble) = self.entries().get(index) else {
            return Outcome::Nothing;
        };
        if bubble.is_folder() {
            self.path.push(index);
            self.folder_opened = Some(Instant::now());
            Outcome::Changed
        } else {
            self.choice = Some(bubble.clone());
            Outcome::Chosen
        }
    }

    /// Leaves the folder, or closes the ring when there is none to leave.
    fn back(&mut self) -> Outcome {
        match self.path.pop() {
            Some(_) => Outcome::Changed,
            None => Outcome::Closed,
        }
    }

    /// `None` when the ring has no use for the key.
    fn key(&mut self, key: VIRTUAL_KEY) -> Option<Outcome> {
        match key {
            VK_ESCAPE | VK_BACK => Some(self.back()),
            VIRTUAL_KEY(k) if (VK_1.0..=VK_8.0).contains(&k) => {
                Some(self.choose(usize::from(k - VK_1.0)))
            }
            VIRTUAL_KEY(k) if (VK_NUMPAD1.0..=VK_NUMPAD8.0).contains(&k) => {
                Some(self.choose(usize::from(k - VK_NUMPAD1.0)))
            }
            _ => None,
        }
    }

    fn draw(&mut self) {
        let entries = self.entries().to_vec();
        let heading = self.heading().to_owned();
        let ui = &mut self.ui;
        let full = ui.cv.full_rect();
        ui.cv.begin(full);
        ui.begin();
        ui.cv.clear(COLOR_SURFACE);
        ui.cv
            .stroke_circle(CENTER, CENTER, OUTER - 0.75, 1.5, COLOR_BORDER);

        let mut named = None;
        for (i, bubble) in entries.iter().enumerate() {
            let angle = i as f32 / entries.len() as f32 * TAU;
            let x = CENTER + BUBBLES_AT * angle.sin();
            let y = CENTER - BUBBLES_AT * angle.cos();
            let active = self.hovered == Spot::Bubble(i);
            let (fill, edge, text) = if active {
                named = Some(bubble);
                (COLOR_ACCENT, COLOR_ACCENT_TEXT, COLOR_TEXT_PRIMARY)
            } else {
                (COLOR_SURFACE_RAISED, COLOR_BORDER, COLOR_TEXT_SECONDARY)
            };
            ui.cv.fill_circle(x, y, BUBBLE, fill);
            ui.cv.stroke_circle(x, y, BUBBLE, 1.0, edge);
            if bubble.is_folder() {
                ui.cv
                    .stroke_circle(x, y, BUBBLE - 3.5, 1.0, COLOR_ACCENT_TEXT);
            }
            let glyph = RectF::xywh(x - 20.0, y - 26.0, 40.0, 28.0);
            ui.text(glyph, slice_glyph(bubble), F::IconLarge, COLOR_TEXT_PRIMARY, Center);
            let label = RectF::xywh(x - 34.0, y + 4.0, 68.0, 17.0);
            ui.text(label, &bubble.label, F::Small, text, Center);
        }

        let edge = if self.hovered == Spot::Hub {
            COLOR_ACCENT_TEXT
        } else {
            COLOR_BORDER
        };
        ui.cv.fill_circle(CENTER, CENTER, HUB, COLOR_SURFACE_RAISED);
        ui.cv.stroke_circle(CENTER, CENTER, HUB, 1.0, edge);
        let line = |y: f32| RectF::xywh(CENTER - 41.0, CENTER + y, 82.0, 18.0);
        let glyph = if self.path.is_empty() {
            icon::CLOSE
        } else {
            icon::BACK
        };
        match named {
            Some(bubble) => ui.text(line(-9.0), &bubble.label, F::Small, COLOR_TEXT_PRIMARY, Center),
            None => {
                ui.text(line(-19.0), glyph, F::Icon, COLOR_TEXT_PRIMARY, Center);
                ui.text(line(2.0), &heading, F::Small, COLOR_TEXT_SECONDARY, Center);
            }
        }
        self.round_off();
    }

    /// Makes everything outside the ring transparent, with a smooth edge.
    fn round_off(&mut self) {
        let cv = &mut self.ui.cv;
        let (width, scale) = (cv.width_px as usize, cv.scale);
        let (center, radius) = (CENTER * scale, OUTER * scale);
        for (i, pixel) in cv.pixels().iter_mut().enumerate() {
            let dx = (i % width) as f32 + 0.5 - center;
            let dy = (i / width) as f32 + 0.5 - center;
            let cover = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            let part = |shift: u32| (((*pixel >> shift) & 0xFF) as f32 * cover) as u32;
            *pixel = ((255.0 * cover) as u32) << 24
                | part(16) << 16
                | part(8) << 8
                | part(0);
        }
    }
}

/// The ring on the screen.
struct Overlay {
    hwnd: HWND,
    controller: HWND,
    ring: Ring,
    left_top: POINT,
    /// The mouse button went down on the ring. A release alone does nothing, because the ring
    /// can open under a button that is already down.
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

    /// From pixels relative to the window.
    fn logical(&self, x: i32, y: i32) -> (f32, f32) {
        let scale = self.ring.ui.cv.scale;
        (x as f32 / scale, y as f32 / scale)
    }

    /// Whether a point on the screen is next to the ring.
    fn misses(&self, point: POINT) -> bool {
        let position = self.logical(point.x - self.left_top.x, point.y - self.left_top.y);
        self.ring.spot(position) == Spot::Outside
    }
}

pub struct ActionsRingOverlay {
    hwnd: HWND,
}

impl ActionsRingOverlay {
    /// Opens the ring around a point on the screen, as far as it fits there.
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
}

impl Drop for ActionsRingOverlay {
    fn drop(&mut self) {
        // The state goes first so that messages from closing the window find nothing.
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

/// Uses Escape, Backspace and the digits, unless they are part of a shortcut.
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

/// Closes the ring when something next to it is clicked. The click still arrives there.
unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let pressed = matches!(
        wparam.0 as u32,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
    );
    if code == HC_ACTION as i32 && pressed {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        with_overlay(|overlay| {
            if overlay.misses(info.pt) {
                overlay.finish(Outcome::Closed);
            }
        });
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
        // At the right of the ring of eight.
        bubbles[2].label = "Tools".into();
        bubbles[2].folder_children = config.actions_ring[..4].to_vec();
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
        // Just left of the top still belongs to the first bubble.
        assert_eq!(spot_at(-5.0, -100.0, 8), Spot::Bubble(0));
        assert_eq!(spot_at(-60.0, -80.0, 8), Spot::Bubble(7));
        assert_eq!(spot_at(0.0, 0.0, 8), Spot::Hub);
        assert_eq!(spot_at(0.0, OUTER + 1.0, 8), Spot::Outside);
        assert_eq!(spot_at(0.0, 100.0, 0), Spot::Outside);
    }

    #[test]
    fn folders_open_inside_the_ring_and_lead_back() {
        let mut ring = ring(1.0);
        assert_eq!(ring.click(at(1)), Outcome::Changed);
        assert_eq!((ring.entries().len(), ring.heading()), (4, "Tools"));
        // The second half of a double-click.
        assert_eq!(ring.click(at(1)), Outcome::Nothing);
        ring.folder_opened = None;
        assert_eq!(ring.click((CENTER, CENTER)), Outcome::Changed);
        assert_eq!((ring.entries().len(), ring.heading()), (8, "Code Editors"));
        assert_eq!(ring.choice, None);
        assert_eq!(ring.click((CENTER, CENTER)), Outcome::Closed);

        let child = ring.bubbles[2].folder_children[1].clone();
        assert!(!child.label.is_empty());
        ring.click(at(1));
        ring.folder_opened = None;
        assert_eq!(ring.click(at(1)), Outcome::Chosen);
        assert_eq!(ring.choice, Some(child));
    }

    #[test]
    fn keys_choose_and_go_back() {
        let mut ring = ring(1.0);
        assert_eq!(ring.key(VK_SHIFT), None);
        assert_eq!(ring.key(VIRTUAL_KEY(VK_1.0 + 2)), Some(Outcome::Changed));
        // The folder has four entries.
        assert_eq!(ring.key(VK_8), Some(Outcome::Nothing));
        assert_eq!(ring.key(VK_BACK), Some(Outcome::Changed));
        assert_eq!(ring.key(VK_NUMPAD1), Some(Outcome::Chosen));
        assert_eq!(ring.choice, Some(ring.bubbles[0].clone()));
        assert_eq!(ring.key(VK_ESCAPE), Some(Outcome::Closed));
    }

    #[test]
    fn draws_a_round_window() {
        for scale in [1.0, 1.25, 2.0] {
            let mut ring = ring(scale);
            assert!(ring.hover(at(0)));
            assert!(!ring.hover(at(0)));
            ring.draw();
            ring.ui.cv.save_snapshot(&format!("overlay-{scale}"));
            let width = ring.ui.cv.width_px as usize;
            let pixels = ring.ui.cv.pixels();
            assert_eq!((pixels[0], pixels[width - 1]), (0, 0));
            assert_eq!(pixels[width * (width / 2) + width / 2] >> 24, 0xFF);
            // Windows expects colors that are already multiplied by the alpha value.
            for pixel in pixels {
                let [b, g, r, a] = pixel.to_le_bytes();
                assert!(b.max(g).max(r) <= a);
            }
            ring.click(at(1));
            ring.rehover();
            ring.draw();
            ring.ui.cv.save_snapshot(&format!("overlay-folder-{scale}"));
        }
    }
}
