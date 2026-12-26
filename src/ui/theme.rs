use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

pub const fn rgb_hex(hex: u32) -> D2D1_COLOR_F {
    rgba_hex(hex, 1.0)
}

pub const fn rgba_hex(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r, g, b, a: alpha }
}

pub fn rgb_bytes(rgb: [u8; 3], alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb[0] as f32 / 255.0,
        g: rgb[1] as f32 / 255.0,
        b: rgb[2] as f32 / 255.0,
        a: alpha,
    }
}

// ---------------------------------------------------------------------------
// Archytas Studio Design Tokens (from studio-site/app/globals.css)
// ---------------------------------------------------------------------------
pub const COLOR_BG: D2D1_COLOR_F = rgb_hex(0x000000);
pub const COLOR_SURFACE: D2D1_COLOR_F = rgb_hex(0x0F1013);
pub const COLOR_SURFACE_RAISED: D2D1_COLOR_F = rgb_hex(0x17191D);
pub const COLOR_SURFACE_HOVER: D2D1_COLOR_F = rgb_hex(0x1E2128);
pub const COLOR_BORDER: D2D1_COLOR_F = rgb_hex(0x23252B);
pub const COLOR_BORDER_SUBTLE: D2D1_COLOR_F = rgb_hex(0x191B20);

pub const COLOR_TEXT_PRIMARY: D2D1_COLOR_F = rgb_hex(0xF5F5F7);
pub const COLOR_TEXT_SECONDARY: D2D1_COLOR_F = rgb_hex(0xA1A1A6);
pub const COLOR_TEXT_TERTIARY: D2D1_COLOR_F = rgb_hex(0x6E6E73);

pub const COLOR_ACCENT: D2D1_COLOR_F = rgb_hex(0x0047FF);
pub const COLOR_ACCENT_TEXT: D2D1_COLOR_F = rgb_hex(0x5B8CFF);
pub const COLOR_ACCENT_HOVER: D2D1_COLOR_F = rgb_hex(0x1A5CFF);
pub const COLOR_ACCENT_SOFT: D2D1_COLOR_F = rgba_hex(0x0047FF, 0.18);
pub const COLOR_ACCENT_GLOW_INNER: D2D1_COLOR_F = rgba_hex(0x0047FF, 0.22);
pub const COLOR_ACCENT_LINE: D2D1_COLOR_F = rgba_hex(0x0047FF, 0.72);
pub const COLOR_TRANSPARENT_ACCENT: D2D1_COLOR_F = rgba_hex(0x0047FF, 0.0);

pub const COLOR_SUCCESS: D2D1_COLOR_F = rgb_hex(0x34C759);
pub const COLOR_SUCCESS_SOFT: D2D1_COLOR_F = rgba_hex(0x34C759, 0.16);
pub const COLOR_WARNING: D2D1_COLOR_F = rgb_hex(0xFFB020);
pub const COLOR_ERROR: D2D1_COLOR_F = rgb_hex(0xFF6B6B);
pub const COLOR_ERROR_SOFT: D2D1_COLOR_F = rgba_hex(0xFF6B6B, 0.16);

pub const CARD_RADIUS: f32 = 16.0;
pub const PILL_RADIUS: f32 = 999.0;

/// Curated RGB hardware presets led by Archytas Electric Cobalt.
pub const RGB_SWATCH_PRESETS: &[(&str, [u8; 3])] = &[
    ("Archytas Cobalt", [0x00, 0x47, 0xFF]),
    ("Pure Ice", [0xF5, 0xF5, 0xF7]),
    ("Cyber Mint", [0x34, 0xC7, 0x59]),
    ("Glacier Cyan", [0x00, 0xD4, 0xFF]),
    ("Electric Violet", [0x7C, 0x3A, 0xED]),
    ("Solar Amber", [0xFF, 0x9F, 0x0A]),
    ("Signal Crimson", [0xFF, 0x45, 0x3A]),
    ("Stealth Rose", [0xFF, 0x2D, 0x55]),
];

/// Exact Archytas origami 3-facet polygons normalized in `1738 x 508` coordinate space.
pub const LOGO_VIEWBOX_W: f32 = 1738.0;
pub const LOGO_VIEWBOX_H: f32 = 508.0;
pub const LOGO_LEFT_WING: &[(f32, f32)] = &[
    (0.0, 0.0),
    (399.0, 0.0),
    (704.0, 490.0),
    (396.0, 252.0),
];
pub const LOGO_CENTER_BODY: &[(f32, f32)] = &[
    (427.0, 0.0),
    (642.0, 0.0),
    (1312.0, 337.0),
    (744.0, 508.0),
];
pub const LOGO_RIGHT_WING: &[(f32, f32)] = &[
    (1737.0, 0.0),
    (1339.0, 323.0),
    (1015.0, 161.0),
];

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

/// Releases unused GUI / D2D heap blocks & page cache back to the OS right after closing the flyout window to tray.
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
