use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn hex(rgb: u32) -> Self {
        Self::hex_alpha(rgb, 255)
    }

    pub const fn hex_alpha(rgb: u32, a: u8) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
            a,
        }
    }

    pub const fn from_rgb(rgb: [u8; 3], a: u8) -> Self {
        Self {
            r: rgb[0],
            g: rgb[1],
            b: rgb[2],
            a,
        }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// `t` = 0 gives `self` and 1 gives `other`.
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let blend = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Self {
            r: blend(self.r, other.r),
            g: blend(self.g, other.g),
            b: blend(self.b, other.b),
            a: blend(self.a, other.a),
        }
    }

    pub const fn to_bgra_u32(self) -> u32 {
        ((self.a as u32) << 24)
            | ((self.r as u32) << 16)
            | ((self.g as u32) << 8)
            | (self.b as u32)
    }

    pub const fn to_colorref_u32(self) -> u32 {
        ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x, y, x + w, y + h)
    }

    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.left + dx,
            self.top + dy,
            self.right - dx,
            self.bottom - dy,
        )
    }

    pub fn intersect(&self, other: &Self) -> Self {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        Self::new(
            left,
            top,
            self.right.min(other.right).max(left),
            self.bottom.min(other.bottom).max(top),
        )
    }

    pub fn center(&self) -> (f32, f32) {
        (
            (self.left + self.right) * 0.5,
            (self.top + self.bottom) * 0.5,
        )
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn width(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }
}

// ---------------------------------------------------------------------------
// Dark Obsidian & Electric Cobalt Color Palette
// ---------------------------------------------------------------------------
pub const COLOR_BG: Rgba = Rgba::hex(0x000000);
pub const COLOR_SURFACE: Rgba = Rgba::hex(0x0F1013);
pub const COLOR_SURFACE_RAISED: Rgba = Rgba::hex(0x17191D);
pub const COLOR_SURFACE_HOVER: Rgba = Rgba::hex(0x1E2128);
pub const COLOR_BORDER: Rgba = Rgba::hex(0x23252B);

pub const COLOR_TEXT_PRIMARY: Rgba = Rgba::hex(0xF5F5F7);
pub const COLOR_TEXT_SECONDARY: Rgba = Rgba::hex(0xA1A1A6);
pub const COLOR_TEXT_TERTIARY: Rgba = Rgba::hex(0x6E6E73);

pub const COLOR_ACCENT: Rgba = Rgba::hex(0x0047FF);
pub const COLOR_ACCENT_TEXT: Rgba = Rgba::hex(0x5B8CFF);
pub const COLOR_ACCENT_HOVER: Rgba = Rgba::hex(0x1A5CFF);
pub const COLOR_ACCENT_SOFT: Rgba = Rgba::hex_alpha(0x0047FF, 46); // ~0.18 alpha
pub const COLOR_ACCENT_RING: Rgba = Rgba::hex_alpha(0x0047FF, 56); // ~0.22 alpha

pub const COLOR_SUCCESS: Rgba = Rgba::hex(0x34C759);
pub const COLOR_WARNING: Rgba = Rgba::hex(0xFFB020);
pub const COLOR_ERROR: Rgba = Rgba::hex(0xFF6B6B);

pub const CARD_RADIUS: f32 = 16.0;
pub const PILL_RADIUS: f32 = 999.0;

/// Colors given to new DPI stages, in order.
pub const STAGE_COLORS: [[u8; 3]; 5] = [
    [0x00, 0x47, 0xFF],
    [0x34, 0xC7, 0x59],
    [0xFF, 0x9F, 0x0A],
    [0xFF, 0x45, 0x3A],
    [0x7C, 0x3A, 0xED],
];

/// Hue in degrees, saturation and value from 0 to 1.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let channel = |n: f32| {
        let k = (n + h / 60.0).rem_euclid(6.0);
        let f = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (f * 255.0).round() as u8
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

pub fn rgb_to_hsv([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    let h = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { delta / max }, max)
}

pub fn hex_color([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// Curated hardware RGB presets led by Electric Cobalt.
pub const RGB_SWATCH_PRESETS: &[(&str, [u8; 3])] = &[
    ("Electric Cobalt", [0x00, 0x47, 0xFF]),
    ("Pure Ice", [0xF5, 0xF5, 0xF7]),
    ("Cyber Mint", [0x34, 0xC7, 0x59]),
    ("Glacier Cyan", [0x00, 0xD4, 0xFF]),
    ("Vivid Violet", [0x7C, 0x3A, 0xED]),
    ("Solar Amber", [0xFF, 0x9F, 0x0A]),
    ("Signal Crimson", [0xFF, 0x45, 0x3A]),
    ("Neon Rose", [0xFF, 0x2D, 0x55]),
];

/// Original LogiFeather vector feather silhouette in normalized `24 x 24` coordinate space.
pub const FEATHER_VIEWBOX: f32 = 24.0;
pub const FEATHER_UPPER_VANE: &[(f32, f32)] = &[
    (4.2, 17.6),
    (6.8, 10.2),
    (13.2, 4.4),
    (21.8, 2.0),
    (16.6, 9.2),
    (10.2, 14.8),
];
pub const FEATHER_LOWER_VANE: &[(f32, f32)] = &[
    (6.4, 18.4),
    (11.4, 15.0),
    (17.2, 9.8),
    (20.4, 6.2),
    (17.6, 13.4),
    (12.2, 18.0),
];
pub const FEATHER_QUILL_STEM: ((f32, f32), (f32, f32)) = ((2.4, 21.6), (14.6, 9.4));

/// Queries current process Private Usage (`PrivateMemorySize64`) and Working Set in megabytes.
pub fn current_memory_stats_mb() -> (f64, f64) {
    unsafe {
        let proc: HANDLE = GetCurrentProcess();
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(
            proc,
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        )
        .as_bool()
        {
            let private_mb = counters.PrivateUsage as f64 / (1024.0 * 1024.0);
            let ws_mb = counters.WorkingSetSize as f64 / (1024.0 * 1024.0);
            (private_mb, ws_mb)
        } else {
            (0.0, 0.0)
        }
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetProcessHeap() -> HANDLE;
    fn HeapCompact(h_heap: HANDLE, dw_flags: u32) -> usize;
    fn SetProcessWorkingSetSize(
        h_process: HANDLE,
        dw_minimum_working_set_size: usize,
        dw_maximum_working_set_size: usize,
    ) -> i32;
}

/// Releases unused GUI heap blocks and trims the process working set immediately when closing to tray.
pub fn trim_working_set_to_tray() {
    unsafe {
        let heap = GetProcessHeap();
        if !heap.is_invalid() {
            let _ = HeapCompact(heap, 0);
        }
        let proc = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
        let _ = K32EmptyWorkingSet(proc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_convert_both_ways() {
        for &(_, rgb) in RGB_SWATCH_PRESETS {
            let (h, s, v) = rgb_to_hsv(rgb);
            let back = hsv_to_rgb(h, s, v);
            assert!(rgb.iter().zip(back).all(|(a, b)| a.abs_diff(b) <= 1), "{rgb:?}");
            assert_eq!(parse_hex_color(&hex_color(rgb)), Some(rgb));
        }
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(hsv_to_rgb(360.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(parse_hex_color("12345"), None);
        assert_eq!(parse_hex_color("+12345"), None);
    }
}
