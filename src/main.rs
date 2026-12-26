#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetMessageW, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    SetTimer, SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, MSG, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CONTEXTMENU, WM_DESTROY, WM_DEVICECHANGE, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

use logifeather::config::{config_path, enable_portable_mode, trigger_to_key, AppConfig};
use logifeather::hid::{probe_connected_devices_once, HidWorkerHandle};
use logifeather::remap::{RemapEngine, RemapUiEvent};
use logifeather::startup::{is_registered_for_startup, set_registered_for_startup};
use logifeather::types::{
    DeviceEvent, DeviceSnapshot, HapticWaveform, HardwareCommand, LogicalTrigger,
};
use logifeather::ui::actions_ring::{
    ActionsRingOverlay, WM_ACTIONS_RING_CLOSED, WM_ACTIONS_RING_HOVER_TICK,
    WM_ACTIONS_RING_SELECTED,
};
use logifeather::ui::theme::{current_memory_stats_mb, trim_working_set_to_tray};
use logifeather::ui::tray::{show_tray_context_menu, SystemTray, TrayMenuAction, WM_TRAY_CALLBACK};
use logifeather::ui::window::{
    ControlDeckWindow, DeckEvent, WM_DECK_INTERACTION, WM_DECK_REQUEST_CLOSE,
};

const WM_HID_WAKEUP: u32 = 0x8000 + 50;
const WM_REMAP_WAKEUP: u32 = 0x8000 + 51;
const WM_SHOW_EXISTING_INSTANCE: u32 = 0x8000 + 52;

const TIMER_HOTPLUG_DEBOUNCE: usize = 701;

#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(dw_process_id: u32) -> i32;
    fn GetStdHandle(n_std_handle: u32) -> isize;
    fn GetFileType(h_file: isize) -> u32;
}
const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5; // -11i32 as u32
const FILE_TYPE_UNKNOWN: u32 = 0;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--portable") {
        enable_portable_mode();
    }

    if args.iter().any(|a| a == "--status" || a == "--probe" || a == "--help" || a == "-h") {
        unsafe {
            let stdout_h = GetStdHandle(STD_OUTPUT_HANDLE);
            let already_redirected =
                stdout_h != 0 && stdout_h != -1 && GetFileType(stdout_h) != FILE_TYPE_UNKNOWN;
            if !already_redirected {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
        if args.iter().any(|a| a == "--help" || a == "-h") {
            println!("LogiFeather v1.0.0 — Featherweight Logitech G HUB & Options+ Alternative (<10 MB RAM)");
            println!("Usage: logifeather.exe [--minimized] [--portable] [--status]");
            return;
        }
        run_cli_status_probe();
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Enforce single tray instance; if already running, wake its Control Deck window and exit.
    let instance_mutex = unsafe { CreateMutexW(None, false, w!("Local\\LogiFeatherSingleInstanceMutex")) };
    let Ok(mutex_handle) = instance_mutex else {
        return;
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            if let Ok(existing) = FindWindowW(w!("LogiFeatherControllerClass"), None) {
                if !existing.is_invalid() {
                    let _ = PostMessageW(
                        existing,
                        WM_SHOW_EXISTING_INSTANCE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            let _ = CloseHandle(mutex_handle);
        }
        return;
    }

    let start_minimized_arg = args.iter().any(|a| a == "--minimized");

    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

    run_tray_application(start_minimized_arg);

    unsafe {
        if com_ok {
            CoUninitialize();
        }
        let _ = CloseHandle(mutex_handle);
    }
}

fn run_cli_status_probe() {
    let devices = probe_connected_devices_once();
    let (priv_mb, ws_mb) = current_memory_stats_mb();
    println!(
        "LogiFeather v1.0.0 — Discovered {} Logitech peripheral(s) (RAM: {:.1} MB private / {:.1} MB WS)",
        devices.len(),
        priv_mb,
        ws_mb
    );
    for d in &devices {
        let bat_str = match &d.battery {
            Some(b) => format!("{}% ({})", b.percentage, b.charging.status_label()),
            None if d.online => "Wired / External".to_string(),
            None => "Sleeping".to_string(),
        };
        println!(
            "  • {} [{}] ({}) — {} | online={} | pid=0x{:04X} wpid={}",
            d.name,
            d.transport.badge_label(),
            d.kind.label(),
            bat_str,
            d.online,
            d.product_id,
            d.wpid
                .map(|w| format!("0x{w:04X}"))
                .unwrap_or_else(|| "-".into()),
        );
        if let Some(dpi) = &d.dpi {
            println!(
                "      DPI: {} (range {}..{}, stages {:?})",
                dpi.current_dpi, dpi.min_dpi, dpi.max_dpi, dpi.presets
            );
        }
        if let Some(rr) = &d.report_rate {
            println!("      Polling Rate: {} Hz", rr.current_hz);
        }
        if let Some(ss) = &d.smartshift {
            println!(
                "      MagSpeed SmartShift: {} (auto={}, torque={}/50)",
                ss.wheel_mode.label(),
                ss.auto_disengage,
                ss.threshold
            );
        }
        if let Some(hp) = &d.haptic {
            println!(
                "      Haptic Engine: enabled={}, intensity={}%",
                hp.enabled, hp.level
            );
        }
        if let Some(lt) = &d.lighting {
            println!(
                "      Lighting: {} #{:02X}{:02X}{:02X} ({}% brightness)",
                lt.effect.label(),
                lt.rgb[0],
                lt.rgb[1],
                lt.rgb[2],
                lt.brightness
            );
        }
    }
}

struct AppController {
    hwnd: HWND,
    config: AppConfig,
    startup_registered: bool,
    snapshots: Vec<DeviceSnapshot>,
    foreground_exe: Option<String>,
    active_profile_name: Option<String>,
    active_dpi_override: Option<u16>,
    status_banner: Option<String>,
    hid_rx: Receiver<DeviceEvent>,
    remap_rx: Receiver<RemapUiEvent>,
    hid_worker: HidWorkerHandle,
    remap_engine: RemapEngine,
    tray: SystemTray,
    deck_window: Option<ControlDeckWindow>,
    actions_ring: Option<ActionsRingOverlay>,
}

fn run_tray_application(start_minimized_flag: bool) {
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let class_name = w!("LogiFeatherControllerClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        // Top-level hidden window (receives both Shell_NotifyIconW callbacks and broadcast WM_DEVICECHANGE hotplug events!)
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("LogiFeatherTrayHost"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) else {
            return;
        };

        let mut config = AppConfig::load_or_default();
        let startup_registered = is_registered_for_startup();
        config.general.start_with_windows = startup_registered;

        let (hid_tx, hid_rx) = mpsc::channel::<DeviceEvent>();
        let (remap_tx, remap_rx) = mpsc::channel::<RemapUiEvent>();

        let saved_map: HashMap<String, _> = config
            .devices
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let hwnd_hid_val = hwnd.0 as isize;
        let hid_worker = HidWorkerHandle::spawn(
            hid_tx,
            saved_map,
            Vec::new(),
            config.general.poll_interval_secs,
            move || {
                let target = HWND(hwnd_hid_val as *mut _);
                let _ = PostMessageW(target, WM_HID_WAKEUP, WPARAM(0), LPARAM(0));
            },
        );

        let hwnd_remap_val = hwnd.0 as isize;
        let remap_engine = RemapEngine::start(config.clone(), move |ev| {
            let _ = remap_tx.send(ev);
            let target = HWND(hwnd_remap_val as *mut _);
            let _ = PostMessageW(target, WM_REMAP_WAKEUP, WPARAM(0), LPARAM(0));
        });

        let tray = SystemTray::new(hwnd, &[]);

        let should_open_deck = !start_minimized_flag && !config.general.start_minimized;
        let mut controller = Box::new(AppController {
            hwnd,
            config,
            startup_registered,
            snapshots: Vec::new(),
            foreground_exe: None,
            active_profile_name: None,
            active_dpi_override: None,
            status_banner: None,
            hid_rx,
            remap_rx,
            hid_worker,
            remap_engine,
            tray,
            deck_window: None,
            actions_ring: None,
        });

        if should_open_deck {
            controller.open_deck();
        } else {
            trim_working_set_to_tray();
        }

        let ctrl_ptr = Box::into_raw(controller);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctrl_ptr as isize);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let mut final_ctrl = Box::from_raw(ctrl_ptr);
        final_ctrl.deck_window = None;
        final_ctrl.actions_ring = None;
        final_ctrl.remap_engine.shutdown();
        final_ctrl.hid_worker.shutdown();
        let _ = DestroyWindow(hwnd);
    }
}

impl AppController {
    fn open_deck(&mut self) {
        if let Some(existing) = &self.deck_window {
            existing.bring_to_front();
            return;
        }
        self.deck_window = ControlDeckWindow::open(
            self.hwnd,
            self.snapshots.clone(),
            self.config.clone(),
            self.startup_registered,
            self.foreground_exe.clone(),
            self.active_profile_name.clone(),
            self.status_banner.clone(),
        );
    }

    fn close_deck_to_tray(&mut self) {
        self.deck_window = None;
        trim_working_set_to_tray();
    }

    fn toggle_deck(&mut self) {
        if self.deck_window.is_some() {
            self.close_deck_to_tray();
        } else {
            self.open_deck();
        }
    }

    fn sync_ui(&mut self) {
        self.tray.update(&self.snapshots, &self.config);
        if let Some(deck) = &mut self.deck_window {
            deck.sync_state(
                self.snapshots.clone(),
                self.config.clone(),
                self.startup_registered,
                self.foreground_exe.clone(),
                self.active_profile_name.clone(),
                self.status_banner.clone(),
            );
        }
    }

    fn sync_divert_controls(&self) {
        let wanted = RemapEngine::required_divert_cids(&self.config, &self.snapshots);
        self.hid_worker
            .send(HardwareCommand::SyncDivertCids { wanted_cids: wanted });
    }

    fn open_actions_ring_at(&mut self, cx: i32, cy: i32, fg_exe: Option<&str>) {
        // Drop any previously open ring first so ReleaseCapture and HWND focus messages don't race
        self.actions_ring = None;
        let slices = self.config.resolve_actions_ring(fg_exe).to_vec();
        let prof_label = fg_exe
            .and_then(|e| self.config.matching_app_profile(e))
            .map(|p| p.name.clone())
            .or_else(|| self.active_profile_name.clone())
            .unwrap_or_else(|| "GLOBAL".to_string());
        self.actions_ring = ActionsRingOverlay::show(self.hwnd, cx, cy, slices, prof_label);
    }

    fn open_actions_ring_at_cursor(&mut self) {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let fg = self.foreground_exe.clone();
        self.open_actions_ring_at(pt.x, pt.y, fg.as_deref());
    }

    fn on_hid_wakeup(&mut self) {
        let mut needs_ui_sync = false;
        while let Ok(ev) = self.hid_rx.try_recv() {
            match ev {
                DeviceEvent::SnapshotsUpdated(snaps) => {
                    let had_no_dpi_mouse = !self.snapshots.iter().any(|d| d.online && d.dpi.is_some());
                    for s in &snaps {
                        if s.online {
                            let entry = self.config.devices.entry(s.id.clone()).or_default();
                            let saved_base_dpi = entry.dpi;
                            entry.apply_from_snapshot(s);
                            // Preserve user's baseline DPI when a temporary per-app DPI override is active!
                            if self.active_dpi_override.is_some() && saved_base_dpi.is_some() {
                                entry.dpi = saved_base_dpi;
                            }
                        }
                    }
                    self.snapshots = snaps;
                    self.remap_engine.update_snapshots(&self.snapshots);
                    self.sync_divert_controls();
                    if had_no_dpi_mouse {
                        if let Some(override_dpi) = self.active_dpi_override {
                            if let Some(mouse) =
                                self.snapshots.iter().find(|d| d.online && d.dpi.is_some())
                            {
                                self.hid_worker.send(HardwareCommand::SetDpi {
                                    device_id: mouse.id.clone(),
                                    dpi: override_dpi,
                                });
                            }
                        }
                    }
                    self.status_banner = None;
                    needs_ui_sync = true;
                }
                DeviceEvent::BatteryChanged {
                    device_id,
                    battery,
                    ..
                } => {
                    if let Some(d) = self.snapshots.iter_mut().find(|d| d.id == device_id) {
                        d.battery = Some(battery);
                    }
                    needs_ui_sync = true;
                }
                DeviceEvent::DivertedControlEvent {
                    device_id,
                    pressed_cids,
                    raw_xy,
                } => {
                    self.remap_engine.handle_diverted_hidpp_event(
                        &device_id,
                        &pressed_cids,
                        raw_xy,
                    );
                }
                DeviceEvent::ThumbwheelEvent { rotation, .. } => {
                    self.remap_engine.handle_thumbwheel_event(rotation);
                }
                DeviceEvent::StatusBanner(msg) => {
                    self.status_banner = Some(msg);
                    needs_ui_sync = true;
                }
            }
        }
        if needs_ui_sync {
            self.sync_ui();
        }
    }

    fn on_remap_wakeup(&mut self) {
        let mut needs_ui_sync = false;
        while let Ok(ev) = self.remap_rx.try_recv() {
            match ev {
                RemapUiEvent::ForegroundAppChanged {
                    exe_name,
                    profile_name,
                    dpi_override,
                } => {
                    self.foreground_exe = Some(exe_name);
                    self.active_profile_name = profile_name;

                    // Automatically switch hardware mouse DPI when entering or leaving a Per-App DPI profile!
                    if dpi_override != self.active_dpi_override {
                        self.active_dpi_override = dpi_override;
                        if let Some(mouse) = self
                            .snapshots
                            .iter()
                            .find(|d| d.online && d.dpi.is_some())
                        {
                            let target_dpi = dpi_override.or_else(|| {
                                self.config
                                    .devices
                                    .get(&mouse.id)
                                    .and_then(|saved| saved.dpi)
                            });
                            if let Some(dpi) = target_dpi {
                                self.hid_worker.send(HardwareCommand::SetDpi {
                                    device_id: mouse.id.clone(),
                                    dpi,
                                });
                            }
                        }
                    }
                    needs_ui_sync = true;
                }
                RemapUiEvent::OpenActionsRing {
                    center_x,
                    center_y,
                    foreground_exe,
                } => {
                    self.open_actions_ring_at(center_x, center_y, foreground_exe.as_deref());
                }
                RemapUiEvent::HardwareAction(cmd) => {
                    self.hid_worker.send(cmd);
                }
            }
        }
        if needs_ui_sync {
            self.sync_ui();
        }
    }

    fn on_deck_interaction(&mut self) {
        let events = match &mut self.deck_window {
            Some(deck) => deck.drain_events(),
            None => return,
        };
        let mut config_dirty = false;
        let mut remap_dirty = false;

        for ev in events {
            match ev {
                DeckEvent::Hardware(cmd) => {
                    self.hid_worker.send(cmd);
                }
                DeckEvent::SaveDeviceHardware { device_id, cmd } => {
                    self.record_hardware_command_in_config(&device_id, &cmd);
                    self.hid_worker.send(cmd);
                    config_dirty = true;
                }
                DeckEvent::SetRemapBinding {
                    profile_idx,
                    trigger,
                    action,
                } => {
                    match profile_idx {
                        Some(idx) => {
                            if let Some(p) = self.config.app_profiles.get_mut(idx) {
                                p.bindings.insert(trigger_to_key(trigger), action);
                            }
                        }
                        None => {
                            self.config.set_global_binding(trigger, action);
                        }
                    }
                    config_dirty = true;
                    remap_dirty = true;
                }
                DeckEvent::ToggleAppProfile {
                    profile_idx,
                    enabled,
                } => {
                    if let Some(p) = self.config.app_profiles.get_mut(profile_idx) {
                        p.enabled = enabled;
                    }
                    config_dirty = true;
                    remap_dirty = true;
                }
                DeckEvent::SetAppProfileDpi { profile_idx, dpi } => {
                    if let Some(p) = self.config.app_profiles.get_mut(profile_idx) {
                        p.dpi_override = dpi;
                    }
                    config_dirty = true;
                    remap_dirty = true;
                }
                DeckEvent::SetRingSliceAction {
                    profile_idx: _,
                    slice_idx,
                    action,
                } => {
                    if let Some(slice) = self.config.actions_ring.get_mut(slice_idx) {
                        slice.subtitle = action.short_label();
                        if slice.label.is_empty() || slice.label == "Custom" {
                            slice.label = action.short_label();
                        } else {
                            // Update label cleanly to match newly picked action
                            slice.label = concise_slice_title(&action);
                        }
                        slice.action = action;
                    }
                    config_dirty = true;
                    remap_dirty = true;
                }
                DeckEvent::LaunchActionsRingPreview => {
                    self.open_actions_ring_at_cursor();
                }
                DeckEvent::ToggleStartWithWindows => {
                    let target = !self.startup_registered;
                    match set_registered_for_startup(target) {
                        Ok(()) => {
                            self.startup_registered = target;
                            self.config.general.start_with_windows = target;
                            config_dirty = true;
                        }
                        Err(e) => {
                            self.status_banner = Some(format!("Startup registry error: {e}"));
                        }
                    }
                }
                DeckEvent::ToggleStartMinimized => {
                    self.config.general.start_minimized = !self.config.general.start_minimized;
                    config_dirty = true;
                }
                DeckEvent::ToggleMasterRemapping => {
                    self.config.general.enable_remapping = !self.config.general.enable_remapping;
                    config_dirty = true;
                    remap_dirty = true;
                }
                DeckEvent::TogglePerAppProfiles => {
                    self.config.general.enable_per_app_profiles =
                        !self.config.general.enable_per_app_profiles;
                    config_dirty = true;
                    remap_dirty = true;
                }
                DeckEvent::ToggleActionsRingHaptic => {
                    self.config.general.actions_ring_haptic =
                        !self.config.general.actions_ring_haptic;
                    config_dirty = true;
                }
                DeckEvent::ToggleCursorGlow => {
                    self.config.general.cursor_glow_effects =
                        !self.config.general.cursor_glow_effects;
                    config_dirty = true;
                }
                DeckEvent::ToggleLowBatteryAlerts => {
                    self.config.general.low_battery_notifications =
                        !self.config.general.low_battery_notifications;
                    config_dirty = true;
                }
                DeckEvent::SetLowBatteryThreshold(pct) => {
                    self.config.general.low_battery_threshold = pct;
                    config_dirty = true;
                }
                DeckEvent::SetPollIntervalSecs(secs) => {
                    self.config.general.poll_interval_secs = secs;
                    config_dirty = true;
                }
                DeckEvent::OpenConfigFile => {
                    self.open_config_in_editor();
                }
                DeckEvent::ExportConfigBackup => {
                    if let Ok(cfg_p) = config_path() {
                        let backup = cfg_p.with_extension("backup.toml");
                        match self.config.export_to(&backup) {
                            Ok(()) => {
                                self.status_banner =
                                    Some(format!("Exported {}", backup.display()));
                            }
                            Err(e) => {
                                self.status_banner = Some(format!("Export failed: {e}"));
                            }
                        }
                    }
                }
                DeckEvent::ReloadConfig => {
                    self.config = AppConfig::load_or_default();
                    remap_dirty = true;
                    self.status_banner = Some("Reloaded config.toml".to_string());
                }
                DeckEvent::RefreshDevices => {
                    self.hid_worker.send(HardwareCommand::RefreshAll);
                }
                DeckEvent::QuitApp => {
                    unsafe {
                        PostQuitMessage(0);
                    }
                    return;
                }
            }
        }

        if config_dirty {
            if let Err(e) = self.config.save() {
                self.status_banner = Some(format!("Config save error: {e}"));
            }
        }
        if remap_dirty {
            self.remap_engine.update_config(self.config.clone());
            self.sync_divert_controls();
        }
        self.sync_ui();
    }

    fn record_hardware_command_in_config(&mut self, device_id: &str, cmd: &HardwareCommand) {
        let entry = self.config.devices.entry(device_id.to_string()).or_default();
        match cmd {
            HardwareCommand::SetDpi { dpi, .. } => entry.dpi = Some(*dpi),
            HardwareCommand::SetReportRate { hz, .. } => entry.report_rate_hz = Some(*hz),
            HardwareCommand::SetSmartShift {
                mode,
                auto_disengage,
                threshold,
                ..
            } => {
                entry.smartshift_mode = Some(*mode);
                entry.smartshift_auto = Some(*auto_disengage);
                entry.smartshift_threshold = Some(*threshold);
            }
            HardwareCommand::SetHiResScroll {
                hires_enabled,
                inverted,
                ..
            } => {
                entry.hires_scroll = Some(*hires_enabled);
                entry.invert_vertical_scroll = Some(*inverted);
            }
            HardwareCommand::SetThumbwheel { inverted, .. } => {
                entry.invert_thumbwheel = Some(*inverted);
            }
            HardwareCommand::SetHaptic { enabled, level, .. } => {
                entry.haptic_enabled = Some(*enabled);
                entry.haptic_level = Some(*level);
            }
            HardwareCommand::SetLighting {
                effect,
                rgb,
                brightness,
                speed,
                ..
            } => {
                entry.lighting_effect = Some(*effect);
                entry.lighting_rgb = Some(*rgb);
                entry.lighting_brightness = Some(*brightness);
                entry.lighting_speed = Some(*speed);
            }
            HardwareCommand::SetOnboardMode { mode, slot, .. } => {
                entry.onboard_mode = Some(*mode);
                entry.onboard_slot = Some(*slot);
            }
            HardwareCommand::SetFnInversion { inverted, .. } => {
                entry.fn_inverted = Some(*inverted);
            }
            HardwareCommand::SetGameMode { enabled, .. } => {
                entry.game_mode = Some(*enabled);
            }
            _ => {}
        }
    }

    fn open_config_in_editor(&mut self) {
        let _ = self.config.save();
        if let Ok(path) = config_path() {
            let _ = Command::new("notepad.exe").arg(&path).spawn();
        }
    }

    fn handle_tray_menu_action(&mut self, act: TrayMenuAction) {
        match act {
            TrayMenuAction::ToggleWindow => self.toggle_deck(),
            TrayMenuAction::OpenActionsRing => self.open_actions_ring_at_cursor(),
            TrayMenuAction::Hardware(cmd) => {
                self.hid_worker.send(cmd);
            }
            TrayMenuAction::SaveLighting {
                device_id,
                effect,
                rgb,
            } => {
                let cmd = HardwareCommand::SetLighting {
                    device_id: device_id.clone(),
                    effect,
                    rgb,
                    brightness: 100,
                    speed: 5,
                };
                self.record_hardware_command_in_config(&device_id, &cmd);
                let _ = self.config.save();
                self.hid_worker.send(cmd);
            }
            TrayMenuAction::ToggleRemapping => {
                self.config.general.enable_remapping = !self.config.general.enable_remapping;
                let _ = self.config.save();
                self.remap_engine.update_config(self.config.clone());
                self.sync_divert_controls();
                self.sync_ui();
            }
            TrayMenuAction::ToggleStartWithWindows => {
                let target = !self.startup_registered;
                if set_registered_for_startup(target).is_ok() {
                    self.startup_registered = target;
                    self.config.general.start_with_windows = target;
                    let _ = self.config.save();
                    self.sync_ui();
                }
            }
            TrayMenuAction::OpenConfigFile => self.open_config_in_editor(),
            TrayMenuAction::RefreshDevices => self.hid_worker.send(HardwareCommand::RefreshAll),
            TrayMenuAction::Quit => unsafe {
                PostQuitMessage(0);
            },
        }
    }
}

fn concise_slice_title(action: &logifeather::types::RemapAction) -> String {
    let full = action.short_label();
    if let Some((before_paren, _)) = full.split_once(" (") {
        before_paren.trim().to_string()
    } else {
        full.chars().take(13).collect()
    }
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppController;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    match msg {
        WM_TRAY_CALLBACK => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    (*ptr).toggle_deck();
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    // Snapshot immutable menu data and release borrow BEFORE TrackPopupMenu's nested message loop!
                    let (snaps, cfg, startup) = {
                        let c = &*ptr;
                        (c.snapshots.clone(), c.config.clone(), c.startup_registered)
                    };
                    if let Some(act) = show_tray_context_menu(hwnd, &snaps, &cfg, startup) {
                        let ptr_after = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppController;
                        if !ptr_after.is_null() {
                            (*ptr_after).handle_tray_menu_action(act);
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HID_WAKEUP => {
            (*ptr).on_hid_wakeup();
            LRESULT(0)
        }
        WM_REMAP_WAKEUP => {
            (*ptr).on_remap_wakeup();
            LRESULT(0)
        }
        WM_DECK_INTERACTION => {
            (*ptr).on_deck_interaction();
            LRESULT(0)
        }
        WM_DECK_REQUEST_CLOSE => {
            (*ptr).close_deck_to_tray();
            LRESULT(0)
        }
        WM_ACTIONS_RING_HOVER_TICK => {
            let ctrl = &mut *ptr;
            if ctrl.config.general.actions_ring_haptic {
                ctrl.hid_worker.send(HardwareCommand::PlayHapticWaveform {
                    device_id: None,
                    waveform: HapticWaveform::SubtleCollision,
                });
            }
            LRESULT(0)
        }
        WM_ACTIONS_RING_SELECTED => {
            let ctrl = &mut *ptr;
            let ring_matches = ctrl
                .actions_ring
                .as_ref()
                .map(|r| r.hwnd().0 as isize == lparam.0)
                .unwrap_or(false);
            if ring_matches {
                let idx = wparam.0;
                let chosen = ctrl
                    .actions_ring
                    .as_ref()
                    .and_then(|ring| ring.selected_action(idx));
                ctrl.actions_ring = None;
                trim_working_set_to_tray();

                if let Some(action) = chosen {
                    if ctrl.config.general.actions_ring_haptic {
                        ctrl.hid_worker.send(HardwareCommand::PlayHapticWaveform {
                            device_id: None,
                            waveform: HapticWaveform::SharpStateChange,
                        });
                    }
                    ctrl.remap_engine.execute_action(&action);
                }
            }
            LRESULT(0)
        }
        WM_ACTIONS_RING_CLOSED => {
            let ctrl = &mut *ptr;
            let ring_matches = ctrl
                .actions_ring
                .as_ref()
                .map(|r| r.hwnd().0 as isize == lparam.0)
                .unwrap_or(false);
            if ring_matches {
                ctrl.actions_ring = None;
                trim_working_set_to_tray();
            }
            LRESULT(0)
        }
        WM_SHOW_EXISTING_INSTANCE => {
            let _ = LogicalTrigger::MouseBack;
            (*ptr).open_deck();
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            let _ = SetTimer(hwnd, TIMER_HOTPLUG_DEBOUNCE, 950, None);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_HOTPLUG_DEBOUNCE {
                let _ = KillTimer(hwnd, TIMER_HOTPLUG_DEBOUNCE);
                (*ptr).hid_worker.send(HardwareCommand::RefreshAll);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
