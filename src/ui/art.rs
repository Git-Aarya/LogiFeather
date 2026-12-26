//! Drawings of mice and keyboards.

use crate::types::SilhouetteKind;
use crate::ui::canvas::{smooth_closed, SoftwareCanvas};
use crate::ui::theme::*;

const SHELL_TOP: Rgba = Rgba::hex(0x343844);
const SHELL_BOTTOM: Rgba = Rgba::hex(0x1A1C22);
const EDGE: Rgba = Rgba::hex(0x4A5060);
const SEAM: Rgba = Rgba::hex(0x0B0C0F);
const PART: Rgba = Rgba::hex(0x4B5162);

/// Outlines as fractions of the drawing, clockwise from the top.
const ERGO: &[(f32, f32)] = &[
    (0.60, 0.00),
    (0.80, 0.03),
    (0.93, 0.13),
    (0.97, 0.33),
    (0.97, 0.58),
    (0.91, 0.81),
    (0.76, 0.96),
    (0.53, 1.00),
    (0.29, 0.97),
    (0.10, 0.88),
    (0.02, 0.71),
    (0.03, 0.50),
    (0.06, 0.29),
    (0.17, 0.11),
    (0.37, 0.02),
];
const SYMMETRIC: &[(f32, f32)] = &[
    (0.50, 0.00),
    (0.73, 0.02),
    (0.87, 0.12),
    (0.90, 0.31),
    (0.87, 0.52),
    (0.91, 0.76),
    (0.79, 0.94),
    (0.50, 1.00),
    (0.21, 0.94),
    (0.09, 0.76),
    (0.13, 0.52),
    (0.10, 0.31),
    (0.13, 0.12),
    (0.27, 0.02),
];

pub fn is_keyboard(kind: SilhouetteKind) -> bool {
    matches!(
        kind,
        SilhouetteKind::FullKeyboard | SilhouetteKind::TklKeyboard | SilhouetteKind::CompactKeyboard
    )
}

/// Draws a mouse seen from above. Hotspot fractions refer to the same rectangle.
pub fn draw_mouse(cv: &mut SoftwareCanvas, kind: SilhouetteKind, area: RectF) {
    let at = |x: f32, y: f32| (area.left + x * area.width(), area.top + y * area.height());
    let ergo = matches!(kind, SilhouetteKind::ErgoMouse | SilhouetteKind::Trackball);
    let anchors = if ergo { ERGO } else { SYMMETRIC };
    let outline: Vec<_> = smooth_closed(anchors)
        .into_iter()
        .map(|(x, y)| at(x, y))
        .collect();
    cv.fill_path(&outline, SHELL_TOP, SHELL_BOTTOM);
    cv.stroke_path(&outline, 1.4, EDGE);
    cv.stroke_path(&[outline[outline.len() - 1], outline[0]], 1.4, EDGE);

    let curve = |points: &[(f32, f32)]| -> Vec<(f32, f32)> {
        let closed = smooth_closed(points);
        // Leave out the part that returns to the start.
        let keep = closed.len() - closed.len() / points.len();
        closed[..keep].iter().map(|&(x, y)| at(x, y)).collect()
    };
    let wheel_x = if ergo { 0.60 } else { 0.5 };
    if ergo {
        // Edge between the thumb rest and the palm.
        let thumb = curve(&[(0.31, 0.04), (0.33, 0.25), (0.35, 0.50), (0.31, 0.75), (0.25, 0.95)]);
        cv.stroke_path(&thumb, 1.6, SEAM);
        let front = curve(&[(0.35, 0.47), (0.55, 0.51), (0.78, 0.49), (0.96, 0.44)]);
        cv.stroke_path(&front, 1.4, SEAM);
    } else {
        let front = curve(&[(0.13, 0.42), (0.35, 0.47), (0.65, 0.47), (0.87, 0.42)]);
        cv.stroke_path(&front, 1.4, SEAM);
    }
    let (sx, sy) = at(wheel_x, 0.01);
    let (_, ey) = at(wheel_x, 0.48);
    cv.draw_line(sx, sy, sx, ey, 1.4, SEAM);

    let mut part = |x: f32, y: f32, w: f32, h: f32, color: Rgba| {
        let (cx, cy) = at(x, y);
        let (w, h) = (w * area.width(), h * area.height());
        let rect = RectF::xywh(cx - w * 0.5, cy - h * 0.5, w, h);
        let radius = w.min(h) * 0.5;
        cv.fill_rounded_rect(rect.inset(-2.0, -2.0), radius + 2.0, SEAM);
        cv.fill_rounded_rect(rect, radius, color);
        rect
    };
    let wheel = part(wheel_x, 0.21, 0.09, 0.15, PART);
    let mut ridged = vec![wheel];
    match kind {
        SilhouetteKind::ErgoMouse => {
            part(wheel_x, 0.36, 0.08, 0.05, PART);
            ridged.push(part(0.29, 0.40, 0.055, 0.14, PART));
            part(0.16, 0.41, 0.05, 0.10, PART);
            part(0.14, 0.55, 0.05, 0.10, PART);
        }
        SilhouetteKind::Trackball => {
            let (x, y) = at(0.22, 0.42);
            let r = area.width() * 0.17;
            cv.fill_circle(x, y, r + 3.0, SEAM);
            cv.fill_circle(x, y, r, PART);
            cv.fill_circle(x - r * 0.3, y - r * 0.3, r * 0.3, Rgba::hex(0x6A7186));
        }
        _ => {
            part(0.5, 0.37, 0.09, 0.05, PART);
            part(0.13, 0.41, 0.045, 0.11, PART);
            part(0.13, 0.55, 0.045, 0.11, PART);
        }
    }
    for rect in ridged {
        let mut y = rect.top + 5.0;
        while y < rect.bottom - 3.0 {
            cv.draw_line(rect.left + 2.5, y, rect.right - 2.5, y, 1.0, SHELL_BOTTOM);
            y += 4.0;
        }
    }
}

/// Draws the keyboard case and returns the size of one key unit and the origin of the keys.
pub fn draw_case(
    cv: &mut SoftwareCanvas,
    kind: SilhouetteKind,
    x: f32,
    y: f32,
    w: f32,
) -> (f32, f32, f32, RectF) {
    const MARGIN: f32 = 9.0;
    let (columns, rows) = super::keys::size(kind);
    let unit = (w - 2.0 * MARGIN) / columns;
    let case = RectF::xywh(x, y, w, rows * unit + 2.0 * MARGIN);
    cv.fill_rounded_rect(case, 11.0, SHELL_BOTTOM);
    cv.stroke_rounded_rect(case, 11.0, 1.2, Rgba::hex(0x343844));
    (unit, x + MARGIN, y + MARGIN, case)
}
