use std::collections::HashSet;
use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, SetMenuDefaultItem, TrackPopupMenu, HICON, ICONINFO,
    MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

use crate::config::AppConfig;
use crate::types::{
    DeviceSnapshot, DpiProfile, HardwareCommand, OnboardMode, RgbEffectKind, WheelMode,
};
use crate::ui::canvas::point_in_polygon;
use crate::ui::theme::{
    FEATHER_LOWER_VANE, FEATHER_QUILL_STEM, FEATHER_UPPER_VANE, FEATHER_VIEWBOX,
};

pub const WM_TRAY_CALLBACK: u32 = 0x8000 + 41;
const TRAY_ICON_UID: u32 = 1;

#[derive(Debug, Clone)]
pub enum TrayMenuAction {
    ToggleWindow,
    OpenActionsRing,
    /// Runs on the device without being remembered.
    Hardware(HardwareCommand),
    /// Runs on the device and is stored in its saved settings.
    SaveHardware(String, HardwareCommand),
    ToggleRemapping,
    ToggleStartWithWindows,
    OpenConfigFile,
    RefreshDevices,
    Quit,
}

pub struct SystemTray {
    hwnd: HWND,
    current_icon: HICON,
    added: bool,
    low_battery_alerted: HashSet<String>,
}

impl SystemTray {
    pub fn new(hwnd: HWND, snapshots: &[DeviceSnapshot]) -> Self {
        let icon = render_feather_tray_icon(snapshots);
        let mut tray = Self {
            hwnd,
            current_icon: icon,
            added: false,
            low_battery_alerted: HashSet::new(),
        };
        tray.add_or_update(snapshots);
        tray
    }

    /// Shows the current state. Returns whether the battery of a device has just become low.
    pub fn update(&mut self, snapshots: &[DeviceSnapshot], config: &AppConfig) -> bool {
        let new_icon = render_feather_tray_icon(snapshots);
        let old_icon = self.current_icon;
        self.current_icon = new_icon;
        self.add_or_update(snapshots);
        if !old_icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(old_icon);
            }
        }

        let threshold = config.general.low_battery_threshold;
        let mut newly_low = false;
        for dev in snapshots.iter().filter(|d| d.online) {
            let Some(battery) = &dev.battery else {
                continue;
            };
            let level = battery.percentage;
            if battery.charging.is_charging() || level > threshold.saturating_add(5) {
                self.low_battery_alerted.remove(&dev.id);
            } else if level <= threshold && self.low_battery_alerted.insert(dev.id.clone()) {
                newly_low = true;
                if config.general.low_battery_notifications {
                    self.show_low_battery_toast(&dev.name, level);
                }
            }
        }
        newly_low
    }

    fn add_or_update(&mut self, snapshots: &[DeviceSnapshot]) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: self.current_icon,
            ..Default::default()
        };

        let tooltip = build_tray_tooltip(snapshots);
        copy_wide_fixed(&tooltip, &mut nid.szTip);

        unsafe {
            if !self.added {
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);
                self.added = true;
            } else {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
    }

    pub fn show_low_battery_toast(&self, device_name: &str, pct: u8) {
        if !self.added {
            return;
        }
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_UID,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_WARNING,
            ..Default::default()
        };
        let title = format!("Low Battery — {device_name}");
        let body = format!("{device_name} is at {pct}% battery. Charge it or replace the battery soon.");
        copy_wide_fixed(&title, &mut nid.szInfoTitle);
        copy_wide_fixed(&body, &mut nid.szInfo);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }
}

/// The menu label, whether it is ticked, and the command of every pointer speed of a device.
fn dpi_items(device: &DeviceSnapshot) -> Vec<(String, bool, HardwareCommand)> {
    let device_id = &device.id;
    let label = |dpi: u16| format!("   DPI: {dpi}");
    if let Some(profile) = &device.dpi_profile {
        let command = |active_stage| HardwareCommand::SetDpiProfile {
            device_id: device_id.clone(),
            profile: DpiProfile {
                active_stage,
                ..profile.clone()
            },
        };
        let stages = profile.stages.iter().enumerate();
        return stages
            .map(|(i, stage)| (label(stage.dpi_x), i == profile.active_stage, command(i)))
            .collect();
    }
    let Some(state) = &device.dpi else {
        return Vec::new();
    };
    let command = |dpi| HardwareCommand::SetDpi {
        device_id: device_id.clone(),
        dpi,
    };
    let presets = state.presets.iter();
    presets
        .map(|&dpi| (label(dpi), dpi == state.current_dpi, command(dpi)))
        .collect()
}

pub fn show_tray_context_menu(
    hwnd: HWND,
    snapshots: &[DeviceSnapshot],
    config: &AppConfig,
    startup_registered: bool,
) -> Option<TrayMenuAction> {
    unsafe {
            let menu = CreatePopupMenu().ok()?;
            let mut actions: Vec<(usize, TrayMenuAction)> = Vec::new();
            let mut next_id = 100usize;

            let mut push_item = |flags, label: &str, act: Option<TrayMenuAction>| {
                let id = if let Some(a) = act {
                    let cur = next_id;
                    next_id += 1;
                    actions.push((cur, a));
                    cur
                } else {
                    0
                };
                let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
                let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
                id
            };

            let open_id = push_item(
                MF_STRING,
                "Open LogiFeather",
                Some(TrayMenuAction::ToggleWindow),
            );
            let _ = SetMenuDefaultItem(menu, open_id as u32, 0);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

            if snapshots.is_empty() {
                push_item(
                    MF_STRING | MF_DISABLED | MF_GRAYED,
                    "No Logitech HID++ / BLE devices detected",
                    None,
                );
            } else {
                for dev in snapshots {
                    let status_str = if !dev.online {
                        "Asleep".to_string()
                    } else if let Some(bat) = &dev.battery {
                        let bolt = if bat.charging.is_charging() { " ⚡" } else { "" };
                        format!("{}%{bolt}", bat.percentage)
                    } else {
                        "Connected".to_string()
                    };
                    let header = format!(
                        "{} — {}  [{}]",
                        dev.name,
                        status_str,
                        dev.transport.badge_label()
                    );
                    push_item(MF_STRING | MF_DISABLED | MF_GRAYED, &header, None);

                    if dev.online {
                        for (label, current, command) in dpi_items(dev) {
                            let flag = if current {
                                MF_STRING | MF_CHECKED
                            } else {
                                MF_STRING | MF_UNCHECKED
                            };
                            let save = TrayMenuAction::SaveHardware(dev.id.clone(), command);
                            push_item(flag, &label, Some(save));
                        }

                        if let Some(ss) = &dev.smartshift {
                            let next_mode = match ss.wheel_mode {
                                WheelMode::Ratchet => WheelMode::FreeSpin,
                                WheelMode::FreeSpin => WheelMode::Ratchet,
                            };
                            push_item(
                                MF_STRING,
                                &format!(
                                    "   MagSpeed: {} (Switch to {})",
                                    ss.wheel_mode.label(),
                                    next_mode.label()
                                ),
                                Some(TrayMenuAction::SaveHardware(
                                    dev.id.clone(),
                                    HardwareCommand::SetSmartShift {
                                        device_id: dev.id.clone(),
                                        mode: next_mode,
                                        auto_disengage: ss.auto_disengage,
                                        threshold: ss.threshold,
                                    },
                                )),
                            );
                        }

                        if dev.lighting.is_some() {
                            use RgbEffectKind::{Off, Static};
                            for (name, effect, rgb) in [
                                ("Cobalt", Static, [0x00, 0x47, 0xFF]),
                                ("White", Static, [0xF5, 0xF5, 0xF7]),
                                ("Off", Off, [0x00, 0x00, 0x00]),
                            ] {
                                let command = HardwareCommand::SetLighting {
                                    device_id: dev.id.clone(),
                                    effect,
                                    rgb,
                                    brightness: 100,
                                    speed: 5,
                                };
                                push_item(
                                    MF_STRING,
                                    &format!("   Lighting: {name}"),
                                    Some(TrayMenuAction::SaveHardware(dev.id.clone(), command)),
                                );
                            }
                        }

                        if let Some(onboard) = &dev.onboard_profiles {
                            let stored = onboard.mode == OnboardMode::OnboardMemory;
                            let (flag, mode) = if stored {
                                (MF_CHECKED, OnboardMode::SoftwareControl)
                            } else {
                                (MF_UNCHECKED, OnboardMode::OnboardMemory)
                            };
                            let command = HardwareCommand::SetOnboardMode {
                                device_id: dev.id.clone(),
                                mode,
                                slot: onboard.active_slot,
                            };
                            push_item(
                                MF_STRING | flag,
                                "   Use Onboard Memory",
                                Some(TrayMenuAction::SaveHardware(dev.id.clone(), command)),
                            );
                        }

                        if let Some(hs) = &dev.host_switch {
                            for h in 0..hs.num_hosts {
                                let flag = if h == hs.current_host {
                                    MF_STRING | MF_CHECKED
                                } else {
                                    MF_STRING
                                };
                                push_item(
                                    flag,
                                    &format!("   Easy-Switch: Host {}", h + 1),
                                    Some(TrayMenuAction::Hardware(HardwareCommand::SwitchHost {
                                        device_id: Some(dev.id.clone()),
                                        host_index: h,
                                    })),
                                );
                            }
                        }
                    }
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }

            push_item(
                MF_STRING,
                "Open Actions Ring",
                Some(TrayMenuAction::OpenActionsRing),
            );

            let remap_flag = if config.general.enable_remapping {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            push_item(
                remap_flag,
                "Enable Button & Per-App Remapping",
                Some(TrayMenuAction::ToggleRemapping),
            );

            let startup_flag = if startup_registered {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            push_item(
                startup_flag,
                "Start with Windows",
                Some(TrayMenuAction::ToggleStartWithWindows),
            );

            push_item(
                MF_STRING,
                "Open config.toml",
                Some(TrayMenuAction::OpenConfigFile),
            );
            push_item(
                MF_STRING,
                "Refresh Devices",
                Some(TrayMenuAction::RefreshDevices),
            );

            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            push_item(MF_STRING, "Quit LogiFeather", Some(TrayMenuAction::Quit));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                hwnd,
                None,
            );
            let _ = PostMessageW(hwnd, WM_NULL, None, None);
            let _ = DestroyMenu(menu);

            if cmd.0 <= 0 {
                None
            } else {
                actions
                    .into_iter()
                    .find(|(id, _)| *id == cmd.0 as usize)
                    .map(|(_, act)| act)
            }
        }
}

impl Drop for SystemTray {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ICON_UID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
        if !self.current_icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.current_icon);
            }
        }
    }
}

fn copy_wide_fixed<const N: usize>(text: &str, dest: &mut [u16; N]) {
    dest.fill(0);
    for (i, ch) in text.encode_utf16().take(N.saturating_sub(1)).enumerate() {
        dest[i] = ch;
    }
}

pub fn build_tray_tooltip(snapshots: &[DeviceSnapshot]) -> String {
    if snapshots.is_empty() {
        return "LogiFeather — Waiting for Logitech peripherals".to_string();
    }
    let mut lines = Vec::with_capacity(snapshots.len() + 1);
    lines.push("LogiFeather".to_string());
    for d in snapshots.iter().take(3) {
        let state = if !d.online {
            "Asleep".to_string()
        } else if let Some(b) = &d.battery {
            let chg = if b.charging.is_charging() { "⚡" } else { "" };
            format!("{}%{chg}", b.percentage)
        } else {
            "Connected".to_string()
        };
        lines.push(format!("{}: {}", d.name, state));
    }
    let joined = lines.join("\n");
    // `NOTIFYICONDATAW::szTip` holds 128 UTF-16 code units (127 + NUL)
    joined.chars().take(124).collect()
}

/// Software-rasterizes a crisp 32x32 4x4-supersampled LogiFeather tray icon (`HICON`)
/// featuring a minimal feather glyph on an obsidian squircle + a live battery status bar.
pub fn render_feather_tray_icon(snapshots: &[DeviceSnapshot]) -> HICON {
    const SIZE: usize = 32;
    let mut bgra = [0u8; SIZE * SIZE * 4];

    // Determine lowest battery percentage & charging status among online devices
    let mut min_pct: Option<u8> = None;
    let mut any_charging = false;
    let mut any_online = false;
    for d in snapshots {
        if d.online {
            any_online = true;
            if let Some(b) = &d.battery {
                if b.charging.is_charging() {
                    any_charging = true;
                }
                min_pct = Some(min_pct.map_or(b.percentage, |cur| cur.min(b.percentage)));
            }
        }
    }

    let (bar_r, bar_g, bar_b, fill_frac): (u8, u8, u8, f32) = if any_charging {
        (0x00, 0x47, 0xFF, min_pct.unwrap_or(100) as f32 / 100.0)
    } else if let Some(pct) = min_pct {
        if pct <= 15 {
            (0xFF, 0x6B, 0x6B, (pct as f32 / 100.0).max(0.15))
        } else if pct <= 28 {
            (0xFF, 0xB0, 0x20, pct as f32 / 100.0)
        } else {
            (0x34, 0xC7, 0x59, pct as f32 / 100.0)
        }
    } else if any_online {
        (0x00, 0x47, 0xFF, 1.0)
    } else {
        (0x5B, 0x8C, 0xFF, 0.45)
    };

    let mark_x = 8.0f32;
    let mark_y = 4.2f32;
    let mark_sz = 16.0f32;
    let (stem_a, stem_b) = FEATHER_QUILL_STEM;

    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut sum_r = 0u32;
            let mut sum_g = 0u32;
            let mut sum_b = 0u32;
            let mut sum_a = 0u32;

            // 4x4 supersampling for razor-sharp edges
            for sy in 0..4 {
                for sx in 0..4 {
                    let fx = px as f32 + (sx as f32 + 0.5) * 0.25;
                    let fy = py as f32 + (sy as f32 + 0.5) * 0.25;

                    if !inside_rounded_rect(fx, fy, 1.0, 1.0, 30.0, 30.0, 7.0) {
                        continue;
                    }

                    // Base obsidian badge `#0F1013` with subtle cobalt/graphite rim `#23252B`
                    let is_border = !inside_rounded_rect(fx, fy, 2.1, 2.1, 27.8, 27.8, 6.0);
                    let (mut r, mut g, mut b) = if is_border {
                        (0x2A, 0x33, 0x48)
                    } else {
                        (0x0C, 0x0D, 0x11)
                    };

                    // Top cobalt accent hairline glow
                    if !is_border && fy < 3.6 && fx > 7.5 && fx < 24.5 {
                        r = 0x00;
                        g = 0x47;
                        b = 0xFF;
                    }

                    // Original LogiFeather feather glyph (`24x24` normalized coordinates)
                    let lx = ((fx - mark_x) / mark_sz) * FEATHER_VIEWBOX;
                    let ly = ((fy - mark_y) / mark_sz) * FEATHER_VIEWBOX;
                    if (0.0..=FEATHER_VIEWBOX).contains(&lx) && (0.0..=FEATHER_VIEWBOX).contains(&ly)
                    {
                        if point_in_polygon(lx, ly, FEATHER_UPPER_VANE)
                            || dist_to_seg(lx, ly, stem_a, stem_b) <= 0.85
                        {
                            r = 0xF5;
                            g = 0xF5;
                            b = 0xF7;
                        } else if point_in_polygon(lx, ly, FEATHER_LOWER_VANE) {
                            r = 0x5B;
                            g = 0x8C;
                            b = 0xFF;
                        }
                    }

                    // Bottom battery indicator pill (`x: 5..27`, `y: 22.8..26.4`)
                    if inside_rounded_rect(fx, fy, 5.0, 22.8, 22.0, 3.6, 1.8) {
                        let fill_w = (22.0 * fill_frac).max(3.2);
                        if fx <= 5.0 + fill_w {
                            r = bar_r;
                            g = bar_g;
                            b = bar_b;
                        } else {
                            r = 0x22;
                            g = 0x25;
                            b = 0x2D;
                        }
                    }

                    sum_r += r as u32;
                    sum_g += g as u32;
                    sum_b += b as u32;
                    sum_a += 255;
                }
            }

            let idx = (py * SIZE + px) * 4;
            let a = (sum_a / 16) as u8;
            // Premultiplied/straight BGRA for 32-bit DIB icon
            bgra[idx] = (sum_b / 16) as u8;
            bgra[idx + 1] = (sum_g / 16) as u8;
            bgra[idx + 2] = (sum_r / 16) as u8;
            bgra[idx + 3] = a;
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE as i32,
                biHeight: -(SIZE as i32), // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(color_bmp): Result<HBITMAP, _> =
            CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            return HICON::default();
        };
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        }

        let mask_bytes = [0u8; (SIZE * SIZE) / 8];
        let mask_bmp = CreateBitmap(
            SIZE as i32,
            SIZE as i32,
            1,
            1,
            Some(mask_bytes.as_ptr() as *const c_void),
        );

        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };

        let hicon = CreateIconIndirect(&icon_info).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        if !mask_bmp.is_invalid() {
            let _ = DeleteObject(mask_bmp);
        }
        hicon
    }
}

fn inside_rounded_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    if px < x || px > x + w || py < y || py > y + h {
        return false;
    }
    let cx = if px < x + r {
        x + r
    } else if px > x + w - r {
        x + w - r
    } else {
        return true;
    };
    let cy = if py < y + r {
        y + r
    } else if py > y + h - r {
        y + h - r
    } else {
        return true;
    };
    let dx = px - cx;
    let dy = py - cy;
    (dx * dx + dy * dy) <= (r * r)
}

fn dist_to_seg(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len_sq = (vx * vx + vy * vy).max(1e-5);
    let t = (((px - a.0) * vx + (py - a.1) * vy) / len_sq).clamp(0.0, 1.0);
    let dx = px - (a.0 + t * vx);
    let dy = py - (a.1 + t * vy);
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{DpiStage, DpiState};

    #[test]
    fn dpi_menu_selects_a_stage() {
        let mut device = DeviceSnapshot {
            id: "mouse".into(),
            dpi: Some(DpiState {
                current_dpi: 1600,
                default_dpi: 800,
                min_dpi: 100,
                max_dpi: 8000,
                step_dpi: 50,
                presets: vec![800, 1600],
                active_stage: 1,
                sensor_index: 0,
            }),
            ..Default::default()
        };
        let ticked = |device: &DeviceSnapshot| -> Vec<bool> {
            dpi_items(device).iter().map(|(_, on, _)| *on).collect()
        };
        assert_eq!(ticked(&device), [false, true]);

        // Two stages can have the same speed.
        let mut profile = DpiProfile::from_presets(&[800, 1600], Some(800));
        profile.stages.push(DpiStage {
            dpi_x: 800,
            ..profile.stages[0].clone()
        });
        device.dpi_profile = Some(profile);
        assert_eq!(ticked(&device), [true, false, false]);
        let (label, _, command) = &dpi_items(&device)[2];
        assert_eq!(label.trim(), "DPI: 800");
        assert!(matches!(
            command,
            HardwareCommand::SetDpiProfile { profile, .. } if profile.active_stage == 2
        ));
    }
}
