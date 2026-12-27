//! Floating window with the answer to an AI request.
//!
//! It never takes the focus. The program in front keeps it, so that is where "Paste Into App"
//! puts the text. Only one popup is open at a time.

use std::cell::{Cell, RefCell};
use std::sync::Once;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY,
    VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::canvas::{FontHandle, SoftwareCanvas, TextAlign::*};
use super::theme::*;
use super::widgets::{icon, Style, Ui, F};
use super::window::{display_at, set_frame, MOUSE_LEAVE};
use crate::remap::{copy_text, press_paste};

const WIDTH: f32 = 460.0;
const HEIGHT: f32 = 340.0;
const BAR: f32 = 54.0;
const FOOT: f32 = 54.0;
const VIEW: RectF = RectF::new(0.0, BAR, WIDTH, HEIGHT - FOOT);
const MARGIN: f32 = 18.0;
const SCROLL_STEP: f32 = 54.0;
const COPIED_TIMER: usize = 1;
const COPIED_MS: u32 = 1400;

/// Opens (or replaces) the floating AI response window near the pointer.
///
/// The window belongs to the calling thread, which has to run a message loop.
pub fn show_ai_popup(title: String, provider: String, text: String) {
    close();
    unsafe {
        let _ = open(title, provider, text);
    }
}

// --- Text ----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Text,
    Heading,
    /// A line of a list. The number is how deep it is.
    Item(u8),
    Code,
}

#[derive(Debug)]
struct Block {
    look: Look,
    text: String,
    /// Known once it has been laid out. Off-screen blocks are then skipped.
    height: Option<f32>,
}

/// Takes the marks for bold text and code out of a line, but not out of the code itself.
fn without_marks(line: &str) -> String {
    let parts: Vec<_> = line.split('`').collect();
    if parts.len() % 2 == 0 {
        return line.to_owned();
    }
    let plain = |(i, part): (usize, &&str)| {
        if i % 2 == 0 {
            part.replace("**", "")
        } else {
            (*part).to_owned()
        }
    };
    parts.iter().enumerate().map(plain).collect()
}

/// Splits an answer into headings, lists, code and paragraphs.
fn blocks(text: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let mut add = |look, text| {
            blocks.push(Block {
                look,
                text,
                height: None,
            });
        };
        if trimmed.starts_with("```") {
            in_code = !in_code;
            if in_code {
                add(Look::Code, String::new());
            }
            continue;
        }
        if in_code {
            let code = &mut blocks.last_mut().unwrap().text;
            if !code.is_empty() {
                code.push('\n');
            }
            code.push_str(&line.replace('\t', "    "));
            continue;
        }
        let heading = trimmed.trim_start_matches('#');
        let hashes = trimmed.len() - heading.len();
        let item = ["- ", "* ", "+ ", "\u{2022} "];
        let item = item.iter().find_map(|mark| trimmed.strip_prefix(mark));
        if (1..=6).contains(&hashes) && heading.starts_with(' ') {
            add(Look::Heading, without_marks(heading.trim()));
        } else if let Some(item) = item {
            let depth = (line.len() - trimmed.len()) / 2;
            add(Look::Item(depth.min(4) as u8), without_marks(item));
        } else {
            add(Look::Text, without_marks(line.trim_end()));
        }
    }
    blocks.retain(|block| block.look != Look::Code || !block.text.is_empty());
    blocks
}

// --- Contents ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    Copy,
    Paste,
    Close,
}

struct Popup {
    ui: Ui,
    text_font: FontHandle,
    bold_font: FontHandle,
    code_font: FontHandle,
    title: String,
    provider: String,
    text: String,
    blocks: Vec<Block>,
    scroll: f32,
    max_scroll: f32,
    copied: bool,
}

impl Popup {
    fn new(cv: SoftwareCanvas, title: String, provider: String, text: String) -> Self {
        let scale = cv.scale;
        let font = |family, size, weight| FontHandle::new(family, size, weight, scale);
        // The clipboard ends a text at the first zero.
        let text = text.replace('\0', "");
        Self {
            text_font: font("Segoe UI", 13.5, 400),
            bold_font: font("Segoe UI", 14.5, 700),
            code_font: font("Consolas", 12.5, 400),
            ui: Ui::new(cv),
            title,
            provider,
            blocks: blocks(text.trim()),
            text,
            scroll: 0.0,
            max_scroll: 0.0,
            copied: false,
        }
    }

    /// Lets the buttons act on a click, without drawing.
    fn act(&mut self) -> Option<Press> {
        self.ui.cv.begin(RECT::default());
        self.frame()
    }

    fn frame(&mut self) -> Option<Press> {
        self.ui.begin();
        self.ui.cv.clear(COLOR_SURFACE);
        self.answer();
        self.ui.set_clip(self.ui.window());
        let closed = self.bar();
        let pressed = self.foot();
        self.ui.finish();
        closed.or(pressed)
    }

    fn answer(&mut self) {
        let ui = &mut self.ui;
        ui.set_clip(VIEW);
        let mut y = VIEW.top + 14.0 - self.scroll;
        for block in &mut self.blocks {
            let shown = |h: f32| y + h >= VIEW.top && y <= VIEW.bottom;
            if let Some(h) = block.height.filter(|h| !shown(*h)) {
                y += h;
                continue;
            }
            let (left, w) = (MARGIN, WIDTH - 2.0 * MARGIN);
            let place = |indent: f32, top: f32| RectF::xywh(left + indent, y + top, w - indent, 10.0);
            let (text, cv) = (&block.text, &mut ui.cv);
            let height = match block.look {
                Look::Text if text.is_empty() => 8.0,
                Look::Text => {
                    let area = place(0.0, 0.0);
                    cv.draw_paragraph(text, &self.text_font, area, COLOR_TEXT_PRIMARY) + 4.0
                }
                Look::Heading => {
                    let area = place(0.0, 6.0);
                    cv.draw_paragraph(text, &self.bold_font, area, COLOR_TEXT_PRIMARY) + 11.0
                }
                Look::Item(depth) => {
                    let indent = f32::from(depth) * 14.0;
                    cv.fill_circle(left + indent + 4.0, y + 10.0, 2.2, COLOR_ACCENT_TEXT);
                    let area = place(indent + 16.0, 0.0);
                    cv.draw_paragraph(text, &self.text_font, area, COLOR_TEXT_PRIMARY) + 4.0
                }
                Look::Code => {
                    let h = block.height.unwrap_or(0.0) - 8.0;
                    let back = RectF::xywh(left, y + 2.0, w, h);
                    cv.fill_rounded_rect(back, 9.0, COLOR_BG);
                    cv.stroke_rounded_rect(back, 9.0, 1.0, COLOR_BORDER);
                    let area = RectF {
                        right: left + w - 12.0,
                        ..place(12.0, 10.0)
                    };
                    cv.draw_paragraph(text, &self.code_font, area, COLOR_TEXT_PRIMARY) + 24.0
                }
            };
            block.height = Some(height);
            y += height;
        }
        let whole = y + self.scroll + 10.0 - VIEW.top;
        self.max_scroll = (whole - VIEW.height()).max(0.0);
        self.scroll = self.scroll.min(self.max_scroll);
        if self.max_scroll > 0.0 {
            let track = VIEW.height() - 12.0;
            let thumb = (track * VIEW.height() / whole).max(24.0);
            let top = VIEW.top + 6.0 + (track - thumb) * self.scroll / self.max_scroll;
            let bar = RectF::xywh(WIDTH - 8.0, top, 3.0, thumb);
            ui.cv.fill_rounded_rect(bar, 1.5, COLOR_TEXT_TERTIARY);
        }
    }

    fn bar(&mut self) -> Option<Press> {
        let ui = &mut self.ui;
        let bar = RectF::new(0.0, 0.0, WIDTH, BAR);
        ui.cv.fill_rounded_rect(bar, 0.0, COLOR_SURFACE_RAISED);
        ui.cv.draw_line(0.0, BAR, WIDTH, BAR, 1.0, COLOR_BORDER);
        let mark = RectF::xywh(MARGIN, 14.0, 34.0, 26.0);
        ui.cv.fill_rounded_rect(mark, 9.0, COLOR_ACCENT);
        ui.text(mark, "AI", F::Heading, COLOR_TEXT_PRIMARY, Center);
        let line = |top: f32, h: f32| RectF::new(mark.right + 12.0, top, WIDTH - 54.0, top + h);
        let title = if self.title.is_empty() {
            "AI Assistant"
        } else {
            &self.title
        };
        ui.text(line(7.0, 21.0), title, F::Heading, COLOR_TEXT_PRIMARY, Left);
        ui.text(line(28.0, 18.0), &self.provider, F::Small, COLOR_ACCENT_TEXT, Left);
        let close = RectF::xywh(WIDTH - 44.0, 12.0, 30.0, 30.0);
        let closed = ui.icon_button(close, icon::CLOSE, Style::Quiet);
        closed.then_some(Press::Close)
    }

    fn foot(&mut self) -> Option<Press> {
        let ui = &mut self.ui;
        let foot = RectF::new(0.0, HEIGHT - FOOT, WIDTH, HEIGHT);
        ui.cv.fill_rounded_rect(foot, 0.0, COLOR_SURFACE_RAISED);
        let line = foot.top;
        ui.cv.draw_line(0.0, line, WIDTH, line, 1.0, COLOR_BORDER);
        let copy = if self.copied { "Copied!" } else { "Copy" };
        let buttons = [
            (Press::Copy, copy, MARGIN, 92.0, Style::Normal),
            (Press::Close, "Close", WIDTH - 236.0, 80.0, Style::Quiet),
            (Press::Paste, "Paste Into App", WIDTH - 148.0, 130.0, Style::Primary),
        ];
        let mut pressed = None;
        for (press, label, x, w, style) in buttons {
            if ui.button(RectF::xywh(x, foot.top + 11.0, w, 32.0), label, style) {
                pressed = Some(press);
            }
        }
        pressed
    }
}

// --- Window --------------------------------------------------------------------------------

struct Shown {
    hwnd: HWND,
    popup: Popup,
    hook: Option<HHOOK>,
    tracking: bool,
    /// Where the window was grabbed to move it, in pixels from its corner.
    grabbed: Option<POINT>,
}

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    /// The window for the keyboard hook, which can run at any time.
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    /// The user has gone on typing in another program, so Escape is meant for that.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn with_shown<R>(action: impl FnOnce(&mut Shown) -> R) -> Option<R> {
    SHOWN.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(action))
}

fn close() {
    WINDOW.set(HWND::default());
    if let Some(shown) = SHOWN.take() {
        unsafe {
            if let Some(hook) = shown.hook {
                let _ = UnhookWindowsHookEx(hook);
            }
            let _ = DestroyWindow(shown.hwnd);
        }
    }
}

unsafe fn open(title: String, provider: String, text: String) -> Option<()> {
    static REGISTER: Once = Once::new();
    let hinstance = GetModuleHandleW(None).ok()?;
    let class_name = w!("LogiFeatherAiPopupClass");
    REGISTER.call_once(|| {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        });
    });
    let mut pointer = POINT::default();
    let _ = GetCursorPos(&mut pointer);
    let (work, scale) = display_at(pointer);
    let px = |v: f32| (v * scale).round() as i32;
    let (w, h) = (px(WIDTH), px(HEIGHT));
    // The pointer ends up on the title, so the wheel and Escape work right away.
    let x = (pointer.x - px(120.0)).min(work.right - w).max(work.left);
    let y = (pointer.y - px(BAR * 0.5)).min(work.bottom - h).max(work.top);
    let cv = SoftwareCanvas::new(w, h, scale)?;
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class_name,
        w!("LogiFeather AI"),
        WS_POPUP,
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
    let mut popup = Popup::new(cv, title, provider, text);
    popup.act();
    SHOWN.set(Some(Shown {
        hwnd,
        popup,
        hook: SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), hinstance, 0).ok(),
        tracking: false,
        grabbed: None,
    }));
    BUSY.set(false);
    WINDOW.set(hwnd);
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    Some(())
}

impl Shown {
    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn point_at(&mut self, (x, y): (f32, f32)) {
        self.popup.ui.mouse = (x, y);
        self.redraw();
    }

    fn logical(&self, (x, y): (i32, i32)) -> (f32, f32) {
        let scale = self.popup.ui.cv.scale;
        (x as f32 / scale, y as f32 / scale)
    }

    fn mouse_down(&mut self, at: (i32, i32)) -> Option<Press> {
        let (x, y) = self.logical(at);
        self.popup.ui.mouse = (x, y);
        if y < BAR && self.popup.ui.hot_at(x, y).is_none() {
            self.grabbed = Some(POINT { x: at.0, y: at.1 });
            unsafe { SetCapture(self.hwnd) };
            return None;
        }
        self.popup.ui.input.click = Some((x, y));
        let pressed = self.popup.act();
        self.redraw();
        pressed
    }
}

/// Carries out a click. Runs without the state in use, because it can close the window.
fn finish(press: Press) {
    let text = with_shown(|shown| shown.popup.text.clone()).unwrap_or_default();
    match press {
        Press::Close => close(),
        Press::Copy => {
            let copied = copy_text(&text);
            with_shown(|shown| {
                shown.popup.copied = copied;
                shown.redraw();
                unsafe { SetTimer(shown.hwnd, COPIED_TIMER, COPIED_MS, None) };
            });
        }
        Press::Paste => {
            close();
            if copy_text(&text) {
                press_paste();
            }
        }
    }
}

unsafe extern "system" fn popup_wnd_proc(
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
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => with_shown(|shown| {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let ui = &mut shown.popup.ui;
            ui.cv.begin(ps.rcPaint);
            shown.popup.frame();
            shown.popup.ui.cv.present(hdc);
            let _ = EndPaint(hwnd, &ps);
        }),
        WM_SETCURSOR => {
            let (x, y) = with_shown(|shown| shown.popup.ui.mouse).unwrap_or_default();
            let on_button = with_shown(|shown| shown.popup.ui.hot_at(x, y).is_some());
            let cursor = if on_button == Some(true) {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(None, cursor).unwrap_or_default());
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            let grabbed = with_shown(|shown| {
                if !std::mem::replace(&mut shown.tracking, true) {
                    let mut request = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut request);
                }
                let position = shown.logical(point);
                shown.point_at(position);
                shown.grabbed
            });
            if let Some(Some(grabbed)) = grabbed {
                let mut pointer = POINT::default();
                let _ = GetCursorPos(&mut pointer);
                let (x, y) = (pointer.x - grabbed.x, pointer.y - grabbed.y);
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, flags);
            }
            Some(())
        }
        MOUSE_LEAVE => with_shown(|shown| {
            shown.tracking = false;
            shown.point_at((-999.0, -999.0));
        }),
        WM_LBUTTONDOWN => {
            if let Some(press) = with_shown(|shown| shown.mouse_down(point)).flatten() {
                finish(press);
            }
            Some(())
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            with_shown(|shown| shown.grabbed = None)
        }
        WM_CAPTURECHANGED => with_shown(|shown| shown.grabbed = None),
        WM_MOUSEWHEEL => with_shown(|shown| {
            let delta = f32::from(((wparam.0 >> 16) & 0xFFFF) as i16) / 120.0;
            let popup = &mut shown.popup;
            popup.scroll = (popup.scroll - delta * SCROLL_STEP).clamp(0.0, popup.max_scroll);
            shown.redraw();
        }),
        WM_TIMER => with_shown(|shown| {
            let _ = KillTimer(hwnd, COPIED_TIMER);
            shown.popup.copied = false;
            shown.redraw();
        }),
        WM_CLOSE => {
            close();
            Some(())
        }
        _ => None,
    };
    match handled {
        Some(()) => LRESULT(0),
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Escape closes the popup while the pointer is on it, or until the user types elsewhere.
unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hwnd = WINDOW.get();
    if code == HC_ACTION as i32 && wparam.0 as u32 == WM_KEYDOWN && !hwnd.is_invalid() {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let (mut pointer, mut area) = (POINT::default(), RECT::default());
        let _ = GetCursorPos(&mut pointer);
        let _ = GetWindowRect(hwnd, &mut area);
        let is_over = (area.left..area.right).contains(&pointer.x)
            && (area.top..area.bottom).contains(&pointer.y);
        if VIRTUAL_KEY(info.vkCode as u16) != VK_ESCAPE {
            if !is_over && !info.flags.contains(LLKHF_INJECTED) {
                BUSY.set(true);
            }
        } else if is_over || !BUSY.get() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = "\
## What the code does

It **adds** two numbers with `a ** b` and *returns* the result:

```rust
fn add(a: i32, b: i32) -> i32 {
\ta + b
}
```

- The first item is long enough that it has to go on in the next line of the popup
  - A smaller one
* Another item

1. Numbers stay as they are
https://example.com/a/very/long/address/that/has/no/spaces/at/all/and/still/has/to/fit/in/the/popup
The end.";

    fn popup(text: &str) -> Popup {
        let scale = 1.25;
        let px = |v: f32| (v * scale) as i32;
        let cv = SoftwareCanvas::new(px(WIDTH), px(HEIGHT), scale).unwrap();
        let (title, provider) = ("AI: Explain Code", "Ollama (Local) \u{b7} llama3.2");
        let mut popup = Popup::new(cv, title.into(), provider.into(), text.into());
        popup.act();
        popup
    }

    fn draw(popup: &mut Popup, name: &str) {
        let all = popup.ui.cv.full_rect();
        popup.ui.cv.begin(all);
        assert_eq!(popup.frame(), None);
        popup.ui.cv.save_snapshot(name);
    }

    #[test]
    fn answers_are_split_into_blocks() {
        let blocks = blocks(ANSWER);
        let looks: Vec<_> = blocks.iter().map(|b| b.look).collect();
        use Look::*;
        let expected = [
            Heading, Text, Text, Text, Code, Text, Item(0), Item(1), Item(0), Text, Text, Text,
            Text,
        ];
        assert_eq!(looks, expected);
        assert_eq!(blocks[0].text, "What the code does");
        assert_eq!(blocks[2].text, "It adds two numbers with a ** b and *returns* the result:");
        assert_eq!(blocks[4].text, "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}");
        assert_eq!(blocks[7].text, "A smaller one");

        // Things that only look like marks, and an answer that ends inside of code.
        let odd = super::blocks("#hashtag\n-5 degrees\nan odd ` mark **\n```\nlast");
        let texts: Vec<_> = odd.iter().map(|b| &*b.text).collect();
        assert_eq!(texts, ["#hashtag", "-5 degrees", "an odd ` mark **", "last"]);
        assert!(super::blocks("").is_empty());
    }

    #[test]
    fn long_answers_scroll() {
        let mut short = popup("Fine.\0");
        assert_eq!((short.max_scroll, &*short.text), (0.0, "Fine."));
        draw(&mut short, "Popup-short");

        let mut long = popup(ANSWER);
        assert!(long.max_scroll > 50.0);
        draw(&mut long, "Popup-start");
        let whole = long.max_scroll;
        long.scroll = 9999.0;
        long.act();
        assert!((long.max_scroll - whole).abs() < 0.1);
        assert_eq!(long.scroll, long.max_scroll);
        draw(&mut long, "Popup-end");
    }

    /// Shows the popup for a moment: `cargo test real_ -- --ignored`
    #[test]
    #[ignore]
    fn real_popup() {
        let pump = |ms| unsafe {
            let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
            let mut msg = MSG::default();
            while std::time::Instant::now() < end {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let in_front = unsafe { GetForegroundWindow() };
        show_ai_popup("First".into(), String::new(), "One".into());
        pump(100);
        let first = WINDOW.get();
        show_ai_popup("Second".into(), "Test".into(), ANSWER.into());
        pump(100);
        let second = WINDOW.get();
        unsafe {
            assert!(!IsWindow(first).as_bool() && IsWindowVisible(second).as_bool());
            let _ = PostMessageW(second, WM_MOUSEWHEEL, WPARAM((-120i32 as usize) << 16), LPARAM(0));
        }
        pump(100);
        assert_eq!(with_shown(|shown| shown.popup.scroll), Some(SCROLL_STEP));
        assert!(in_front == unsafe { GetForegroundWindow() }, "the focus stays where it was");
        // The button in the corner.
        let scale = with_shown(|shown| shown.popup.ui.cv.scale).unwrap();
        let (x, y) = (((WIDTH - 30.0) * scale) as isize, (27.0 * scale) as isize);
        let _ = unsafe { PostMessageW(second, WM_LBUTTONDOWN, WPARAM(0), LPARAM(y << 16 | x)) };
        pump(100);
        assert!(!unsafe { IsWindow(second) }.as_bool() && with_shown(|_| ()).is_none());
    }

    #[test]
    fn every_button_reports_its_click() {
        let mut popup = popup(ANSWER);
        let presses: Vec<_> = popup
            .ui
            .hot_areas()
            .into_iter()
            .map(|area| {
                popup.ui.input.click = Some(area.center());
                popup.act()
            })
            .collect();
        let expected = [Press::Close, Press::Copy, Press::Close, Press::Paste].map(Some);
        assert_eq!(presses, expected);
        popup.ui.input.click = Some((200.0, 180.0));
        assert_eq!(popup.act(), None);
    }
}
