use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateRectRgn, DeleteDC,
    DeleteObject, DrawTextW, SelectClipRgn, SelectObject, SetBkMode, SetTextColor, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
    SRCCOPY, TRANSPARENT,
};

use crate::ui::theme::{
    RectF, Rgba, COLOR_ACCENT_TEXT, COLOR_TEXT_PRIMARY, FEATHER_LOWER_VANE, FEATHER_QUILL_STEM,
    FEATHER_UPPER_VANE, FEATHER_VIEWBOX,
};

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
        let mut wide: Vec<u16> = family.encode_utf16().collect();
        wide.push(0);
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
                CLEARTYPE_QUALITY.0 as u32,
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

/// Zero-bloat 32-bit BGRA `DIBSection` software vector + ClearType GDI surface.
/// Eliminates `d2d1.dll`, `d3d10warp.dll`, `dwrite.dll`, and `icu.dll` (~13 MB private commit savings!)
/// and frees 100% of its pixel buffer the instant the window closes to tray.
pub struct SoftwareCanvas {
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    pixels: *mut u32,
    pub width_px: i32,
    pub height_px: i32,
    pub scale: f32,
    clip_px: RECT,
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
                    biHeight: -h, // Top-down BGRA scanlines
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

            Some(Self {
                mem_dc,
                dib,
                old_obj,
                pixels: bits as *mut u32,
                width_px: w,
                height_px: h,
                scale,
                clip_px: RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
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

    #[inline]
    fn pixel_slice_mut(&mut self) -> &mut [u32] {
        let len = (self.width_px as usize) * (self.height_px as usize);
        unsafe { std::slice::from_raw_parts_mut(self.pixels, len) }
    }

    pub fn clear(&mut self, color: Rgba) {
        self.reset_clip();
        let packed = color.to_bgra_u32();
        self.pixel_slice_mut().fill(packed);
    }

    pub fn set_clip(&mut self, rect_logical: RectF) {
        let left = ((rect_logical.left * self.scale).floor() as i32).clamp(0, self.width_px);
        let top = ((rect_logical.top * self.scale).floor() as i32).clamp(0, self.height_px);
        let right = ((rect_logical.right * self.scale).ceil() as i32).clamp(left, self.width_px);
        let bottom = ((rect_logical.bottom * self.scale).ceil() as i32).clamp(top, self.height_px);
        self.clip_px = RECT {
            left,
            top,
            right,
            bottom,
        };
        unsafe {
            let rgn = CreateRectRgn(left, top, right, bottom);
            let _ = SelectClipRgn(self.mem_dc, rgn);
            if !rgn.is_invalid() {
                let _ = DeleteObject(rgn);
            }
        }
    }

    pub fn reset_clip(&mut self) {
        self.clip_px = RECT {
            left: 0,
            top: 0,
            right: self.width_px,
            bottom: self.height_px,
        };
        unsafe {
            let _ = SelectClipRgn(self.mem_dc, None);
        }
    }

    fn clipped_bounds(&self, l: f32, t: f32, r: f32, b: f32, pad_px: i32) -> (i32, i32, i32, i32) {
        let x0 = ((l * self.scale).floor() as i32 - pad_px).max(self.clip_px.left);
        let y0 = ((t * self.scale).floor() as i32 - pad_px).max(self.clip_px.top);
        let x1 = ((r * self.scale).ceil() as i32 + pad_px).min(self.clip_px.right);
        let y1 = ((b * self.scale).ceil() as i32 + pad_px).min(self.clip_px.bottom);
        (x0, y0, x1, y1)
    }

    pub fn fill_rounded_rect(&mut self, rect: RectF, radius_logical: f32, color: Rgba) {
        if color.a == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let (x0, y0, x1, y1) =
            self.clipped_bounds(rect.left, rect.top, rect.right, rect.bottom, 2);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let s = self.scale;
        let cx = (rect.left + rect.right) * 0.5 * s;
        let cy = (rect.top + rect.bottom) * 0.5 * s;
        let hw = (rect.right - rect.left) * 0.5 * s;
        let hh = (rect.bottom - rect.top) * 0.5 * s;
        let rad = (radius_logical * s).min(hw).min(hh).max(0.0);
        let inner_w = hw - rad;
        let inner_h = hh - rad;
        let stride = self.width_px as usize;
        let base_alpha = color.a as f32 / 255.0;
        let buf = self.pixel_slice_mut();

        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - cy).abs() - inner_h;
            let row_off = (py as usize) * stride;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - inner_w;
                let sdf = if dx > 0.0 && dy > 0.0 {
                    (dx * dx + dy * dy).sqrt() - rad
                } else {
                    dx.max(dy) - rad
                };
                if sdf >= 0.65 {
                    continue;
                }
                let cov = (0.5 - sdf).clamp(0.0, 1.0) * base_alpha;
                blend_pixel(&mut buf[row_off + px as usize], color.r, color.g, color.b, cov);
            }
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        rect: RectF,
        radius_logical: f32,
        thickness_logical: f32,
        color: Rgba,
    ) {
        if color.a == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let (x0, y0, x1, y1) =
            self.clipped_bounds(rect.left, rect.top, rect.right, rect.bottom, 3);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let s = self.scale;
        let cx = (rect.left + rect.right) * 0.5 * s;
        let cy = (rect.top + rect.bottom) * 0.5 * s;
        let hw = (rect.right - rect.left) * 0.5 * s;
        let hh = (rect.bottom - rect.top) * 0.5 * s;
        let rad = (radius_logical * s).min(hw).min(hh).max(0.0);
        let inner_w = hw - rad;
        let inner_h = hh - rad;
        let half_t = (thickness_logical * s * 0.5).max(0.5);
        let stride = self.width_px as usize;
        let base_alpha = color.a as f32 / 255.0;
        let buf = self.pixel_slice_mut();

        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - cy).abs() - inner_h;
            let row_off = (py as usize) * stride;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - inner_w;
                // Skip interior far from the 1px border!
                if dx < -rad - half_t - 1.0 && dy < -rad - half_t - 1.0 {
                    continue;
                }
                let sdf = if dx > 0.0 && dy > 0.0 {
                    (dx * dx + dy * dy).sqrt() - rad
                } else {
                    dx.max(dy) - rad
                };
                let ring_dist = sdf.abs() - half_t;
                if ring_dist >= 0.65 {
                    continue;
                }
                let cov = (0.5 - ring_dist).clamp(0.0, 1.0) * base_alpha;
                blend_pixel(&mut buf[row_off + px as usize], color.r, color.g, color.b, cov);
            }
        }
    }

    /// Fused single-pass rounded card + cursor-tracking radial electric cobalt surface halo & border light.
    pub fn draw_glow_card(
        &mut self,
        rect: RectF,
        radius_logical: f32,
        surface: Rgba,
        border: Rgba,
        cursor_logical: Option<(f32, f32)>,
    ) {
        let (x0, y0, x1, y1) =
            self.clipped_bounds(rect.left, rect.top, rect.right, rect.bottom, 2);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let s = self.scale;
        let cx = (rect.left + rect.right) * 0.5 * s;
        let cy = (rect.top + rect.bottom) * 0.5 * s;
        let hw = (rect.right - rect.left) * 0.5 * s;
        let hh = (rect.bottom - rect.top) * 0.5 * s;
        let rad = (radius_logical * s).min(hw).min(hh).max(0.0);
        let inner_w = hw - rad;
        let inner_h = hh - rad;
        let half_border = (0.55 * s).max(0.5);

        let glow_params = cursor_logical.and_then(|(mx, my)| {
            let near_x = mx.clamp(rect.left, rect.right);
            let near_y = my.clamp(rect.top, rect.bottom);
            let d2 = (mx - near_x).powi(2) + (my - near_y).powi(2);
            if d2 < 260.0 * 260.0 {
                Some((
                    mx * s,
                    my * s,
                    1.0 / (280.0 * s),
                    1.0 / (230.0 * s),
                ))
            } else {
                None
            }
        });

        let stride = self.width_px as usize;
        let buf = self.pixel_slice_mut();

        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let dy = (fy - cy).abs() - inner_h;
            let row_off = (py as usize) * stride;

            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let dx = (fx - cx).abs() - inner_w;
                let sdf = if dx > 0.0 && dy > 0.0 {
                    (dx * dx + dy * dy).sqrt() - rad
                } else {
                    dx.max(dy) - rad
                };
                if sdf >= 0.65 {
                    continue;
                }

                let outer_cov = (0.5 - sdf).clamp(0.0, 1.0);
                let border_cov = (0.5 - (sdf.abs() - half_border)).clamp(0.0, 1.0);

                let (mut r, mut g, mut b) = (
                    surface.r as f32,
                    surface.g as f32,
                    surface.b as f32,
                );

                if let Some((gmx, gmy, inv_fill_r, inv_border_r)) = glow_params {
                    let gdx = fx - gmx;
                    let gdy = fy - gmy;
                    let gdist = (gdx * gdx + gdy * gdy).sqrt();

                    // Soft radial electric cobalt surface halo (`#0047FF` @ 16% peak)
                    let ft = (1.0 - gdist * inv_fill_r).max(0.0);
                    if ft > 0.0 {
                        let ha = 0.16 * ft * ft;
                        r += (0.0 - r) * ha;
                        g += (71.0 - g) * ha;
                        b += (255.0 - b) * ha;
                    }

                    // Cursor-lit 1px cobalt border stroke (`#2B6BFF` -> `#23252B`)
                    if border_cov > 0.0 {
                        let bt = (1.0 - gdist * inv_border_r).max(0.0);
                        let bw = bt * bt;
                        let br_r = border.r as f32 + (0x2B as f32 - border.r as f32) * bw;
                        let br_g = border.g as f32 + (0x6B as f32 - border.g as f32) * bw;
                        let br_b = border.b as f32 + (0xFF as f32 - border.b as f32) * bw;
                        r += (br_r - r) * border_cov;
                        g += (br_g - g) * border_cov;
                        b += (br_b - b) * border_cov;
                    }
                } else if border_cov > 0.0 {
                    r += (border.r as f32 - r) * border_cov;
                    g += (border.g as f32 - g) * border_cov;
                    b += (border.b as f32 - b) * border_cov;
                }

                blend_pixel(
                    &mut buf[row_off + px as usize],
                    r as u8,
                    g as u8,
                    b as u8,
                    outer_cov,
                );
            }
        }
    }

    pub fn fill_circle(&mut self, cx_l: f32, cy_l: f32, radius_l: f32, color: Rgba) {
        if color.a == 0 || radius_l <= 0.0 {
            return;
        }
        let (x0, y0, x1, y1) = self.clipped_bounds(
            cx_l - radius_l,
            cy_l - radius_l,
            cx_l + radius_l,
            cy_l + radius_l,
            2,
        );
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let s = self.scale;
        let cx = cx_l * s;
        let cy = cy_l * s;
        let rad = radius_l * s;
        let base_alpha = color.a as f32 / 255.0;
        let stride = self.width_px as usize;
        let buf = self.pixel_slice_mut();

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            let row_off = (py as usize) * stride;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let sdf = (dx * dx + dy * dy).sqrt() - rad;
                if sdf >= 0.65 {
                    continue;
                }
                let cov = (0.5 - sdf).clamp(0.0, 1.0) * base_alpha;
                blend_pixel(&mut buf[row_off + px as usize], color.r, color.g, color.b, cov);
            }
        }
    }

    pub fn stroke_circle(
        &mut self,
        cx_l: f32,
        cy_l: f32,
        radius_l: f32,
        thickness_l: f32,
        color: Rgba,
    ) {
        if color.a == 0 || radius_l <= 0.0 {
            return;
        }
        let pad_l = radius_l + thickness_l;
        let (x0, y0, x1, y1) = self.clipped_bounds(
            cx_l - pad_l,
            cy_l - pad_l,
            cx_l + pad_l,
            cy_l + pad_l,
            2,
        );
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let s = self.scale;
        let cx = cx_l * s;
        let cy = cy_l * s;
        let rad = radius_l * s;
        let half_t = (thickness_l * s * 0.5).max(0.5);
        let base_alpha = color.a as f32 / 255.0;
        let stride = self.width_px as usize;
        let buf = self.pixel_slice_mut();

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            let row_off = (py as usize) * stride;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let ring_sdf = (dist - rad).abs() - half_t;
                if ring_sdf >= 0.65 {
                    continue;
                }
                let cov = (0.5 - ring_sdf).clamp(0.0, 1.0) * base_alpha;
                blend_pixel(&mut buf[row_off + px as usize], color.r, color.g, color.b, cov);
            }
        }
    }

    pub fn draw_line(
        &mut self,
        x0_l: f32,
        y0_l: f32,
        x1_l: f32,
        y1_l: f32,
        thickness_l: f32,
        color: Rgba,
    ) {
        if color.a == 0 {
            return;
        }
        let min_x = x0_l.min(x1_l);
        let min_y = y0_l.min(y1_l);
        let max_x = x0_l.max(x1_l);
        let max_y = y0_l.max(y1_l);
        let (bx0, by0, bx1, by1) = self.clipped_bounds(min_x, min_y, max_x, max_y, 3);
        if bx0 >= bx1 || by0 >= by1 {
            return;
        }

        let s = self.scale;
        let ax = x0_l * s;
        let ay = y0_l * s;
        let vx = (x1_l - x0_l) * s;
        let vy = (y1_l - y0_l) * s;
        let len_sq = (vx * vx + vy * vy).max(1e-5);
        let half_t = (thickness_l * s * 0.5).max(0.5);
        let base_alpha = color.a as f32 / 255.0;
        let stride = self.width_px as usize;
        let buf = self.pixel_slice_mut();

        for py in by0..by1 {
            let fy = py as f32 + 0.5;
            let row_off = (py as usize) * stride;
            for px in bx0..bx1 {
                let fx = px as f32 + 0.5;
                let t = (((fx - ax) * vx + (fy - ay) * vy) / len_sq).clamp(0.0, 1.0);
                let proj_x = ax + t * vx;
                let proj_y = ay + t * vy;
                let d = ((fx - proj_x).powi(2) + (fy - proj_y).powi(2)).sqrt() - half_t;
                if d >= 0.65 {
                    continue;
                }
                let cov = (0.5 - d).clamp(0.0, 1.0) * base_alpha;
                blend_pixel(&mut buf[row_off + px as usize], color.r, color.g, color.b, cov);
            }
        }
    }

    /// Draws the original LogiFeather minimal feather icon inside `box_rect`.
    pub fn draw_feather_mark(&mut self, box_rect: RectF) {
        self.fill_polygon_4x(
            FEATHER_UPPER_VANE,
            FEATHER_VIEWBOX,
            FEATHER_VIEWBOX,
            box_rect,
            COLOR_TEXT_PRIMARY,
        );
        self.fill_polygon_4x(
            FEATHER_LOWER_VANE,
            FEATHER_VIEWBOX,
            FEATHER_VIEWBOX,
            box_rect,
            COLOR_ACCENT_TEXT,
        );
        let (p0, p1) = FEATHER_QUILL_STEM;
        let sx = box_rect.width() / FEATHER_VIEWBOX;
        let sy = box_rect.height() / FEATHER_VIEWBOX;
        self.draw_line(
            box_rect.left + p0.0 * sx,
            box_rect.top + p0.1 * sy,
            box_rect.left + p1.0 * sx,
            box_rect.top + p1.1 * sy,
            1.45,
            COLOR_TEXT_PRIMARY,
        );
    }

    pub fn fill_polygon_4x(
        &mut self,
        poly: &[(f32, f32)],
        view_w: f32,
        view_h: f32,
        dest: RectF,
        color: Rgba,
    ) {
        let (x0, y0, x1, y1) =
            self.clipped_bounds(dest.left, dest.top, dest.right, dest.bottom, 2);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let s = self.scale;
        let dl = dest.left * s;
        let dt = dest.top * s;
        let dw = (dest.width() * s).max(1.0);
        let dh = (dest.height() * s).max(1.0);
        let base_alpha = color.a as f32 / 255.0;
        let stride = self.width_px as usize;
        let buf = self.pixel_slice_mut();

        for py in y0..y1 {
            let row_off = (py as usize) * stride;
            for px in x0..x1 {
                let mut hits = 0u32;
                for sy_i in 0..4 {
                    let fy = py as f32 + (sy_i as f32 + 0.5) * 0.25;
                    let ly = ((fy - dt) / dh) * view_h;
                    for sx_i in 0..4 {
                        let fx = px as f32 + (sx_i as f32 + 0.5) * 0.25;
                        let lx = ((fx - dl) / dw) * view_w;
                        if point_in_polygon(lx, ly, poly) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    let cov = (hits as f32 / 16.0) * base_alpha;
                    blend_pixel(&mut buf[row_off + px as usize], color.r, color.g, color.b, cov);
                }
            }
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
        if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let s = self.scale;
        let mut rc = RECT {
            left: (rect.left * s).round() as i32,
            top: (rect.top * s).round() as i32,
            right: (rect.right * s).round() as i32,
            bottom: (rect.bottom * s).round() as i32,
        };
        if rc.bottom <= self.clip_px.top || rc.top >= self.clip_px.bottom {
            return;
        }
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let align_flag = match align {
            TextAlign::Left => DT_LEFT,
            TextAlign::Center => DT_CENTER,
            TextAlign::Right => DT_RIGHT,
        };
        unsafe {
            let prev_font = SelectObject(self.mem_dc, font.0);
            let _ = SetTextColor(self.mem_dc, COLORREF(color.to_colorref_u32()));
            let _ = DrawTextW(
                self.mem_dc,
                &mut wide,
                &mut rc,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align_flag,
            );
            let _ = SelectObject(self.mem_dc, prev_font);
        }
    }

    pub fn present(&self, target_hdc: HDC) {
        unsafe {
            let _ = BitBlt(
                target_hdc,
                0,
                0,
                self.width_px,
                self.height_px,
                self.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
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
    let db = (cur & 0xFF) as f32;
    let dg = ((cur >> 8) & 0xFF) as f32;
    let dr = ((cur >> 16) & 0xFF) as f32;
    let inv = 1.0 - alpha;
    let nr = (dr * inv + (sr as f32) * alpha) as u32;
    let ng = (dg * inv + (sg as f32) * alpha) as u32;
    let nb = (db * inv + (sb as f32) * alpha) as u32;
    *dst = 0xFF00_0000 | (nr << 16) | (ng << 8) | nb;
}

pub fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersect =
            ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}
