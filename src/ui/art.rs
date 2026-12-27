//! High-craft hardware vector drawings for Logitech mice and keyboards.

use crate::types::SilhouetteKind;
use crate::ui::canvas::{smooth_closed, SoftwareCanvas};
use crate::ui::theme::*;

const SHELL_TOP: Rgba = Rgba::hex(0x343947);
const SHELL_BOTTOM: Rgba = Rgba::hex(0x181B22);
const SHELL_MID: Rgba = Rgba::hex(0x262A35);
const EDGE: Rgba = Rgba::hex(0x52596B);
const EDGE_SOFT: Rgba = Rgba::hex_alpha(0x70798F, 120);
const SEAM: Rgba = Rgba::hex(0x0B0C10);
const PART: Rgba = Rgba::hex(0x4F5668);
const METAL_LIGHT: Rgba = Rgba::hex(0x7E879C);
const METAL_DARK: Rgba = Rgba::hex(0x3B4150);
const RUBBER_PAD: Rgba = Rgba::hex(0x1E212A);
const SHADOW: Rgba = Rgba::hex_alpha(0x000000, 110);

/// Sculpted MX Master 4 top-down contour (asymmetric right-hand arch + smooth thumb wing).
const MX_MASTER_4: &[(f32, f32)] = &[
    (0.60, 0.00),
    (0.79, 0.025),
    (0.92, 0.12),
    (0.97, 0.30),
    (0.97, 0.56),
    (0.91, 0.80),
    (0.77, 0.955),
    (0.55, 1.00),
    (0.32, 0.97),
    (0.14, 0.89),
    (0.04, 0.76),
    (0.035, 0.58),
    (0.075, 0.40),
    (0.14, 0.22),
    (0.24, 0.09),
    (0.41, 0.02),
];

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

fn draw_mx_master_4(cv: &mut SoftwareCanvas, area: RectF) {
    let at = |x: f32, y: f32| (area.left + x * area.width(), area.top + y * area.height());
    let curve = |points: &[(f32, f32)]| -> Vec<(f32, f32)> {
        let closed = smooth_closed(points);
        let keep = closed.len() - closed.len() / points.len();
        closed[..keep].iter().map(|&(x, y)| at(x, y)).collect()
    };

    // Soft ambient shadow slightly below and right of the shell.
    let shadow_outline: Vec<_> = smooth_closed(MX_MASTER_4)
        .into_iter()
        .map(|(x, y)| {
            let (px, py) = at(x, y);
            (px + 4.0, py + 7.0)
        })
        .collect();
    cv.fill_path(&shadow_outline, SHADOW, Rgba::hex_alpha(0x000000, 40));

    // Main sculpted dark graphite body.
    let outline: Vec<_> = smooth_closed(MX_MASTER_4)
        .into_iter()
        .map(|(x, y)| at(x, y))
        .collect();
    cv.fill_path(&outline, SHELL_TOP, SHELL_BOTTOM);

    // Subtle inner palm-arch highlight giving depth & curvature.
    let crest: Vec<_> = smooth_closed(&[
        (0.60, 0.46),
        (0.82, 0.50),
        (0.87, 0.68),
        (0.76, 0.88),
        (0.54, 0.92),
        (0.39, 0.82),
        (0.38, 0.58),
    ])
    .into_iter()
    .map(|(x, y)| at(x, y))
    .collect();
    cv.fill_path(
        &crest,
        Rgba::hex_alpha(0x454B5C, 80),
        Rgba::hex_alpha(0x1E2129, 20),
    );

    // Sculpted left thumb-wing rubber Haptic Sense Panel zone.
    let thumb_wing: Vec<_> = smooth_closed(&[
        (0.28, 0.54),
        (0.31, 0.72),
        (0.27, 0.87),
        (0.13, 0.85),
        (0.06, 0.74),
        (0.07, 0.60),
    ])
    .into_iter()
    .map(|(x, y)| at(x, y))
    .collect();
    cv.fill_path(&thumb_wing, RUBBER_PAD, Rgba::hex(0x14171E));
    cv.stroke_path(&thumb_wing, 1.0, Rgba::hex_alpha(0x5B8CFF, 70));

    // Subtle tactile micro-dots across the Haptic Sense Panel (centered around 0.17, 0.70).
    for row in 0..4 {
        for col in 0..3 {
            let (dx, dy) = at(0.125 + col as f32 * 0.042, 0.645 + row as f32 * 0.036);
            cv.fill_circle(dx, dy, 1.15, Rgba::hex_alpha(0x6D768E, 145));
        }
    }

    // Precision shell contour & ergonomic panel seams.
    cv.stroke_path(&outline, 1.5, EDGE);
    cv.stroke_path(&[outline[outline.len() - 1], outline[0]], 1.5, EDGE);

    // Thumb-ridge seam separating the left thumb shelf from the upper palm & LMB paddle.
    let ridge = curve(&[
        (0.32, 0.05),
        (0.35, 0.24),
        (0.365, 0.48),
        (0.33, 0.74),
        (0.27, 0.94),
    ]);
    cv.stroke_path(&ridge, 1.6, SEAM);
    cv.stroke_path(
        &ridge
            .iter()
            .map(|&(px, py)| (px + 1.2, py))
            .collect::<Vec<_>>(),
        0.9,
        EDGE_SOFT,
    );

    // Front paddle seam across the top behind the Mode Shift button.
    let front_seam = curve(&[(0.36, 0.455), (0.58, 0.495), (0.80, 0.475), (0.96, 0.425)]);
    cv.stroke_path(&front_seam, 1.4, SEAM);

    // Left / Right main click center split line.
    let (sx, sy) = at(0.60, 0.01);
    let (_, ey) = at(0.60, 0.485);
    cv.draw_line(sx, sy, sx, ey, 1.5, SEAM);

    // Helper for recessed machined buttons and wheels.
    let recessed = |cv: &mut SoftwareCanvas, x: f32, y: f32, w: f32, h: f32, fill: Rgba, border: Rgba| {
        let (cx, cy) = at(x, y);
        let (w, h) = (w * area.width(), h * area.height());
        let rect = RectF::xywh(cx - w * 0.5, cy - h * 0.5, w, h);
        let radius = (w.min(h) * 0.48).min(8.0);
        cv.fill_rounded_rect(rect.inset(-1.8, -1.8), radius + 1.8, SEAM);
        cv.fill_rounded_rect(rect, radius, fill);
        cv.stroke_rounded_rect(rect, radius, 0.9, border);
        rect
    };

    // 1. Machined metallic MagSpeed Scroll Wheel (top center).
    let wheel = recessed(cv, 0.60, 0.21, 0.095, 0.165, METAL_DARK, METAL_LIGHT);
    let sheen = RectF::new(
        wheel.left + wheel.width() * 0.26,
        wheel.top + 2.0,
        wheel.left + wheel.width() * 0.56,
        wheel.bottom - 2.0,
    );
    cv.fill_rounded_rect(sheen, 3.0, Rgba::hex_alpha(0xB4BFD6, 95));
    let mut y = wheel.top + 4.5;
    while y < wheel.bottom - 3.0 {
        cv.draw_line(wheel.left + 2.0, y, wheel.right - 2.0, y, 0.9, SHELL_BOTTOM);
        y += 3.6;
    }

    // 2. SmartShift Wheel Mode Shift button right behind the MagSpeed wheel + subtle LED.
    recessed(cv, 0.60, 0.365, 0.072, 0.056, SHELL_MID, EDGE);
    let (led_x, led_y) = at(0.60, 0.432);
    cv.fill_circle(led_x, led_y, 2.0, Rgba::hex_alpha(0x34C759, 200));

    // 3. Horizontal metallic Thumbwheel along the upper inner thumb shelf.
    let thumbwheel = recessed(cv, 0.305, 0.43, 0.058, 0.145, METAL_DARK, METAL_LIGHT);
    let tw_sheen = RectF::new(
        thumbwheel.left + thumbwheel.width() * 0.25,
        thumbwheel.top + 2.0,
        thumbwheel.left + thumbwheel.width() * 0.58,
        thumbwheel.bottom - 2.0,
    );
    cv.fill_rounded_rect(tw_sheen, 2.0, Rgba::hex_alpha(0xB4BFD6, 85));
    let mut ty = thumbwheel.top + 4.0;
    while ty < thumbwheel.bottom - 3.0 {
        cv.draw_line(
            thumbwheel.left + 1.5,
            ty,
            thumbwheel.right - 1.5,
            ty,
            0.9,
            SHELL_BOTTOM,
        );
        ty += 3.5;
    }

    // 4. Three physically accurate left-side buttons in exact front-to-back order:
    //    Gesture Button (front, in front of Forward) -> Forward (middle) -> Back (rear).
    recessed(cv, 0.175, 0.28, 0.052, 0.088, PART, EDGE);
    recessed(cv, 0.155, 0.41, 0.050, 0.088, PART, EDGE);
    recessed(cv, 0.145, 0.54, 0.050, 0.088, PART, EDGE);
}

/// Draws a mouse seen from above. Hotspot fractions refer to the same rectangle.
pub fn draw_mouse(cv: &mut SoftwareCanvas, kind: SilhouetteKind, area: RectF) {
    if kind == SilhouetteKind::MxMaster4 {
        draw_mx_master_4(cv, area);
        return;
    }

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
        let keep = closed.len() - closed.len() / points.len();
        closed[..keep].iter().map(|&(x, y)| at(x, y)).collect()
    };
    let wheel_x = if ergo { 0.60 } else { 0.5 };
    if ergo {
        let thumb = curve(&[
            (0.31, 0.04),
            (0.33, 0.25),
            (0.35, 0.50),
            (0.31, 0.75),
            (0.25, 0.95),
        ]);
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
