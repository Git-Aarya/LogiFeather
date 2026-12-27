//! Pictures of the screen for AI requests: a display, a window, or what the user marks.
//!
//! A picture comes as PNG for APIs and as a device-independent bitmap for the clipboard. The
//! overlay for marking shows the screen as it was when it opened and never takes the focus, so
//! the program in front stays in front.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, UpdateWindow,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetCapture, VIRTUAL_KEY, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::canvas::{FontHandle, SoftwareCanvas, TextAlign};
use super::theme::*;
use super::window::display_at;
use crate::types::AiScreenshotMode;

#[derive(Debug, Clone)]
pub struct CapturedImage {
    /// Size of the area on the screen. The PNG is smaller if the area is very large.
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
    /// `BITMAPINFOHEADER` and pixels, as the clipboard format `CF_DIB` wants them.
    pub dib_bytes: Vec<u8>,
}

/// Smallest side of an area, so that a plain click marks nothing.
const MIN_SIDE: i32 = 8;

/// Captures a screenshot according to `mode`. Returns `Ok(None)` when `mode == None` or when the
/// user cancels an interactive region/window selection with Escape or right-click.
///
/// The interactive modes block until the user is done, so call this from a worker thread.
pub fn capture_screenshot(mode: AiScreenshotMode) -> Result<Option<CapturedImage>, String> {
    let area = match mode {
        AiScreenshotMode::None => return Ok(None),
        AiScreenshotMode::FullScreen => display_bounds(pointer()),
        AiScreenshotMode::ActiveWindow => {
            active_window().unwrap_or_else(|| display_bounds(pointer()))
        }
        AiScreenshotMode::SelectRegion => return mark(false),
        AiScreenshotMode::SelectWindow => return mark(true),
    };
    let mut screen = copy_of_screen(area)?;
    let all = screen.full_rect();
    Ok(Some(picture(&mut screen, all)))
}

// --- Areas of the screen -------------------------------------------------------------------

fn width(r: &RECT) -> i32 {
    r.right - r.left
}

fn height(r: &RECT) -> i32 {
    r.bottom - r.top
}

fn contains(r: &RECT, p: POINT) -> bool {
    (r.left..r.right).contains(&p.x) && (r.top..r.bottom).contains(&p.y)
}

fn overlap(a: &RECT, b: &RECT) -> RECT {
    let (left, top) = (a.left.max(b.left), a.top.max(b.top));
    RECT {
        left,
        top,
        right: a.right.min(b.right).max(left),
        bottom: a.bottom.min(b.bottom).max(top),
    }
}

fn moved(r: &RECT, dx: i32, dy: i32) -> RECT {
    RECT {
        left: r.left + dx,
        top: r.top + dy,
        right: r.right + dx,
        bottom: r.bottom + dy,
    }
}

fn pointer() -> POINT {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    point
}

/// The whole display at a point, with the taskbar.
fn display_bounds(point: POINT) -> RECT {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcMonitor
}

/// All displays together.
fn desktop() -> RECT {
    let metric = |index| unsafe { GetSystemMetrics(index) };
    let (left, top) = (metric(SM_XVIRTUALSCREEN), metric(SM_YVIRTUALSCREEN));
    RECT {
        left,
        top,
        right: left + metric(SM_CXVIRTUALSCREEN),
        bottom: top + metric(SM_CYVIRTUALSCREEN),
    }
}

/// What a window shows of itself, without its shadow. `None` if it is not on the screen.
fn window_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let size = std::mem::size_of::<RECT>() as u32;
        let target = &mut rect as *mut _ as *mut c_void;
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, target, size).is_err() {
            GetWindowRect(hwnd, &mut rect).ok()?;
        }
    }
    let visible = overlap(&rect, &desktop());
    (width(&visible) >= MIN_SIDE && height(&visible) >= MIN_SIDE).then_some(visible)
}

/// The window in front, unless that is only the desktop.
fn active_window() -> Option<RECT> {
    let hwnd = unsafe { GetForegroundWindow() };
    let is_desktop = hwnd == unsafe { GetShellWindow() };
    window_bounds(hwnd).filter(|_| !is_desktop)
}

struct Shown {
    area: RECT,
    title: String,
}

/// Windows that the user can point at, topmost first.
fn shown_windows() -> Vec<Shown> {
    unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = &mut *(list.0 as *mut Vec<Shown>);
        // Windows of other virtual desktops and sleeping apps are cloaked.
        let mut cloaked = 0u32;
        let size = std::mem::size_of::<u32>() as u32;
        let target = &mut cloaked as *mut _ as *mut c_void;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, target, size);
        let is_tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        let mut title = [0u16; 160];
        let len = GetWindowTextW(hwnd, &mut title) as usize;
        if cloaked == 0 && !is_tool && len > 0 && hwnd != GetShellWindow() {
            if let Some(area) = window_bounds(hwnd) {
                let title = String::from_utf16_lossy(&title[..len]);
                list.push(Shown { area, title });
            }
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

fn copy_of_screen(area: RECT) -> Result<SoftwareCanvas, String> {
    let failed = || "The screen could not be captured".to_owned();
    if width(&area) < 1 || height(&area) < 1 {
        return Err(failed());
    }
    // A window of ours that has just closed is gone after the next picture of the desktop.
    let _ = unsafe { DwmFlush() };
    let mut cv = SoftwareCanvas::new(width(&area), height(&area), 1.0).ok_or_else(failed)?;
    let copied = cv.copy_screen(area.left, area.top);
    copied.then_some(cv).ok_or_else(failed)
}

// --- Pictures ------------------------------------------------------------------------------

/// Part of a picture with one number of the form `0xRRGGBB` per pixel.
struct Pixels<'a> {
    data: &'a [u32],
    stride: usize,
    width: usize,
    height: usize,
}

/// APIs take about 5 MB of text per picture, which is a third more than the file itself.
const MAX_PNG: usize = 3 << 20;
/// Models scale larger pictures down anyway.
const MAX_SIDE: usize = 3500;

fn picture(cv: &mut SoftwareCanvas, area: RECT) -> CapturedImage {
    let stride = cv.width_px as usize;
    let first = area.top as usize * stride + area.left as usize;
    let pixels = Pixels {
        data: &cv.pixels()[first..],
        stride,
        width: width(&area) as usize,
        height: height(&area) as usize,
    };
    CapturedImage {
        width: pixels.width as u32,
        height: pixels.height as u32,
        png_bytes: small_png(&pixels),
        dib_bytes: dib(&pixels),
    }
}

/// 24-bit bitmap from the bottom row to the top one, which every program can paste.
fn dib(pixels: &Pixels) -> Vec<u8> {
    let row_len = (pixels.width * 3).next_multiple_of(4);
    let size = row_len * pixels.height;
    let mut out = Vec::with_capacity(40 + size);
    let planes_and_bits = 1 | 24 << 16;
    let (w, h) = (pixels.width as u32, pixels.height as u32);
    for value in [40, w, h, planes_and_bits, 0, size as u32, 0, 0, 0, 0] {
        out.extend(value.to_le_bytes());
    }
    for row in (0..pixels.height).rev() {
        for pixel in pixels.row(row) {
            let [b, g, r, _] = pixel.to_le_bytes();
            out.extend([b, g, r]);
        }
        out.resize(40 + (pixels.height - row) * row_len, 0);
    }
    out
}

impl Pixels<'_> {
    fn row(&self, y: usize) -> &[u32] {
        &self.data[y * self.stride..][..self.width]
    }

    /// Averages every four pixels.
    fn halved(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity((self.width / 2) * (self.height / 2));
        for y in 0..self.height / 2 {
            let rows = [self.row(2 * y), self.row(2 * y + 1)];
            for x in 0..self.width / 2 {
                let four = rows.iter().flat_map(|row| &row[2 * x..2 * x + 2]);
                let channel = |shift: u32| {
                    let sum: u32 = four.clone().map(|p| p >> shift & 0xFF).sum();
                    ((sum + 2) / 4) << shift
                };
                out.push(channel(16) | channel(8) | channel(0));
            }
        }
        out
    }
}

fn small_png(pixels: &Pixels) -> Vec<u8> {
    let (width, height) = (pixels.width, pixels.height);
    let can_halve = width >= 64 && height >= 64;
    if !can_halve || width.max(height) <= MAX_SIDE {
        let file = png(pixels);
        if !can_halve || file.len() <= MAX_PNG {
            return file;
        }
    }
    let half = pixels.halved();
    small_png(&Pixels {
        data: &half,
        stride: width / 2,
        width: width / 2,
        height: height / 2,
    })
}

fn png(pixels: &Pixels) -> Vec<u8> {
    let row_len = 1 + pixels.width * 3;
    let mut rows = Vec::with_capacity(row_len * pixels.height);
    for y in 0..pixels.height {
        rows.push(0); // Rows are stored without a filter.
        for pixel in pixels.row(y) {
            let [b, g, r, _] = pixel.to_le_bytes();
            rows.extend([r, g, b]);
        }
    }
    let mut header = Vec::new();
    header.extend((pixels.width as u32).to_be_bytes());
    header.extend((pixels.height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8 bits per channel, RGB.
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &compress(&rows, row_len));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(name);
    out.extend(data);
    let sum = crc32(&out[start..]);
    out.extend(sum.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut value = i as u32;
            let mut bit = 0;
            while bit < 8 {
                value = (value >> 1) ^ (0xEDB8_8320 * (value & 1));
                bit += 1;
            }
            table[i] = value;
            i += 1;
        }
        table
    };
    let step = |sum: u32, byte: &u8| sum >> 8 ^ TABLE[((sum ^ u32::from(*byte)) & 0xFF) as usize];
    !data.iter().fold(!0, step)
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // As many bytes as the sums can take before they overflow.
    for part in data.chunks(5552) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    b << 16 | a
}

/// Bits of a DEFLATE stream with the fixed Huffman codes of RFC 1951.
struct Deflate {
    out: Vec<u8>,
    held: u32,
    count: u32,
}

impl Deflate {
    fn bits(&mut self, value: u32, len: u32) {
        self.held |= value << self.count;
        self.count += len;
        while self.count >= 8 {
            self.out.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }

    /// Huffman codes start with their highest bit.
    fn code(&mut self, code: u32, len: u32) {
        self.bits(code.reverse_bits() >> (32 - len), len);
    }

    fn symbol(&mut self, symbol: u32) {
        match symbol {
            0..=143 => self.code(0x30 + symbol, 8),
            144..=255 => self.code(0x190 + symbol - 144, 9),
            256..=279 => self.code(symbol - 256, 7),
            _ => self.code(0xC0 + symbol - 280, 8),
        }
    }

    /// Repeats `len` bytes (3 to 258) from `distance` bytes (1 to 32768) ago.
    fn repeat(&mut self, len: usize, distance: usize) {
        let rest = len as u32 - 3;
        let extra = rest.max(1).ilog2().saturating_sub(2);
        if len == 258 {
            self.symbol(285);
        } else {
            self.symbol(257 + 4 * extra + (rest >> extra));
            self.bits(rest & ((1 << extra) - 1), extra);
        }
        let rest = distance as u32 - 1;
        let extra = rest.max(1).ilog2().saturating_sub(1);
        self.code(2 * extra + (rest >> extra), 5);
        self.bits(rest & ((1 << extra) - 1), extra);
    }
}

/// Packs the rows of a picture as a zlib stream. Repeats are looked for one pixel back, one row
/// back, and where the next four bytes were seen last, which covers most of what screens show.
fn compress(data: &[u8], row_len: usize) -> Vec<u8> {
    const LONGEST: usize = 258;
    const REACH: usize = 32_768;
    let mut deflate = Deflate {
        out: vec![0x78, 0x01],
        held: 0,
        count: 0,
    };
    deflate.bits(1, 1); // The only block,
    deflate.bits(1, 2); // with the fixed codes.
    let mut seen = vec![0u32; 1 << 15];
    let mut at = 0;
    while at < data.len() {
        let (mut len, mut distance) = (0, 0);
        if let Some(next) = data[at..].first_chunk() {
            let slot = u32::from_le_bytes(*next).wrapping_mul(0x9E37_79B1) >> 17;
            let last = std::mem::replace(&mut seen[slot as usize], at as u32 + 1);
            let last = at + 1 - last as usize; // Far away if there is none.
            for back in [3, row_len, last] {
                if back > at.min(REACH) || len == LONGEST {
                    continue;
                }
                let pairs = data[at..].iter().zip(&data[at - back..]);
                let same = pairs.take(LONGEST).take_while(|(a, b)| a == b).count();
                if same > len {
                    (len, distance) = (same, back);
                }
            }
        }
        if len >= 4 {
            deflate.repeat(len, distance);
            at += len;
        } else {
            deflate.symbol(data[at].into());
            at += 1;
        }
    }
    deflate.symbol(256);
    deflate.bits(0, 7); // Pushes the last bits out.
    deflate.out.extend(adler32(data).to_be_bytes());
    deflate.out
}

// --- Marking an area -----------------------------------------------------------------------

const CANCEL: u32 = WM_APP;

/// The dimmed picture of the desktop. All places are pixels from its top left corner.
struct Overlay {
    screen: SoftwareCanvas,
    cv: SoftwareCanvas,
    font: FontHandle,
    /// The top left corner on the desktop.
    origin: POINT,
    /// Windows to choose from, or `None` for a free area.
    windows: Option<Vec<Shown>>,
    /// The display with the pointer.
    display: RECT,
    /// Where the button went down.
    start: Option<POINT>,
    marked: Option<RECT>,
    title: usize,
    /// What the user chose in the end. The inner `None` means that they cancelled.
    outcome: Option<Option<RECT>>,
}

impl Overlay {
    fn new(screen: SoftwareCanvas, windows: Option<Vec<Shown>>, scale: f32) -> Option<Self> {
        let (w, h) = (screen.width_px, screen.height_px);
        Some(Self {
            cv: SoftwareCanvas::new(w, h, scale)?,
            font: FontHandle::new("Segoe UI", 13.0, 600, scale),
            display: screen.full_rect(),
            screen,
            origin: POINT::default(),
            windows,
            start: None,
            marked: None,
            title: 0,
            outcome: None,
        })
    }

    /// Finds the display that shows a place.
    fn look_at(&mut self, p: POINT) {
        let POINT { x, y } = self.origin;
        let display = display_bounds(POINT { x: p.x + x, y: p.y + y });
        self.display = moved(&display, -x, -y);
    }

    fn pointer_moved(&mut self, p: POINT) {
        if let Some(windows) = &self.windows {
            let hit = windows.iter().position(|window| contains(&window.area, p));
            self.title = hit.unwrap_or(0);
            self.marked = hit.map(|i| windows[i].area);
        } else if let Some(start) = self.start {
            let area = RECT {
                left: start.x.min(p.x),
                top: start.y.min(p.y),
                right: start.x.max(p.x) + 1,
                bottom: start.y.max(p.y) + 1,
            };
            self.marked = Some(overlap(&area, &self.screen.full_rect()));
        }
    }

    fn pressed(&mut self, p: POINT) {
        self.start = Some(p);
        self.pointer_moved(p);
    }

    fn released(&mut self, p: POINT) {
        if self.start.is_none() {
            return;
        }
        self.pointer_moved(p);
        self.start = None;
        let big_enough = |r: &RECT| width(r) >= MIN_SIDE && height(r) >= MIN_SIDE;
        match self.marked {
            Some(area) if big_enough(&area) => self.outcome = Some(Some(area)),
            // Clicks beside every window and tiny drags are mistakes.
            _ => self.marked = None,
        }
    }

    /// Size of a label with this text, in logical pixels.
    fn pill_size(&self, text: &str) -> (f32, f32) {
        let longest = width(&self.display) as f32 / self.cv.scale - 24.0;
        let w = self.cv.text_width(text, &self.font) + 28.0;
        (w.min(420.0).min(longest), 30.0)
    }

    /// Labels with their places in logical pixels.
    fn pills(&self) -> Vec<(RectF, String)> {
        let s = self.cv.scale;
        let logical = |r: &RECT| {
            let [left, top, right, bottom] = [r.left, r.top, r.right, r.bottom].map(|v| v as f32 / s);
            RectF::new(left, top, right, bottom)
        };
        let display = logical(&self.display);
        let mut pills = Vec::new();
        if self.windows.is_some() || self.start.is_none() {
            let text = if self.windows.is_some() {
                "Click window to capture \u{b7} Esc to cancel"
            } else {
                "Drag to capture area \u{b7} Esc to cancel"
            };
            let (w, h) = self.pill_size(text);
            let place = RectF::xywh(display.center().0 - w * 0.5, display.top + 28.0, w, h);
            pills.push((place, text.to_owned()));
        }
        let Some(marked) = &self.marked else {
            return pills;
        };
        let area = logical(marked);
        let text = match &self.windows {
            Some(windows) => windows[self.title].title.clone(),
            None => format!("{} \u{d7} {}", width(marked), height(marked)),
        };
        let (w, h) = self.pill_size(&text);
        let (x, y) = if self.windows.is_some() {
            let (x, y) = area.center();
            (x - w * 0.5, y - h * 0.5)
        } else if area.bottom + 10.0 + h <= display.bottom {
            (area.right - w, area.bottom + 10.0)
        } else if area.top - 10.0 - h >= display.top {
            (area.right - w, area.top - 10.0 - h)
        } else {
            (area.right - w - 10.0, area.bottom - h - 10.0)
        };
        let x = x.min(display.right - w - 6.0).max(display.left + 6.0);
        let y = y.min(display.bottom - h - 6.0).max(display.top + 6.0);
        pills.push((RectF::xywh(x, y, w, h), text));
        pills
    }

    /// Everything that is drawn on top of the dimmed picture, in pixels.
    fn touched(&self) -> Vec<RECT> {
        let s = self.cv.scale;
        let pills = self.pills().into_iter().map(|(r, _)| RECT {
            left: (r.left * s) as i32 - 2,
            top: (r.top * s) as i32 - 2,
            right: (r.right * s) as i32 + 3,
            bottom: (r.bottom * s) as i32 + 3,
        });
        let border = self.marked.map(|r| RECT {
            left: r.left - 4,
            top: r.top - 4,
            right: r.right + 4,
            bottom: r.bottom + 4,
        });
        pills.chain(border).collect()
    }

    fn draw(&mut self, paint: RECT) {
        let paint = overlap(&paint, &self.cv.full_rect());
        self.cv.begin(paint);
        let bright = overlap(&self.marked.unwrap_or_default(), &paint);
        let stride = self.cv.width_px as usize;
        let (from, to) = (self.screen.pixels(), self.cv.pixels());
        for y in paint.top..paint.bottom {
            let row = y as usize * stride;
            let cells = row + paint.left as usize..row + paint.right as usize;
            for (dst, src) in to[cells.clone()].iter_mut().zip(&from[cells]) {
                // 55% of every channel, two of them at a time.
                let part = |mask: u32| (((src & mask) * 141) >> 8) & mask;
                *dst = part(0xFF_00FF) | part(0xFF00);
            }
            if (bright.top..bright.bottom).contains(&y) {
                let cells = row + bright.left as usize..row + bright.right as usize;
                to[cells.clone()].copy_from_slice(&from[cells]);
            }
        }
        if let Some(r) = &self.marked {
            let s = self.cv.scale;
            // The line lies around the area and not on it.
            let area = RectF::new(
                (r.left - 1) as f32 / s,
                (r.top - 1) as f32 / s,
                (r.right + 1) as f32 / s,
                (r.bottom + 1) as f32 / s,
            );
            self.cv.stroke_rounded_rect(area, 0.0, 2.0 / s, COLOR_ACCENT_TEXT);
        }
        for (place, text) in self.pills() {
            self.cv.fill_rounded_rect(place, 10.0, COLOR_SURFACE);
            self.cv.stroke_rounded_rect(place, 10.0, 1.2, COLOR_ACCENT_TEXT);
            let inside = place.inset(12.0, 0.0);
            let color = COLOR_TEXT_PRIMARY;
            self.cv.draw_text(&text, &self.font, inside, color, TextAlign::Center);
        }
    }
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    /// The window that Escape closes.
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
}

fn with_overlay<R>(action: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    OVERLAY.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(action))
}

/// Lets the user mark an area or point at a window. Blocks until that is done.
fn mark(choose_window: bool) -> Result<Option<CapturedImage>, String> {
    static OPEN: AtomicBool = AtomicBool::new(false);
    struct Closed;
    impl Drop for Closed {
        fn drop(&mut self) {
            OPEN.store(false, Ordering::Release);
        }
    }
    if OPEN.swap(true, Ordering::AcqRel) {
        return Ok(None);
    }
    let _closed = Closed;

    let desktop = desktop();
    let here = |r: &RECT| moved(r, -desktop.left, -desktop.top);
    let windows = choose_window.then(|| {
        let mut windows = shown_windows();
        windows.iter_mut().for_each(|window| window.area = here(&window.area));
        windows
    });
    let screen = copy_of_screen(desktop)?;
    let failed = || "The screen could not be shown for a selection".to_owned();
    let POINT { x, y } = pointer();
    let (_, scale) = display_at(POINT { x, y });
    let mut overlay = Overlay::new(screen, windows, scale).ok_or_else(failed)?;
    let (left, top) = (desktop.left, desktop.top);
    overlay.origin = POINT { x: left, y: top };
    let start = POINT { x: x - left, y: y - top };
    overlay.look_at(start);
    overlay.pointer_moved(start);
    OVERLAY.set(Some(overlay));
    let shown = unsafe { run_window(desktop) };
    let overlay = OVERLAY.take();
    shown.ok_or_else(failed)?;
    let Some((Some(Some(area)), mut screen)) = overlay.map(|o| (o.outcome, o.screen)) else {
        return Ok(None);
    };
    Ok(Some(picture(&mut screen, area)))
}

/// Shows the overlay until it has an outcome. `None` if Windows did not open it.
unsafe fn run_window(desktop: RECT) -> Option<()> {
    static REGISTER: Once = Once::new();
    let hinstance = GetModuleHandleW(None).ok()?;
    let class_name = w!("LogiFeatherCaptureClass");
    REGISTER.call_once(|| {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        });
    });
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class_name,
        w!("LogiFeather Capture"),
        WS_POPUP,
        desktop.left,
        desktop.top,
        width(&desktop),
        height(&desktop),
        None,
        None,
        hinstance,
        None,
    )
    .ok()?;
    WINDOW.set(hwnd);
    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), hinstance, 0);
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    let _ = UpdateWindow(hwnd);
    let mut msg = MSG::default();
    while with_overlay(|overlay| overlay.outcome.is_none()) == Some(true)
        && GetMessageW(&mut msg, None, 0, 0).0 > 0
    {
        DispatchMessageW(&msg);
    }
    if let Ok(hook) = hook {
        let _ = UnhookWindowsHookEx(hook);
    }
    WINDOW.set(HWND::default());
    let _ = DestroyWindow(hwnd);
    Some(())
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let point = POINT {
        x: i32::from((lparam.0 & 0xFFFF) as i16),
        y: i32::from(((lparam.0 >> 16) & 0xFFFF) as i16),
    };
    // Repaints what an event has changed.
    let after = |action: fn(&mut Overlay, POINT)| {
        with_overlay(|overlay| {
            let before = overlay.touched();
            overlay.look_at(point);
            action(overlay, point);
            let now = overlay.touched();
            if before != now {
                for area in before.iter().chain(&now) {
                    let _ = InvalidateRect(hwnd, Some(area), false);
                }
            }
        })
    };
    let handled = match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let choosing = with_overlay(|overlay| overlay.windows.is_some());
            let cursor = if choosing == Some(true) {
                IDC_HAND
            } else {
                IDC_CROSS
            };
            SetCursor(LoadCursorW(None, cursor).unwrap_or_default());
            return LRESULT(1);
        }
        WM_PAINT => with_overlay(|overlay| {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            overlay.draw(ps.rcPaint);
            overlay.cv.present(hdc);
            let _ = EndPaint(hwnd, &ps);
        }),
        WM_MOUSEMOVE => after(Overlay::pointer_moved),
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            after(Overlay::pressed)
        }
        WM_LBUTTONUP => after(Overlay::released),
        CANCEL | WM_RBUTTONUP | WM_CLOSE | WM_DISPLAYCHANGE => {
            with_overlay(|overlay| overlay.outcome = Some(None))
        }
        _ => None,
    };
    match handled {
        Some(()) => LRESULT(0),
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// The overlay has no focus, so Escape is taken before it reaches the program in front.
unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hwnd = WINDOW.get();
    if code == HC_ACTION as i32 && wparam.0 as u32 == WM_KEYDOWN && !hwnd.is_invalid() {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if VIRTUAL_KEY(info.vkCode as u16) == VK_ESCAPE {
            let _ = PostMessageW(hwnd, CANCEL, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads what [`compress`] writes: one block with the fixed codes.
    fn unpack(data: &[u8]) -> Vec<u8> {
        assert_eq!(u16::from_be_bytes([data[0], data[1]]) % 31, 0);
        let (body, sum) = data[2..].split_at(data.len() - 6);
        let mut at = 0;
        let mut bit = || {
            at += 1;
            u32::from(body[(at - 1) / 8] >> ((at - 1) % 8) & 1)
        };
        let mut number = |len: u32| (0..len).fold(0, |v, i| v | bit() << i);
        assert_eq!((number(1), number(2)), (1, 1));
        let mut out = Vec::new();
        loop {
            let mut code = (0..7).fold(0, |v, _| v << 1 | number(1));
            let symbol = if code < 24 {
                256 + code
            } else {
                code = code << 1 | number(1);
                match code {
                    0x30..=0xBF => code - 0x30,
                    0xC0..=0xC7 => code - 0xC0 + 280,
                    _ => (code << 1 | number(1)) - 0x190 + 144,
                }
            };
            let len = match symbol {
                0..=255 => {
                    out.push(symbol as u8);
                    continue;
                }
                256 => break,
                257..=264 => symbol - 254,
                265..=284 => {
                    let (group, step) = ((symbol - 261) / 4, (symbol - 261) % 4);
                    ((4 + step) << group) + number(group) + 3
                }
                _ => 258,
            };
            let code = (0..5).fold(0, |v, _| v << 1 | number(1));
            let distance = if code < 4 {
                code + 1
            } else {
                let extra = code / 2 - 1;
                ((2 + code % 2) << extra) + number(extra) + 1
            };
            for _ in 0..len {
                out.push(out[out.len() - distance as usize]);
            }
        }
        assert_eq!(sum, adler32(&out).to_be_bytes());
        out
    }

    /// Splits a file into its chunks and checks their sums.
    fn chunks(file: &[u8]) -> Vec<(&str, &[u8])> {
        assert_eq!(&file[..8], [0x89, b'P', b'N', b'G', 13, 10, 26, 10]);
        let mut rest = &file[8..];
        let mut found = Vec::new();
        while !rest.is_empty() {
            let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
            let (named, after) = rest[4..].split_at(4 + len);
            assert_eq!(after[..4], crc32(named).to_be_bytes());
            found.push((std::str::from_utf8(&named[..4]).unwrap(), &named[4..]));
            rest = &after[4..];
        }
        found
    }

    fn size_of(file: &[u8]) -> (u32, u32) {
        let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
        (number(16), number(20))
    }

    /// Text on flat colors next to a gradient and noise.
    fn sample(w: usize, h: usize) -> Vec<u32> {
        let mut noise = 1u32;
        let pixel = |i: usize| {
            let (x, y) = (i % w, i / w);
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match (x * 3 / w, y * 2 / h) {
                (0, _) => 0xFF1E_1E1E,
                (1, 0) => 0x0010_2030 + (x / 7 % 5 * 40 + y / 9 % 3) as u32,
                (1, _) => (x * 255 / w) as u32 * 0x01_0101,
                _ => noise >> 8,
            }
        };
        (0..w * h).map(pixel).collect()
    }

    #[test]
    fn pictures_are_valid_png_files() {
        // Known values of both checksums.
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        for (width, height) in [(1, 1), (7, 3), (300, 200)] {
            let data = sample(width, height);
            let pixels = Pixels {
                data: &data,
                stride: width,
                width,
                height,
            };
            let file = png(&pixels);
            let parts = chunks(&file);
            let names: Vec<_> = parts.iter().map(|(name, _)| *name).collect();
            assert_eq!(names, ["IHDR", "IDAT", "IEND"]);
            assert_eq!(size_of(&file), (width as u32, height as u32));
            assert_eq!(parts[0].1[8..], [8, 2, 0, 0, 0]);
            let expected: Vec<u8> = data
                .chunks(width)
                .flat_map(|row| {
                    let colors = row.iter().flat_map(|p| p.to_be_bytes().into_iter().skip(1));
                    [0].into_iter().chain(colors)
                })
                .collect();
            assert_eq!(unpack(parts[1].1), expected);
        }
    }

    #[test]
    fn repeats_of_every_length_and_distance_survive() {
        let mut data: Vec<u8> = sample(200, 200).iter().map(|p| *p as u8).collect();
        for len in 3..=300 {
            let from = (len * 113) % (data.len() - 400);
            data.extend_from_within(from..from + len);
            data.push(len as u8);
        }
        assert_eq!(unpack(&compress(&data, 601)), data);
        assert!(unpack(&compress(&[], 1)).is_empty());
        let zeros = vec![0; 100_000];
        let packed = compress(&zeros, 1000);
        assert!(packed.len() < 1000 && unpack(&packed) == zeros);
    }

    #[test]
    fn large_pictures_get_smaller_files() {
        let mut noise = 7u32;
        let mut next = || {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            noise
        };
        // Noise cannot be packed, so it has to lose pixels.
        let data: Vec<u32> = (0..1400 * 900).map(|_| next()).collect();
        let pixels = |width, height| Pixels {
            data: &data,
            stride: width,
            width,
            height,
        };
        let file = small_png(&pixels(1400, 900));
        assert_eq!(size_of(&file), (700, 450));
        assert!(file.len() <= MAX_PNG);
        assert_eq!(size_of(&small_png(&pixels(700, 450))), (700, 450));
        assert_eq!(size_of(&small_png(&pixels(4000, 80))), (2000, 40));
        // Four pixels become their average.
        let four = Pixels {
            data: &[0x10_0000, 0x20_0004, 0x9999, 0x30_0100, 0x40_0000, 0x9999],
            stride: 3,
            width: 2,
            height: 2,
        };
        assert_eq!(four.halved(), [0x28_0001]);
    }

    #[test]
    fn bitmaps_fit_the_clipboard() {
        let mut cv = SoftwareCanvas::new(9, 6, 1.0).unwrap();
        for (i, pixel) in cv.pixels().iter_mut().enumerate() {
            *pixel = 0xAB00_0000 | i as u32;
        }
        let area = RECT {
            left: 2,
            top: 1,
            right: 7,
            bottom: 4,
        };
        let image = picture(&mut cv, area);
        assert_eq!((image.width, image.height), (5, 3));
        let dib = &image.dib_bytes;
        let number = |at: usize| u32::from_le_bytes(dib[at..at + 4].try_into().unwrap());
        assert_eq!([number(0), number(4), number(8)], [40, 5, 3]);
        assert_eq!([number(12), number(16)], [0x0018_0001, 0]);
        // Rows of 15 bytes are filled up to 16, and the bottom row comes first.
        assert_eq!((dib.len(), number(20)), (40 + 3 * 16, 48));
        assert_eq!(dib[40..43], [3 * 9 + 2, 0, 0]);
        assert_eq!(dib[40 + 32..][..3], [9 + 2, 0, 0]);
        assert_eq!(size_of(&image.png_bytes), (5, 3));
    }

    fn overlay(windows: Option<Vec<Shown>>) -> Overlay {
        let mut screen = SoftwareCanvas::new(1500, 900, 1.25).unwrap();
        screen.fill_with(RectF::new(0.0, 0.0, 1200.0, 720.0), |u, v| {
            let bright = (u * 24.0) as i32 % 2 == (v * 14.0) as i32 % 2;
            [if bright { 230 } else { 200 }, 215, (u * 255.0) as u8]
        });
        Overlay::new(screen, windows, 1.25).unwrap()
    }

    fn at(x: i32, y: i32) -> POINT {
        POINT { x, y }
    }

    #[test]
    fn an_area_is_dragged() {
        let mut overlay = overlay(None);
        let all = overlay.cv.full_rect();
        overlay.draw(all);
        overlay.cv.save_snapshot("Capture-start");
        // Moving without the button marks nothing, and neither does a click.
        overlay.pointer_moved(at(300, 300));
        assert_eq!(overlay.marked, None);
        overlay.pressed(at(300, 300));
        overlay.released(at(303, 302));
        assert!(overlay.marked.is_none() && overlay.outcome.is_none());

        // Backwards, and past the edge of the screen.
        overlay.pressed(at(900, 600));
        overlay.pointer_moved(at(200, 150));
        overlay.draw(all);
        overlay.cv.save_snapshot("Capture-area");
        let inside = 300 * 1500 + 500;
        let outside = 800 * 1500 + 500;
        let (screen, cv) = (overlay.screen.pixels(), overlay.cv.pixels());
        assert_eq!(cv[inside], screen[inside]);
        let red = |p: u32| p >> 16 & 0xFF;
        assert_eq!(red(cv[outside]), red(screen[outside]) * 141 / 256);
        if let Some(dir) = std::env::var_os("LOGIFEATHER_SNAPSHOT_DIR") {
            let image = picture(&mut overlay.cv, all);
            let file = std::path::Path::new(&dir).join("Capture-file.png");
            std::fs::write(file, image.png_bytes).unwrap();
        }
        overlay.released(at(-40, 150));
        let area = RECT {
            left: 0,
            top: 150,
            right: 901,
            bottom: 601,
        };
        assert_eq!(overlay.outcome, Some(Some(area)));
    }

    #[test]
    fn a_window_is_pointed_at() {
        let window = |(left, top, right, bottom), title: &str| Shown {
            area: RECT {
                left,
                top,
                right,
                bottom,
            },
            title: title.into(),
        };
        let front = window((500, 200, 1100, 700), "Notes");
        let long = "A document with a very long title that does not fit - Editor".repeat(2);
        let mut overlay = overlay(Some(vec![front, window((0, 0, 1000, 860), &long)]));
        let all = overlay.cv.full_rect();
        for (point, name) in [(at(600, 300), "front"), (at(100, 300), "back")] {
            overlay.pointer_moved(point);
            overlay.draw(all);
            overlay.cv.save_snapshot(&format!("Capture-window-{name}"));
        }
        // Beside every window a click does nothing.
        overlay.pressed(at(1400, 880));
        overlay.released(at(1400, 880));
        assert!(overlay.marked.is_none() && overlay.outcome.is_none());
        overlay.pressed(at(600, 300));
        overlay.released(at(600, 300));
        let area = overlay.outcome.unwrap().unwrap();
        assert_eq!((area.left, width(&area)), (500, 600));
    }

    #[test]
    fn labels_stay_on_the_display() {
        let mut overlay = overlay(None);
        for (from, to) in [
            (at(0, 0), at(1499, 899)),
            (at(0, 0), at(20, 20)),
            (at(1490, 880), at(1499, 899)),
            (at(5, 700), at(40, 899)),
        ] {
            overlay.pressed(from);
            overlay.pointer_moved(to);
            let (place, _) = overlay.pills().pop().unwrap();
            assert!(place.left >= 0.0 && place.right <= 1200.0, "{place:?}");
            assert!(place.top >= 0.0 && place.bottom <= 720.0, "{place:?}");
        }
    }

    /// Darkens the screen for a moment: `cargo test real_ -- --ignored`
    #[test]
    #[ignore]
    fn real_overlay() {
        // Clicks through messages, so that the pointer of the user stays where it is.
        let play = |events: &'static [(u32, i32, i32)]| {
            std::thread::spawn(move || {
                let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
                let class_name = w!("LogiFeatherCaptureClass");
                let find = || unsafe { FindWindowW(class_name, None) }.ok();
                let hwnd = (0..200).find_map(|_| {
                    wait(20);
                    find()
                });
                let hwnd = hwnd.expect("the overlay opens");
                for (msg, x, y) in events {
                    let _ = unsafe { PostMessageW(hwnd, *msg, WPARAM(0), LPARAM((y << 16 | x) as isize)) };
                    wait(60);
                }
            })
        };
        let user = play(&[
            (WM_LBUTTONDOWN, 100, 100),
            (WM_MOUSEMOVE, 200, 160),
            (WM_LBUTTONUP, 299, 199),
        ]);
        let image = capture_screenshot(AiScreenshotMode::SelectRegion).unwrap().unwrap();
        assert_eq!((image.width, image.height), (200, 100));
        user.join().unwrap();
        for mode in [AiScreenshotMode::SelectRegion, AiScreenshotMode::SelectWindow] {
            let user = play(&[(CANCEL, 0, 0)]);
            assert!(capture_screenshot(mode).unwrap().is_none());
            user.join().unwrap();
        }
    }

    /// Needs a screen that is not locked: `cargo test real_ -- --ignored`
    #[test]
    #[ignore]
    fn real_screen() {
        let display = display_bounds(pointer());
        let start = std::time::Instant::now();
        let image = capture_screenshot(AiScreenshotMode::FullScreen).unwrap().unwrap();
        println!("took {:?}", start.elapsed());
        assert_eq!(image.width as i32, width(&display));
        assert!(image.png_bytes.len() <= MAX_PNG);
        let window = capture_screenshot(AiScreenshotMode::ActiveWindow).unwrap().unwrap();
        assert!(window.width <= desktop().right.abs_diff(desktop().left));
        println!(
            "{} x {}: PNG {} KB, {} windows",
            image.width,
            image.height,
            image.png_bytes.len() / 1024,
            shown_windows().len()
        );
    }
}
