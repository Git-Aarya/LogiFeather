use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRectRgn, DeleteDC,
    DeleteObject, DrawTextW, GdiFlush, GetDC, GetTextExtentPoint32W, ReleaseDC, SelectClipRgn,
    SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER,
    DT_EDITCONTROL, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
    FF_DONTCARE, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, SRCCOPY, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::ui::theme::{
    RectF, Rgba, COLOR_ACCENT_TEXT, COLOR_TEXT_PRIMARY, FEATHER_LOWER_VANE, FEATHER_QUILL_STEM,
    FEATHER_UPPER_VANE, FEATHER_VIEWBOX,
};

/// Reach of the light that follows the pointer, in logical pixels.
pub const GLOW_RADIUS: f32 = 170.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct FontHandle(pub HFONT);

impl FontHandle {
    pub fn new(family: &str, size_logical: f32, weight: i32, scale: f32) -> Self {
        let px_height = -((size_logical * scale).round().max(8.0) as i32);
        let wide: Vec<u16> = family.encode_utf16().chain([0]).collect();
        // Subpixel colors help letters but show as fringes on thin icon strokes.
        let quality = if family.contains("MDL2") {
            ANTIALIASED_QUALITY
        } else {
            CLEARTYPE_QUALITY
        };
        let hfont = unsafe {
            CreateFontW(
                px_height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                quality.0 as u32,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(wide.as_ptr()),
            )
        };
        Self(hfont)
    }
}

impl Drop for FontHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

/// A rounded rectangle in device pixels.
struct Rounded {
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
}

impl Rounded {
    fn new(rect: RectF, radius: f32, scale: f32) -> Self {
        let half_w = rect.width() * 0.5 * scale;
        let half_h = rect.height() * 0.5 * scale;
        Self {
            cx: (rect.left + rect.right) * 0.5 * scale,
            cy: (rect.top + rect.bottom) * 0.5 * scale,
            half_w,
            half_h,
            radius: (radius * scale).min(half_w).min(half_h).max(0.0),
        }
    }
    /// Distance from a pixel row to the straight part of the sides; negative beside it.
    fn row(&self, py: i32) -> f32 {
        (py as f32 + 0.5 - self.cy).abs() - (self.half_h - self.radius)
    }
    /// Signed distance to the outline, negative inside.
    fn distance(&self, px: i32, row: f32) -> f32 {
        let dx = (px as f32 + 0.5 - self.cx).abs() - (self.half_w - self.radius);
        if dx > 0.0 && row > 0.0 {
            (dx * dx + row * row).sqrt() - self.radius
        } else {
            dx.max(row) - self.radius
        }
    }
    /// Half the width of the part of a row that lies at least `inset` inside the outline.
    fn reach(&self, row: f32, inset: f32) -> Option<f32> {
        let r = self.radius - inset;
        if row > r {
            None
        } else if row <= 0.0 {
            Some(self.half_w - inset)
        } else {
            Some(self.half_w - self.radius + (r * r - row * row).max(0.0).sqrt())
        }
    }
}

/// 32-bit software canvas. Its pixels are freed as soon as the window closes.
pub struct SoftwareCanvas {
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    pixels: *mut u32,
    pub width_px: i32,
    pub height_px: i32,
    pub scale: f32,
    /// Part of the canvas that this frame repaints.
    paint_px: RECT,
    clip_px: RECT,
    /// GDI may still hold back text that has to land below the next direct pixel write.
    text_pending: bool,
}

impl SoftwareCanvas {
    pub fn new(width_px: i32, height_px: i32, scale: f32) -> Option<Self> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.is_invalid() {
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // Top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(dib);
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let old_obj = SelectObject(mem_dc, dib);
            let _ = SetBkMode(mem_dc, TRANSPARENT);
            let full = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            Some(Self {
                mem_dc,
                dib,
                old_obj,
                pixels: bits as *mut u32,
                width_px: w,
                height_px: h,
                scale,
                paint_px: full,
                clip_px: full,
                text_pending: false,
            })
        }
    }

    pub fn ensure_size(&mut self, width_px: i32, height_px: i32, scale: f32) {
        let w = width_px.max(1);
        let h = height_px.max(1);
        self.scale = scale;
        if self.width_px == w && self.height_px == h {
            self.reset_clip();
            return;
        }
        if let Some(fresh) = Self::new(w, h, scale) {
            *self = fresh;
        }
    }

    /// Fills the canvas with what the screen shows from a point of the desktop on.
    pub fn copy_screen(&mut self, left: i32, top: i32) -> bool {
        self.text_pending = true;
        let (w, h) = (self.width_px, self.height_px);
        unsafe {
            let screen = GetDC(None);
            let copied = BitBlt(self.mem_dc, 0, 0, w, h, screen, left, top, SRCCOPY);
            ReleaseDC(None, screen);
            copied.is_ok()
        }
    }

    /// Restricts drawing to `rect` until the next call. An empty rectangle draws nothing.
    pub fn begin(&mut self, rect: RECT) {
        let left = rect.left.clamp(0, self.width_px);
        let top = rect.top.clamp(0, self.height_px);
        self.paint_px = RECT {
            left,
            top,
            right: rect.right.clamp(left, self.width_px),
            bottom: rect.bottom.clamp(top, self.height_px),
        };
        self.reset_clip();
    }

    pub fn full_rect(&self) -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: self.width_px,
            bottom: self.height_px,
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        if std::mem::take(&mut self.text_pending) {
            unsafe {
                let _ = GdiFlush();
            }
        }
        let len = (self.width_px as usize) * (self.height_px as usize);
        unsafe { std::slice::from_raw_parts_mut(self.pixels, len) }
    }

    pub fn clear(&mut self, color: Rgba) {
        self.reset_clip();
        let packed = color.to_bgra_u32();
        let (stride, area) = (self.width_px as usize, self.paint_px);
        let buf = self.pixels();
        for y in area.top..area.bottom {
            let row = y as usize * stride;
            buf[row + area.left as usize..row + area.right as usize].fill(packed);
        }
    }

    pub fn set_clip(&mut self, rect: RectF) {
        let p = self.paint_px;
        let left = ((rect.left * self.scale).floor() as i32).clamp(p.left, p.right);
        let top = ((rect.top * self.scale).floor() as i32).clamp(p.top, p.bottom);
        self.apply_clip(RECT {
            left,
            top,
            right: ((rect.right * self.scale).ceil() as i32).clamp(left, p.right),
            bottom: ((rect.bottom * self.scale).ceil() as i32).clamp(top, p.bottom),
        });
    }

    pub fn reset_clip(&mut self) {
        self.apply_clip(self.paint_px);
    }

    fn apply_clip(&mut self, clip: RECT) {
        self.clip_px = clip;
        unsafe {
            let rgn = CreateRectRgn(clip.left, clip.top, clip.right, clip.bottom);
            let _ = SelectClipRgn(self.mem_dc, rgn);
            if !rgn.is_invalid() {
                let _ = DeleteObject(rgn);
            }
        }
    }

    /// Pixel bounds of a logical rectangle inside the clip, or `None` when nothing is visible.
    fn visible(&self, rect: RectF, pad_px: i32) -> Option<(i32, i32, i32, i32)> {
        let x0 = ((rect.left * self.scale).floor() as i32 - pad_px).max(self.clip_px.left);
        let y0 = ((rect.top * self.scale).floor() as i32 - pad_px).max(self.clip_px.top);
        let x1 = ((rect.right * self.scale).ceil() as i32 + pad_px).min(self.clip_px.right);
        let y1 = ((rect.bottom * self.scale).ceil() as i32 + pad_px).min(self.clip_px.bottom);
        (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
    }

    pub fn fill_rounded_rect(&mut self, rect: RectF, radius: f32, color: Rgba) {
        if color.a == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.visible(rect, 1) else {
            return;
        };
        let shape = Rounded::new(rect, radius, self.scale);
        let stride = self.width_px as usize;
        let alpha = color.a as f32 / 255.0;
        let packed = color.to_bgra_u32();
        let buf = self.pixels();
        for py in y0..y1 {
            let row = shape.row(py);
            let base = py as usize * stride;
            let line = &mut buf[base + x0 as usize..base + x1 as usize];
            // Pixels at least half a pixel inside the outline are fully covered.
            let (s0, s1) = match shape.reach(row, 0.5) {
                Some(half) if half > 0.0 => (
                    ((shape.cx - half - 0.5).ceil() as i32).clamp(x0, x1),
                    ((shape.cx + half - 0.5).floor() as i32 + 1).clamp(x0, x1),
                ),
                _ => (x1, x1),
            };
            let s1 = s1.max(s0);
            let mut edge = |px: i32| {
                let cov = (0.5 - shape.distance(px, row)).clamp(0.0, 1.0) * alpha;
                blend_pixel(&mut line[(px - x0) as usize], color.r, color.g, color.b, cov);
            };
            (x0..s0).chain(s1..x1).for_each(&mut edge);
            let solid = &mut line[(s0 - x0) as usize..(s1 - x0) as usize];
            if color.a == 255 {
                solid.fill(packed);
            } else {
                for p in solid {
                    blend_pixel(p, color.r, color.g, color.b, alpha);
                }
            }
        }
    }

    pub fn stroke_rounded_rect(&mut self, rect: RectF, radius: f32, thickness: f32, color: Rgba) {
        if color.a == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let half_t = (thickness * self.scale * 0.5).max(0.5);
        let Some((x0, y0, x1, y1)) = self.visible(rect, half_t.ceil() as i32 + 1) else {
            return;
        };
        let shape = Rounded::new(rect, radius, self.scale);
        let stride = self.width_px as usize;
        let alpha = color.a as f32 / 255.0;
        let buf = self.pixels();
        for py in y0..y1 {
            let row = shape.row(py);
            let base = py as usize * stride;
            // Between the top and bottom edges only the two sides carry the line.
            let hollow = if row < shape.radius - half_t - 1.0 {
                (shape.half_w - shape.radius).min(shape.half_w - half_t - 1.0) - 1.0
            } else {
                0.0
            };
            let (h0, h1) = if hollow > 0.0 {
                let h0 = ((shape.cx - hollow).ceil() as i32).clamp(x0, x1);
                (h0, ((shape.cx + hollow).floor() as i32).clamp(h0, x1))
            } else {
                (x1, x1)
            };
            for px in (x0..h0).chain(h1..x1) {
                let ring = shape.distance(px, row).abs() - half_t;
                let cov = (0.5 - ring).clamp(0.0, 1.0) * alpha;
                blend_pixel(
                    &mut buf[base + px as usize],
                    color.r,
                    color.g,
                    color.b,
                    cov,
                );
            }
        }
    }

    /// Rounded card, lit in cobalt around the pointer.
    pub fn draw_glow_card(
        &mut self,
        rect: RectF,
        radius: f32,
        surface: Rgba,
        border: Rgba,
        cursor: Option<(f32, f32)>,
    ) {
        self.fill_rounded_rect(rect, radius, surface);
        self.stroke_rounded_rect(rect, radius, 1.0, border);
        let Some((mx, my)) = cursor else {
            return;
        };
        let lit = RectF::new(
            rect.left.max(mx - GLOW_RADIUS),
            rect.top.max(my - GLOW_RADIUS),
            rect.right.min(mx + GLOW_RADIUS),
            rect.bottom.min(my + GLOW_RADIUS),
        );
        if lit.right <= lit.left || lit.bottom <= lit.top {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.visible(lit, 0) else {
            return;
        };
        let s = self.scale;
        let shape = Rounded::new(rect, radius, s);
        let (mx, my, reach) = (mx * s, my * s, GLOW_RADIUS * s);
        let stride = self.width_px as usize;
        let buf = self.pixels();
        for py in y0..y1 {
            let row = shape.row(py);
            let dy = py as f32 + 0.5 - my;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - mx;
                let d2 = dx * dx + dy * dy;
                if d2 >= reach * reach {
                    continue;
                }
                let inside = shape.distance(px, row);
                if inside > 0.0 {
                    continue;
                }
                let t = 1.0 - d2.sqrt() / reach;
                let p = &mut buf[py as usize * stride + px as usize];
                blend_pixel(p, 0x00, 0x47, 0xFF, 0.15 * t * t);
                if inside > -1.5 {
                    blend_pixel(p, 0x2B, 0x6B, 0xFF, t * t * (1.5 + inside).min(1.0));
                }
            }
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        self.fill_rounded_rect(
            RectF::new(cx - radius, cy - radius, cx + radius, cy + radius),
            radius,
            color,
        );
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, color: Rgba) {
        self.stroke_rounded_rect(
            RectF::new(cx - radius, cy - radius, cx + radius, cy + radius),
            radius,
            thickness,
            color,
        );
    }

    /// Strokes a circular arc where `start_rad` and `sweep_rad` run clockwise from 12 o'clock.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_rad: f32,
        sweep_rad: f32,
        thickness: f32,
        color: Rgba,
    ) {
        if color.a == 0 || radius <= 0.5 || sweep_rad.abs() < 0.001 {
            return;
        }
        let s = self.scale;
        let half_t = (thickness * s * 0.5).max(0.6);
        let pad = half_t.ceil() as i32 + 2;
        let bounds = RectF::new(cx - radius, cy - radius, cx + radius, cy + radius);
        let Some((x0, y0, x1, y1)) = self.visible(bounds, pad) else {
            return;
        };
        let (cx_px, cy_px, r_px) = (cx * s, cy * s, radius * s);
        let alpha = color.a as f32 / 255.0;
        let tau = std::f32::consts::TAU;
        let start = start_rad.rem_euclid(tau);
        let sweep = sweep_rad.abs().min(tau);
        let stride = self.width_px as usize;
        let buf = self.pixels();
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy_px;
            let base = py as usize * stride;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx_px;
                let dist = dx.hypot(dy);
                let radial = (dist - r_px).abs() - half_t;
                if radial > 0.75 {
                    continue;
                }
                let angle = dx.atan2(-dy).rem_euclid(tau);
                let delta = (angle - start).rem_euclid(tau);
                if delta > sweep {
                    continue;
                }
                let cov = (0.5 - radial).clamp(0.0, 1.0) * alpha;
                blend_pixel(&mut buf[base + px as usize], color.r, color.g, color.b, cov);
            }
        }
    }

    pub fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let bounds = RectF::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
        let s = self.scale;
        let half_t = (thickness * s * 0.5).max(0.5);
        let Some((bx0, by0, bx1, by1)) = self.visible(bounds, half_t.ceil() as i32 + 1) else {
            return;
        };
        let (ax, ay) = (x0 * s, y0 * s);
        let (vx, vy) = ((x1 - x0) * s, (y1 - y0) * s);
        let len_sq = (vx * vx + vy * vy).max(1e-5);
        let alpha = color.a as f32 / 255.0;
        let stride = self.width_px as usize;
        let buf = self.pixels();
        for py in by0..by1 {
            let fy = py as f32 + 0.5 - ay;
            for px in bx0..bx1 {
                let fx = px as f32 + 0.5 - ax;
                let t = ((fx * vx + fy * vy) / len_sq).clamp(0.0, 1.0);
                let (dx, dy) = (fx - t * vx, fy - t * vy);
                let cov = (0.5 + half_t - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * alpha;
                blend_pixel(
                    &mut buf[py as usize * stride + px as usize],
                    color.r,
                    color.g,
                    color.b,
                    cov,
                );
            }
        }
    }

    pub fn stroke_path(&mut self, points: &[(f32, f32)], thickness: f32, color: Rgba) {
        for pair in points.windows(2) {
            self.draw_line(pair[0].0, pair[0].1, pair[1].0, pair[1].1, thickness, color);
        }
    }

    /// Fills a closed outline, shading from `top` to `bottom`.
    pub fn fill_path(&mut self, points: &[(f32, f32)], top: Rgba, bottom: Rgba) {
        const LINES: i32 = 4;
        let fold = |f: fn(f32, f32) -> f32, start, pick: fn(&(f32, f32)) -> f32| {
            points.iter().map(pick).fold(start, f)
        };
        let bounds = RectF::new(
            fold(f32::min, f32::MAX, |p| p.0),
            fold(f32::min, f32::MAX, |p| p.1),
            fold(f32::max, f32::MIN, |p| p.0),
            fold(f32::max, f32::MIN, |p| p.1),
        );
        if points.len() < 3 {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.visible(bounds, 1) else {
            return;
        };
        let s = self.scale;
        let stride = self.width_px as usize;
        let mut coverage = vec![0f32; (x1 - x0) as usize];
        let mut crossings: Vec<f32> = Vec::new();
        let span = (bounds.height() * s).max(1.0);
        let buf = self.pixels();
        for py in y0..y1 {
            coverage.fill(0.0);
            for line in 0..LINES {
                let y = (py as f32 + (line as f32 + 0.5) / LINES as f32) / s;
                crossings.clear();
                let mut prev = points[points.len() - 1];
                for &point in points {
                    if (point.1 > y) != (prev.1 > y) {
                        let t = (y - prev.1) / (point.1 - prev.1);
                        crossings.push((prev.0 + t * (point.0 - prev.0)) * s - x0 as f32);
                    }
                    prev = point;
                }
                crossings.sort_unstable_by(f32::total_cmp);
                for &[a, b] in crossings.as_chunks().0 {
                    let a = a.clamp(0.0, coverage.len() as f32);
                    let b = b.clamp(0.0, coverage.len() as f32);
                    let last = (b.ceil() as usize).min(coverage.len());
                    for (i, c) in coverage[..last].iter_mut().enumerate().skip(a as usize) {
                        let overlap = b.min(i as f32 + 1.0) - a.max(i as f32);
                        *c += overlap.max(0.0) / LINES as f32;
                    }
                }
            }
            let color = top.mix(bottom, (py as f32 - bounds.top * s) / span);
            let alpha = color.a as f32 / 255.0;
            let base = py as usize * stride + x0 as usize;
            for (p, c) in buf[base..].iter_mut().zip(&coverage) {
                blend_pixel(p, color.r, color.g, color.b, c * alpha);
            }
        }
    }

    /// Paints `rect` with a color computed from the relative position (0..1) of each pixel.
    pub fn fill_with(&mut self, rect: RectF, color: impl Fn(f32, f32) -> [u8; 3]) {
        let Some((x0, y0, x1, y1)) = self.visible(rect, 0) else {
            return;
        };
        let s = self.scale;
        let stride = self.width_px as usize;
        let buf = self.pixels();
        for py in y0..y1 {
            let v = ((py as f32 + 0.5) / s - rect.top) / rect.height();
            for px in x0..x1 {
                let u = ((px as f32 + 0.5) / s - rect.left) / rect.width();
                let [r, g, b] = color(u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
                buf[py as usize * stride + px as usize] = Rgba { r, g, b, a: 255 }.to_bgra_u32();
            }
        }
    }

    /// Draws the LogiFeather feather mark inside `rect`.
    pub fn draw_feather_mark(&mut self, rect: RectF) {
        let place = |(x, y): (f32, f32)| {
            (
                rect.left + x * rect.width() / FEATHER_VIEWBOX,
                rect.top + y * rect.height() / FEATHER_VIEWBOX,
            )
        };
        for (vane, color) in [
            (FEATHER_UPPER_VANE, COLOR_TEXT_PRIMARY),
            (FEATHER_LOWER_VANE, COLOR_ACCENT_TEXT),
        ] {
            let points: Vec<_> = vane.iter().copied().map(place).collect();
            self.fill_path(&points, color, color);
        }
        let (a, b) = (place(FEATHER_QUILL_STEM.0), place(FEATHER_QUILL_STEM.1));
        self.draw_line(a.0, a.1, b.0, b.1, 1.45, COLOR_TEXT_PRIMARY);
    }

    fn to_px(&self, rect: RectF) -> RECT {
        let s = self.scale;
        RECT {
            left: (rect.left * s).round() as i32,
            top: (rect.top * s).round() as i32,
            right: (rect.right * s).round() as i32,
            bottom: (rect.bottom * s).round() as i32,
        }
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        font: &FontHandle,
        rect: RectF,
        color: Rgba,
        align: TextAlign,
    ) {
        if text.is_empty() || self.visible(rect, 0).is_none() {
            return;
        }
        let mut rc = self.to_px(rect);
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let align = match align {
            TextAlign::Left => DT_LEFT,
            TextAlign::Center => DT_CENTER,
            TextAlign::Right => DT_RIGHT,
        };
        unsafe {
            let prev = SelectObject(self.mem_dc, font.0);
            let _ = SetTextColor(self.mem_dc, COLORREF(color.to_colorref_u32()));
            let _ = DrawTextW(
                self.mem_dc,
                &mut wide,
                &mut rc,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
            );
            let _ = SelectObject(self.mem_dc, prev);
        }
        self.text_pending = true;
    }

    /// Draws wrapped text from the top left of `rect` and returns its height, which does not
    /// depend on whether it is visible.
    pub fn draw_paragraph(
        &mut self,
        text: &str,
        font: &FontHandle,
        rect: RectF,
        color: Rgba,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc = self.to_px(rect);
        // The style of an edit control also breaks words that are wider than a line.
        let flags = DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
        unsafe {
            let prev = SelectObject(self.mem_dc, font.0);
            let _ = SetTextColor(self.mem_dc, COLORREF(color.to_colorref_u32()));
            let _ = DrawTextW(self.mem_dc, &mut wide, &mut rc, flags | DT_CALCRECT);
            let _ = DrawTextW(self.mem_dc, &mut wide, &mut rc, flags);
            let _ = SelectObject(self.mem_dc, prev);
        }
        self.text_pending = true;
        (rc.bottom - rc.top) as f32 / self.scale
    }

    pub fn text_width(&self, text: &str, font: &FontHandle) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            let prev = SelectObject(self.mem_dc, font.0);
            let _ = GetTextExtentPoint32W(self.mem_dc, &wide, &mut size);
            let _ = SelectObject(self.mem_dc, prev);
        }
        size.cx as f32 / self.scale
    }

    pub fn present(&self, target_hdc: HDC) {
        let r = self.paint_px;
        unsafe {
            let _ = BitBlt(
                target_hdc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                self.mem_dc,
                r.left,
                r.top,
                SRCCOPY,
            );
        }
    }
}

impl SoftwareCanvas {
    /// Shows the whole canvas as a layered window. The pixels carry premultiplied alpha.
    pub fn present_layered(&mut self, hwnd: HWND, left_top: POINT) {
        let size = SIZE {
            cx: self.width_px,
            cy: self.height_px,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&left_top),
                Some(&size),
                self.mem_dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// Stores the canvas as a bitmap when `LOGIFEATHER_SNAPSHOT_DIR` names a folder.
    #[cfg(test)]
    pub fn save_snapshot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("LOGIFEATHER_SNAPSHOT_DIR") else {
            return;
        };
        let (w, h) = (self.width_px, self.height_px);
        let pixels = self.pixels();
        let size = (pixels.len() * 4) as u32;
        let mut file = b"BM".to_vec();
        for value in [54 + size, 0, 54, 40, w as u32, (-h) as u32, 0x0020_0001, 0] {
            file.extend(value.to_le_bytes());
        }
        for value in [size, 0, 0, 0, 0] {
            file.extend(value.to_le_bytes());
        }
        file.extend(pixels.iter().flat_map(|p| p.to_le_bytes()));
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.bmp")), file).unwrap();
    }
}

impl Drop for SoftwareCanvas {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_obj.is_invalid() {
                    let _ = SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.dib.is_invalid() {
                    let _ = DeleteObject(self.dib);
                }
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

#[inline]
fn blend_pixel(dst: &mut u32, sr: u8, sg: u8, sb: u8, alpha: f32) {
    if alpha >= 0.996 {
        *dst = 0xFF00_0000 | ((sr as u32) << 16) | ((sg as u32) << 8) | (sb as u32);
        return;
    }
    if alpha <= 0.002 {
        return;
    }
    let cur = *dst;
    let a = (alpha * 256.0) as i32;
    let mix = |shift: u32, src: u8| {
        let d = ((cur >> shift) & 0xFF) as i32;
        ((d + (((src as i32 - d) * a + 128) >> 8)) as u32) << shift
    };
    *dst = 0xFF00_0000 | mix(16, sr) | mix(8, sg) | mix(0, sb);
}

/// Closed curve through `anchors`, as a polygon.
pub fn smooth_closed(anchors: &[(f32, f32)]) -> Vec<(f32, f32)> {
    const STEPS: usize = 8;
    let n = anchors.len();
    let at = |i: usize| anchors[i % n];
    let mut out = Vec::with_capacity(n * STEPS);
    for i in 0..n {
        let (p0, p1, p2, p3) = (at(i + n - 1), at(i), at(i + 1), at(i + 2));
        for step in 0..STEPS {
            let t = step as f32 / STEPS as f32;
            let blend = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            };
            out.push((
                blend(p0.0, p1.0, p2.0, p3.0),
                blend(p0.1, p1.1, p2.1, p3.1),
            ));
        }
    }
    out
}

pub fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-6) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgba = Rgba::hex(0xFFFFFF);
    const RED: Rgba = Rgba::hex(0xFF0000);

    fn canvas() -> SoftwareCanvas {
        let mut cv = SoftwareCanvas::new(40, 40, 2.0).unwrap();
        cv.clear(Rgba::hex(0));
        cv
    }
    fn at(cv: &mut SoftwareCanvas, x: usize, y: usize) -> u32 {
        cv.pixels()[y * 40 + x] & 0xFF_FFFF
    }

    #[test]
    fn rounded_rect_covers_its_area() {
        let mut cv = canvas();
        cv.fill_rounded_rect(RectF::new(2.0, 2.0, 18.0, 18.0), 4.0, WHITE);
        assert_eq!(at(&mut cv, 20, 20), 0xFFFFFF);
        assert_eq!(at(&mut cv, 4, 20), 0xFFFFFF);
        assert_eq!(at(&mut cv, 3, 20), 0);
        assert_eq!(at(&mut cv, 4, 4), 0);
        cv.stroke_rounded_rect(RectF::new(2.0, 2.0, 18.0, 18.0), 4.0, 1.0, RED);
        assert_eq!(at(&mut cv, 20, 20), 0xFFFFFF);
        assert_eq!(at(&mut cv, 4, 20), 0xFF0000);
        assert_eq!(at(&mut cv, 20, 35), 0xFF0000);
    }

    #[test]
    fn paths_fill_between_their_edges() {
        let mut cv = canvas();
        let square = [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)];
        cv.fill_path(&square, WHITE, WHITE);
        assert_eq!(at(&mut cv, 10, 10), 0xFFFFFF);
        assert_eq!(at(&mut cv, 29, 29), 0xFFFFFF);
        assert_eq!(at(&mut cv, 30, 20), 0);
        assert_eq!(at(&mut cv, 9, 20), 0);
    }

    #[test]
    fn repaint_area_limits_every_operation() {
        let mut cv = canvas();
        cv.begin(RECT {
            left: 0,
            top: 0,
            right: 10,
            bottom: 40,
        });
        cv.clear(WHITE);
        cv.set_clip(RectF::new(0.0, 0.0, 20.0, 20.0));
        cv.fill_rounded_rect(RectF::new(0.0, 0.0, 20.0, 20.0), 0.0, RED);
        assert_eq!(at(&mut cv, 9, 20), 0xFF0000);
        assert_eq!(at(&mut cv, 10, 20), 0);
        cv.begin(RECT::default());
        cv.clear(WHITE);
        cv.draw_line(0.0, 0.0, 20.0, 20.0, 3.0, WHITE);
        assert_eq!(at(&mut cv, 5, 5), 0xFF0000);
    }

    #[test]
    fn shapes_drawn_after_text_cover_it() {
        let mut cv = canvas();
        let font = FontHandle::new("Segoe UI", 12.0, 700, 2.0);
        let all = RectF::new(0.0, 0.0, 20.0, 20.0);
        cv.draw_text("MMMM", &font, all, WHITE, TextAlign::Left);
        assert!(cv.pixels().iter().any(|p| p & 0xFF_FFFF != 0));
        cv.draw_text("MMMM", &font, all, WHITE, TextAlign::Left);
        cv.fill_rounded_rect(all, 0.0, RED);
        assert!(cv.pixels().iter().all(|p| p & 0xFF_FFFF == 0xFF0000));
        assert!(cv.text_width("MMMM", &font) > cv.text_width("ii", &font));
    }
}
