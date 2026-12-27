//! The studio window: input, painting and the text box behind every field.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Once;

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, GetStockObject, InvalidateRect, MonitorFromPoint,
    MonitorFromWindow, ScreenToClient, SetBkColor, SetTextColor, BLACK_BRUSH, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LWIN,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub use super::studio::{DeckData, DeckEvent};
use super::canvas::{FontHandle, SoftwareCanvas, GLOW_RADIUS};
use super::studio::{FilePurpose, Request, Studio, HEADER_H, HEIGHT, WIDTH};
use super::system::pick_file;
use super::theme::*;
use super::widgets::{EditRequest, Id, Ui};
use crate::types::KeyMod;

pub const WM_DECK_INTERACTION: u32 = WM_APP + 42;
pub const WM_DECK_REQUEST_CLOSE: u32 = WM_APP + 43;
/// Sent to the window itself when a recording has ended.
pub const WM_DECK_RECORDED: u32 = WM_APP + 47;
/// A text box is done. `wparam` tells whether to keep the text and `lparam` which box it was.
const WM_DECK_EDITED: u32 = WM_APP + 48;
const WM_DECK_FILE: u32 = WM_APP + 49;

/// `WM_MOUSELEAVE`, which the bindings keep with the common controls.
pub(super) const MOUSE_LEAVE: u32 = 0x02A3;
const EM_SETSEL: u32 = 0x00B1;
const EM_LIMITTEXT: u32 = 0x00C5;
const EM_SETMARGINS: u32 = 0x00D3;
const BOTH_MARGINS: usize = 3;
const MAX_TEXT: usize = 2000;
const SCROLL_STEP: f32 = 64.0;

thread_local! {
    static DECK: RefCell<Option<Deck>> = const { RefCell::new(None) };
    /// Where the window was when it was last closed.
    static LAST_POSITION: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    static EDIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
}

struct Deck {
    hwnd: HWND,
    controller: HWND,
    studio: Studio,
    ui: Ui,
    /// Interactive area under the pointer.
    hot: Option<RectF>,
    tracking: bool,
    edit: Option<(HWND, Id)>,
    edit_font: FontHandle,
    picking_file: bool,
    files: (Sender<Picked>, Receiver<Picked>),
}

type Picked = (FilePurpose, Option<PathBuf>);

/// Runs `action` on the open window. Messages that arrive while it is busy get `None`.
fn with_deck<R>(action: impl FnOnce(&mut Deck) -> R) -> Option<R> {
    DECK.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(action))
}

pub struct ControlDeckWindow {
    hwnd: HWND,
}

fn monitor_info(monitor: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcWork
}

/// Work area and scale of the display at a point.
pub(super) fn display_at(point: POINT) -> (RECT, f32) {
    let (mut dpi, mut dpi_y) = (96, 96);
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        (monitor_info(monitor), dpi as f32 / 96.0)
    }
}

/// Pixels per logical unit: what the display asks for, or less if the window would not fit.
fn fitting_scale(work: RECT, wanted: f32) -> f32 {
    let (w, h) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
    let fit = (w / WIDTH).min(h / HEIGHT);
    wanted.min(fit).max(0.5)
}

fn size_px(scale: f32) -> (i32, i32) {
    (
        (WIDTH * scale).round() as i32,
        (HEIGHT * scale).round() as i32,
    )
}

impl ControlDeckWindow {
    pub fn open(controller: HWND, data: DeckData) -> Option<Self> {
        static REGISTER: Once = Once::new();
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            let class_name = w!("LogiFeatherControlDeckClass");
            REGISTER.call_once(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(deck_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                });
            });

            let last = LAST_POSITION.get();
            let mut anchor = POINT::default();
            match last {
                Some((x, y)) => (anchor.x, anchor.y) = (x + 40, y + 20),
                None => {
                    let _ = GetCursorPos(&mut anchor);
                }
            }
            let (work, wanted) = display_at(anchor);
            let scale = fitting_scale(work, wanted);
            let (w, h) = size_px(scale);
            let (x, y) = last.unwrap_or((
                (work.left + work.right - w) / 2,
                (work.top + work.bottom - h) / 2,
            ));
            let x = x.min(work.right - w).max(work.left);
            let y = y.min(work.bottom - h).max(work.top);

            let canvas = SoftwareCanvas::new(w, h, scale)?;
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name,
                w!("LogiFeather"),
                WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                None,
                None,
                hinstance,
                None,
            )
            .ok()?;
            set_frame(hwnd);

            let mut studio = Studio::new(data);
            studio.hwnd = hwnd.0 as isize;
            let mut deck = Deck {
                hwnd,
                controller,
                studio,
                ui: Ui::new(canvas),
                hot: None,
                tracking: false,
                edit: None,
                edit_font: edit_font(scale),
                picking_file: false,
                files: mpsc::channel(),
            };
            deck.act();
            DECK.set(Some(deck));
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            Some(Self { hwnd })
        }
    }

    pub fn bring_to_front(&self) {
        unsafe {
            let command = if IsIconic(self.hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(self.hwnd, command);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn sync_state(&mut self, data: DeckData) {
        with_deck(|deck| {
            deck.studio.set_data(data);
            deck.act();
        });
    }

    pub fn drain_events(&mut self) -> Vec<DeckEvent> {
        with_deck(|deck| std::mem::take(&mut deck.studio.outbox)).unwrap_or_default()
    }
}

impl Drop for ControlDeckWindow {
    fn drop(&mut self) {
        // The state goes first so that messages from closing the window find nothing.
        let deck = DECK.take();
        unsafe {
            let mut rect = RECT::default();
            if !IsIconic(self.hwnd).as_bool() && GetWindowRect(self.hwnd, &mut rect).is_ok() {
                LAST_POSITION.set(Some((rect.left, rect.top)));
            }
            let _ = DestroyWindow(self.hwnd);
        }
        drop(deck);
    }
}

/// Dark title area, rounded corners and a border in the color of the cards.
pub(super) unsafe fn set_frame(hwnd: HWND) {
    let dark: BOOL = true.into();
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const _ as *const c_void,
        std::mem::size_of_val(&dark) as u32,
    );
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &DWMWCP_ROUND as *const _ as *const c_void,
        std::mem::size_of_val(&DWMWCP_ROUND) as u32,
    );
    let border = COLOR_BORDER.to_colorref_u32();
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        &border as *const _ as *const c_void,
        std::mem::size_of_val(&border) as u32,
    );
}

fn edit_font(scale: f32) -> FontHandle {
    FontHandle::new("Segoe UI", 13.0, 400, scale)
}

fn pressed_modifiers() -> Vec<KeyMod> {
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } < 0;
    [
        (down(VK_CONTROL), KeyMod::Ctrl),
        (down(VK_SHIFT), KeyMod::Shift),
        (down(VK_MENU), KeyMod::Alt),
        (down(VK_LWIN) || down(VK_RWIN), KeyMod::Win),
    ]
    .into_iter()
    .filter_map(|(down, modifier)| down.then_some(modifier))
    .collect()
}

impl Deck {
    fn invalidate(&self, area: Option<RectF>) {
        let scale = self.ui.cv.scale;
        let rect = area.map(|r| RECT {
            left: (r.left * scale).floor() as i32 - 2,
            top: (r.top * scale).floor() as i32 - 2,
            right: (r.right * scale).ceil() as i32 + 2,
            bottom: (r.bottom * scale).ceil() as i32 + 2,
        });
        unsafe {
            let _ = InvalidateRect(self.hwnd, rect.as_ref().map(|r| r as *const RECT), false);
        }
    }

    /// Lets the widgets act on pending input, without drawing, and passes on what they ask for.
    fn act(&mut self) {
        self.ui.cv.begin(RECT::default());
        // One frame uses the input and later ones settle the layout that it changed.
        for round in 0..6 {
            let unsettled = self.studio.frame(&mut self.ui);
            if round > 0 && !unsettled && !self.ui.has_pick() {
                break;
            }
        }
        if let Some(request) = self.ui.edit.take() {
            self.open_edit(request);
        }
        for request in std::mem::take(&mut self.studio.requests) {
            self.handle_request(request);
        }
        if !self.studio.outbox.is_empty() {
            self.tell_controller(WM_DECK_INTERACTION);
        }
        self.invalidate(None);
    }

    fn tell_controller(&self, message: u32) {
        unsafe {
            let _ = PostMessageW(self.controller, message, WPARAM(0), LPARAM(0));
        }
    }

    fn handle_request(&mut self, request: Request) {
        match request {
            Request::Close => self.tell_controller(WM_DECK_REQUEST_CLOSE),
            Request::Minimize => unsafe {
                let _ = PostMessageW(
                    self.hwnd,
                    WM_SYSCOMMAND,
                    WPARAM(SC_MINIMIZE as usize),
                    LPARAM(0),
                );
            },
            Request::PickFile(kind, suggested, purpose) => {
                if std::mem::replace(&mut self.picking_file, true) {
                    return;
                }
                let sender = self.files.0.clone();
                let hwnd = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    let path = pick_file(kind, &suggested);
                    let _ = sender.send((purpose, path));
                    unsafe {
                        let window = HWND(hwnd as *mut _);
                        let _ = PostMessageW(window, WM_DECK_FILE, WPARAM(0), LPARAM(0));
                    }
                });
            }
        }
    }

    // --- Text box ------------------------------------------------------------------------

    fn open_edit(&mut self, request: EditRequest) {
        let scale = self.ui.cv.scale;
        // Centers one line of text in the field.
        let cy = request.rect.center().1;
        let px = |v: f32| (v * scale).round() as i32;
        let secret = if request.secret { ES_PASSWORD } else { 0 };
        unsafe {
            let Ok(edit) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                &HSTRING::from(request.text.as_str()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_AUTOHSCROLL | secret) as u32),
                px(request.rect.left),
                px(cy - 9.0),
                px(request.rect.width()),
                px(18.0),
                self.hwnd,
                None,
                None,
                None,
            ) else {
                return;
            };
            let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_wnd_proc as *const () as isize);
            EDIT_PROC.set(std::mem::transmute::<isize, WNDPROC>(old));
            let font = WPARAM(self.edit_font.0 .0 as usize);
            SendMessageW(edit, WM_SETFONT, font, LPARAM(0));
            SendMessageW(edit, EM_LIMITTEXT, WPARAM(MAX_TEXT), LPARAM(0));
            SendMessageW(edit, EM_SETMARGINS, WPARAM(BOTH_MARGINS), LPARAM(0));
            SendMessageW(edit, EM_SETSEL, WPARAM(0), LPARAM(-1));
            let _ = SetFocus(edit);
            self.edit = Some((edit, request.id));
        }
        self.ui.editing = Some(request.id);
    }

    /// Closes the text box and hands its text to the field.
    fn close_edit(&mut self, keep: bool) {
        let Some((edit, id)) = self.edit.take() else {
            return;
        };
        unsafe {
            if keep {
                let mut text = [0u16; MAX_TEXT + 1];
                let len = GetWindowTextW(edit, &mut text) as usize;
                let text = String::from_utf16_lossy(&text[..len]);
                self.ui.input.typed = Some((id, text));
            }
            let _ = SetFocus(self.hwnd);
            let _ = DestroyWindow(edit);
        }
        self.ui.editing = None;
        self.act();
    }

    // --- Pointer -------------------------------------------------------------------------

    fn logical(&self, lparam: LPARAM) -> (f32, f32) {
        let scale = self.ui.cv.scale;
        let x = (lparam.0 & 0xFFFF) as i16;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16;
        (f32::from(x) / scale, f32::from(y) / scale)
    }

    fn mouse_moved(&mut self, (x, y): (f32, f32)) {
        let old = std::mem::replace(&mut self.ui.mouse, (x, y));
        if self.ui.dragging() {
            return self.act();
        }
        if self.ui.glow {
            for (x, y) in [old, (x, y)] {
                let r = GLOW_RADIUS;
                self.invalidate(Some(RectF::xywh(x - r, y - r, 2.0 * r, 2.0 * r)));
            }
        }
        let hot = self.ui.hot_at(x, y);
        if hot != self.hot {
            // Hover effects can reach a little past the area itself.
            for area in [self.hot, hot].into_iter().flatten() {
                self.invalidate(Some(area.inset(-14.0, -14.0)));
            }
            self.hot = hot;
        }
    }

    fn mouse_down(&mut self, position: (f32, f32)) {
        self.close_edit(true);
        self.ui.mouse = position;
        self.ui.input.click = Some(position);
        self.act();
        if self.ui.dragging() {
            unsafe { SetCapture(self.hwnd) };
        }
    }

    fn mouse_up(&mut self, position: (f32, f32)) {
        if !self.ui.dragging() {
            return;
        }
        self.ui.mouse = position;
        self.ui.input.released = true;
        self.act();
        self.ui.end_drag();
        self.invalidate(None);
        unsafe {
            let _ = ReleaseCapture();
        }
    }

    fn scroll(&mut self, amount: f32) {
        self.close_edit(true);
        if self.ui.scroll_menu((-amount).round() as i32) {
            self.invalidate(None);
        } else if self.studio.scroll_by(amount * SCROLL_STEP) {
            self.act();
        }
    }

    // --- Keyboard ------------------------------------------------------------------------

    /// Returns whether the key was used.
    fn key_down(&mut self, vk: u16) -> bool {
        let key = VIRTUAL_KEY(vk);
        if self.studio.is_capturing() {
            if key == VK_ESCAPE {
                self.studio.escape();
            } else {
                self.studio.key_pressed(vk, pressed_modifiers());
            }
            self.act();
            return true;
        }
        let page = HEIGHT / SCROLL_STEP * 0.8;
        match key {
            VK_ESCAPE if self.ui.menu_open() => {
                self.ui.close_menu();
                self.invalidate(None);
            }
            VK_ESCAPE if self.studio.escape() => self.act(),
            VK_ESCAPE => self.tell_controller(WM_DECK_REQUEST_CLOSE),
            VK_UP => self.scroll(1.0),
            VK_DOWN => self.scroll(-1.0),
            VK_PRIOR => self.scroll(page),
            VK_NEXT => self.scroll(-page),
            VK_HOME => self.scroll(1000.0),
            VK_END => self.scroll(-1000.0),
            _ => return false,
        }
        true
    }

    // --- Window --------------------------------------------------------------------------

    fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            self.ui.cv.begin(ps.rcPaint);
            let unsettled = self.studio.frame(&mut self.ui);
            self.ui.cv.present(hdc);
            let _ = EndPaint(self.hwnd, &ps);
            if unsettled {
                self.act();
            }
        }
    }

    fn rescale(&mut self, scale: f32) {
        let (w, h) = size_px(scale);
        self.ui.cv.ensure_size(w, h, scale);
        self.ui.load_fonts();
        self.edit_font = edit_font(scale);
        self.act();
    }

    /// Whether the window can be dragged at a point.
    fn is_caption(&self, (x, y): (f32, f32)) -> bool {
        y < HEADER_H && !self.ui.menu_open() && self.ui.hot_at(x, y).is_none()
    }
}

unsafe extern "system" fn deck_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, COLORREF(COLOR_TEXT_PRIMARY.to_colorref_u32()));
            SetBkColor(hdc, COLORREF(COLOR_BG.to_colorref_u32()));
            return LRESULT(GetStockObject(BLACK_BRUSH).0 as isize);
        }
        // Without this Windows beeps for every Alt shortcut.
        WM_SYSCHAR => return LRESULT(0),
        WM_CLOSE => with_deck(|deck| deck.tell_controller(WM_DECK_REQUEST_CLOSE)),
        WM_PAINT => with_deck(Deck::paint),
        WM_NCHITTEST => {
            let mut point = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut point);
            let caption = with_deck(|deck| {
                let scale = deck.ui.cv.scale;
                deck.is_caption((point.x as f32 / scale, point.y as f32 / scale))
            });
            let area = if caption == Some(true) {
                HTCAPTION
            } else {
                HTCLIENT
            };
            return LRESULT(area as isize);
        }
        WM_SETCURSOR if wparam.0 == hwnd.0 as usize => {
            let mut point = POINT::default();
            let _ = GetCursorPos(&mut point);
            let _ = ScreenToClient(hwnd, &mut point);
            let over_control = with_deck(|deck| {
                let scale = deck.ui.cv.scale;
                let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
                deck.ui.dragging() || deck.ui.hot_at(x, y).is_some()
            });
            let cursor = if over_control == Some(true) {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(None, cursor).unwrap_or_default());
            return LRESULT(1);
        }
        WM_MOUSEMOVE => with_deck(|deck| {
            if !std::mem::replace(&mut deck.tracking, true) {
                let mut request = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut request);
            }
            let position = deck.logical(lparam);
            deck.mouse_moved(position);
        }),
        MOUSE_LEAVE => with_deck(|deck| {
            deck.tracking = false;
            if !deck.ui.dragging() {
                deck.mouse_moved((-999.0, -999.0));
            }
        }),
        WM_LBUTTONDOWN => with_deck(|deck| {
            let position = deck.logical(lparam);
            deck.mouse_down(position);
        }),
        WM_LBUTTONUP => with_deck(|deck| {
            let position = deck.logical(lparam);
            deck.mouse_up(position);
        }),
        WM_CAPTURECHANGED => with_deck(|deck| {
            // Something else took the pointer, so the drag ends without a result.
            deck.ui.end_drag();
            deck.act();
        }),
        WM_MOUSEWHEEL => with_deck(|deck| {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            deck.scroll(f32::from(delta) / 120.0);
        }),
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            match with_deck(|deck| deck.key_down(wparam.0 as u16)) {
                Some(true) => return LRESULT(0),
                _ => None,
            }
        }
        WM_DECK_EDITED => with_deck(|deck| {
            // A text box that was already replaced can still report that it lost the focus.
            if deck.edit.is_some_and(|(edit, _)| edit.0 as isize == lparam.0) {
                deck.close_edit(wparam.0 != 0);
            }
        }),
        WM_DECK_RECORDED => with_deck(|deck| {
            deck.studio.stop_recording();
            deck.act();
        }),
        WM_DECK_FILE => with_deck(|deck| {
            while let Ok((purpose, path)) = deck.files.1.try_recv() {
                deck.picking_file = false;
                if let Some(path) = path {
                    deck.studio.file_picked(purpose, path);
                }
            }
            deck.act();
        }),
        WM_DPICHANGED => {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let wanted = (wparam.0 & 0xFFFF) as f32 / 96.0;
            let scale = fitting_scale(monitor_info(monitor), wanted);
            with_deck(|deck| {
                deck.close_edit(true);
                deck.rescale(scale);
            });
            // Moving the window sends messages of its own, so the state must be free again.
            let (w, h) = size_px(scale);
            let target = &*(lparam.0 as *const RECT);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, None, target.left, target.top, w, h, flags);
            Some(())
        }
        _ => None,
    };
    match handled {
        Some(()) => LRESULT(0),
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Reports Enter, Escape and the loss of focus to the window behind the text box.
unsafe extern "system" fn edit_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let finish = |keep: bool| {
        if let Ok(parent) = GetParent(hwnd) {
            let keep = WPARAM(keep.into());
            let _ = PostMessageW(parent, WM_DECK_EDITED, keep, LPARAM(hwnd.0 as isize));
        }
    };
    match msg {
        WM_KEYDOWN => match VIRTUAL_KEY(wparam.0 as u16) {
            VK_RETURN | VK_TAB => {
                finish(true);
                return LRESULT(0);
            }
            VK_ESCAPE => {
                finish(false);
                return LRESULT(0);
            }
            _ => {}
        },
        // The characters of those keys would only make it beep.
        WM_CHAR if matches!(wparam.0, 0x09 | 0x0D | 0x1B) => return LRESULT(0),
        WM_KILLFOCUS => finish(true),
        _ => {}
    }
    CallWindowProcW(EDIT_PROC.get(), hwnd, msg, wparam, lparam)
}
