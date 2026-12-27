#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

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

use logifeather::config::{config_path, enable_portable_mode, AppConfig, ProfileLighting};
use logifeather::flow::{FlowEvent, FlowService};
use logifeather::hid::{probe_inventory_once, HidWorkerHandle};
use logifeather::remap::{RemapEngine, RemapUiEvent};
use logifeather::startup::{is_registered_for_startup, set_registered_for_startup};
use logifeather::types::{
    ActionsRingSlice, DeviceEvent, DeviceSnapshot, HapticEvent, HardwareCommand, ReceiverInfo,
    RemapAction, RgbEffectKind, RingTriggerMode,
};
use logifeather::ui::actions_ring::{
    ActionsRingOverlay, WM_ACTIONS_RING_CLOSED, WM_ACTIONS_RING_DIAL_STEP,
    WM_ACTIONS_RING_FOLDER_OPEN, WM_ACTIONS_RING_HOVER_TICK, WM_ACTIONS_RING_SELECTED,
};
use logifeather::ui::system::{run_file_picker, PICK_FILE_ARG};
use logifeather::ui::theme::{current_memory_stats_mb, trim_working_set_to_tray};
use logifeather::ui::tray::{show_tray_context_menu, SystemTray, TrayMenuAction, WM_TRAY_CALLBACK};
use logifeather::ui::window::{
    ControlDeckWindow, DeckData, DeckEvent, WM_DECK_INTERACTION, WM_DECK_REQUEST_CLOSE,
};

const WM_HID_WAKEUP: u32 = 0x8000 + 50;
const WM_REMAP_WAKEUP: u32 = 0x8000 + 51;
const WM_SHOW_EXISTING_INSTANCE: u32 = 0x8000 + 52;
const WM_FLOW_WAKEUP: u32 = 0x8000 + 53;

const TIMER_HOTPLUG_DEBOUNCE: usize = 701;
const TIMER_BANNER: usize = 702;
const BANNER_MS: u32 = 8000;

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
            println!(
                "LogiFeather v{} — Featherweight Logitech G HUB & Options+ Alternative (<10 MB RAM)",
                env!("CARGO_PKG_VERSION")
            );
            println!("Usage: logifeather.exe [--open | --minimized] [--portable] [--status]");
            return;
        }
        run_cli_status_probe();
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    if args.get(1).is_some_and(|a| a == PICK_FILE_ARG) {
        run_file_picker(&args[2..]);
        return;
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

    let open_arg = args.iter().any(|a| a == "--open");
    run_tray_application(start_minimized_arg, open_arg);

    unsafe {
        if com_ok {
            CoUninitialize();
        }
        let _ = CloseHandle(mutex_handle);
    }
}

fn run_cli_status_probe() {
    let (devices, receivers) = probe_inventory_once();
    let (priv_mb, ws_mb) = current_memory_stats_mb();
    println!(
        "LogiFeather v{} — Discovered {} Logitech peripheral(s) (RAM: {:.1} MB private / {:.1} MB WS)",
        env!("CARGO_PKG_VERSION"),
        devices.len(),
        priv_mb,
        ws_mb
    );
    for rx in &receivers {
        println!("  {} ({} of {} slots occupied)", rx.name, rx.slots.len(), rx.max_slots);
        for slot in &rx.slots {
            let status = if slot.online { "online" } else { "offline" };
            println!("      Slot {}: {} ({})", slot.slot, slot.device_name, status);
        }
    }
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
        if let Some(wheel) = &d.thumbwheel {
            println!("      Thumbwheel: {} native / {} diverted units per turn", wheel.native_resolution, wheel.diverted_resolution);
        }
        if let Some(keys) = &d.per_key_lighting {
            println!("      Addressable keyboard usages: {}", keys.supported_keys.len());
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
            println!("      Lighting interface: {:?}", lt.protocol);
        }
        if !d.controls.is_empty() && std::env::args().any(|a| a == "--probe") {
            let list: Vec<String> = d
                .controls
                .iter()
                .map(|c| {
                    format!(
                        "0x{:04X}:{} (tid=0x{:04X} flags=0x{:04X} div={})",
                        c.cid, c.name, c.tid, c.flags, c.divertable
                    )
                })
                .collect();
            println!("      Controls ({}): {}", list.len(), list.join(", "));
        }
    }
}

struct AppController {
    local_ai_models: Rc<Vec<String>>,
    hwnd: HWND,
    config: AppConfig,
    startup_registered: bool,
    snapshots: Vec<DeviceSnapshot>,
    foreground_exe: Option<String>,
    active_profile_name: Option<String>,
    active_dpi_override: Option<u16>,
    active_lighting: Option<ProfileLighting>,
    receivers: Vec<ReceiverInfo>,
    status_banner: Option<String>,
    hid_rx: Receiver<DeviceEvent>,
    remap_rx: Receiver<RemapUiEvent>,
    hid_worker: HidWorkerHandle,
    remap_engine: RemapEngine,
    tray: SystemTray,
    deck_window: Option<ControlDeckWindow>,
    actions_ring: Option<ActionsRingOverlay>,
    /// The ring was opened from its editor, so choosing a bubble runs nothing.
    ring_is_preview: bool,
    flow: Option<FlowService>,
    flow_tx: Sender<FlowEvent>,
    flow_rx: Receiver<FlowEvent>,
}

fn run_tray_application(start_minimized_flag: bool, open_flag: bool) {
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

        let (flow_tx, flow_rx) = mpsc::channel::<FlowEvent>();

        let should_open_deck =
            open_flag || !start_minimized_flag && !config.general.start_minimized;
        let mut controller = Box::new(AppController {
            local_ai_models: Rc::default(),
            hwnd,
            config,
            startup_registered,
            snapshots: Vec::new(),
            foreground_exe: None,
            active_profile_name: None,
            active_dpi_override: None,
            active_lighting: None,
            receivers: Vec::new(),
            status_banner: None,
            hid_rx,
            remap_rx,
            hid_worker,
            remap_engine,
            tray,
            deck_window: None,
            actions_ring: None,
            ring_is_preview: false,
            flow: None,
            flow_tx,
            flow_rx,
        });
        controller.sync_flow();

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
        final_ctrl.flow = None;
        final_ctrl.remap_engine.shutdown();
        // Stopping the engine may ask for the normal DPI back, and nothing else reads this now.
        for event in final_ctrl.remap_rx.try_iter() {
            if let RemapUiEvent::HardwareAction(cmd) = event {
                final_ctrl.hid_worker.send(cmd);
            }
        }
        final_ctrl.apply_profile(None, None);
        // A thumbwheel that stays diverted would do nothing once this program is gone.
        final_ctrl.sync_thumbwheels(|_| false);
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
        self.deck_window = ControlDeckWindow::open(self.hwnd, self.deck_data());
    }

    fn deck_data(&self) -> DeckData {
        DeckData {
            snapshots: Rc::new(self.snapshots.clone()),
            config: Rc::new(self.config.clone()),
            receivers: Rc::new(self.receivers.clone()),
            startup_registered: self.startup_registered,
            foreground_exe: self.foreground_exe.clone(),
            active_profile: self.active_profile_name.clone(),
            banner: self.status_banner.clone(),
            local_ai_models: self.local_ai_models.clone(),
        }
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
        if self.tray.update(&self.snapshots, &self.config) {
            self.remap_engine.haptic(HapticEvent::LowBattery);
        }
        if self.deck_window.is_some() {
            let data = self.deck_data();
            if let Some(deck) = &mut self.deck_window {
                deck.sync_state(data);
            }
        }
    }

    /// Shows a message for a while. The caller refreshes the window.
    fn set_banner(&mut self, text: String) {
        self.status_banner = Some(text);
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_BANNER, BANNER_MS, None);
        }
    }

    // --- Settings ------------------------------------------------------------------------

    fn save_config(&mut self) {
        if let Err(e) = self.config.save() {
            self.set_banner(format!("The settings could not be saved: {e}"));
        }
    }

    /// Tells the hardware worker what to restore when a device comes back.
    fn sync_saved_devices(&self) {
        self.hid_worker.send(HardwareCommand::SyncSettings {
            devices: self.config.devices.clone(),
            poll_interval_secs: self.config.general.poll_interval_secs,
        });
    }

    /// Hands the settings to everything that works with them.
    fn use_config(&mut self) {
        self.sync_saved_devices();
        self.remap_engine.update_config(self.config.clone());
        self.sync_divert_controls();
        self.sync_flow();
    }

    /// Replaces all settings with those of a file. An unreadable file changes nothing.
    fn load_config(&mut self, path: &Path, done: &str) -> bool {
        match AppConfig::import_from(path) {
            Ok(config) => {
                self.config = config;
                self.config.general.start_with_windows = self.startup_registered;
                self.set_banner(done.to_owned());
                self.use_config();
                self.refresh_devices();
                true
            }
            Err(e) => {
                // The first line says where the problem is and the last one what it is.
                let mut lines = e.lines().map(str::trim).filter(|line| !line.is_empty());
                let start = lines.next().unwrap_or_default();
                let end = lines.next_back().map(|end| format!(", {end}"));
                let end = end.unwrap_or_default();
                self.set_banner(format!("The file was not loaded: {start}{end}"));
                false
            }
        }
    }

    fn toggle_start_with_windows(&mut self) {
        let target = !self.startup_registered;
        match set_registered_for_startup(target) {
            Ok(()) => {
                self.startup_registered = target;
                self.config.general.start_with_windows = target;
                self.save_config();
            }
            Err(e) => self.set_banner(format!("Windows did not change the startup entry: {e}")),
        }
    }

    // --- Devices -------------------------------------------------------------------------

    /// Runs a command and stores its settings. Lighting goes to every device while it is synced.
    fn save_hardware(&mut self, device_id: &str, command: HardwareCommand) {
        let command = match command {
            // These carry more than an effect, so every device gets a command of its own.
            HardwareCommand::SetAudioVisualizer { .. }
            | HardwareCommand::SetCustomAnimation { .. }
                if self.config.general.lightsync_sync_all =>
            {
                return self.save_on_lit_devices(command);
            }
            HardwareCommand::SetLighting {
                effect,
                rgb,
                brightness,
                speed,
                ..
            } if self.config.general.lightsync_sync_all && effect != RgbEffectKind::PerKey => {
                HardwareCommand::SyncLighting {
                    effect,
                    rgb,
                    brightness,
                    speed,
                }
            }
            other => other,
        };
        self.remember(device_id, &command);
        self.hid_worker.send(command);
    }

    /// Stores a lighting command for every device with lighting and runs it on those in reach.
    fn save_on_lit_devices(&mut self, mut command: HardwareCommand) {
        let lit = self.snapshots.iter().filter(|d| d.lighting.is_some());
        let devices: Vec<_> = lit.map(|d| (d.id.clone(), d.online)).collect();
        for (id, online) in devices {
            if let HardwareCommand::SetAudioVisualizer { device_id, .. }
            | HardwareCommand::SetCustomAnimation { device_id, .. } = &mut command
            {
                device_id.clone_from(&id);
            }
            self.remember(&id, &command);
            if online {
                self.hid_worker.send(command.clone());
            }
        }
    }

    fn remember(&mut self, device_id: &str, command: &HardwareCommand) {
        let ids: Vec<String> = if matches!(command, HardwareCommand::SyncLighting { .. }) {
            let lit = self.snapshots.iter().filter(|d| d.lighting.is_some());
            lit.map(|d| d.id.clone()).collect()
        } else {
            vec![device_id.to_owned()]
        };
        for id in ids {
            self.config.devices.entry(id).or_default().record(command);
        }
    }

    /// Runs a command that is not remembered.
    fn run_hardware(&mut self, command: HardwareCommand) {
        let switched = match &command {
            HardwareCommand::SwitchHost {
                device_id: Some(id),
                host_index,
            } => Some((id.clone(), *host_index)),
            _ => None,
        };
        self.hid_worker.send(command);
        if let Some((id, host_index)) = switched {
            self.follow_host_switch(&id, host_index);
        }
    }

    /// Searches for devices again, which also restores the saved settings of each one.
    fn refresh_devices(&self) {
        self.hid_worker.send(HardwareCommand::RefreshAll);
        self.send_overrides(|_| true);
    }

    /// The mouse whose DPI app profiles change.
    fn profile_mouse(&self) -> Option<&DeviceSnapshot> {
        self.snapshots.iter().find(|d| d.online && d.dpi.is_some())
    }

    fn lit_devices(&self) -> impl Iterator<Item = &DeviceSnapshot> {
        let snapshots = self.snapshots.iter();
        snapshots.filter(|d| d.online && d.lighting.is_some())
    }

    /// Sends what the active profile changes to the devices that `wanted` accepts.
    fn send_overrides(&self, wanted: impl Fn(&str) -> bool) {
        if let (Some(dpi), Some(mouse)) = (self.active_dpi_override, self.profile_mouse()) {
            if wanted(&mouse.id) {
                self.hid_worker.send(HardwareCommand::SetDpi {
                    device_id: mouse.id.clone(),
                    dpi,
                });
            }
        }
        if let Some(lighting) = self.active_lighting {
            for device in self.lit_devices().filter(|d| wanted(&d.id)) {
                self.hid_worker.send(HardwareCommand::SetLighting {
                    device_id: device.id.clone(),
                    effect: lighting.effect,
                    rgb: lighting.rgb,
                    brightness: lighting.brightness,
                    speed: 5,
                });
            }
        }
    }

    /// Switches to the DPI and lighting of a profile, or back to the saved ones.
    fn apply_profile(&mut self, dpi: Option<u16>, lighting: Option<ProfileLighting>) {
        let old_dpi = std::mem::replace(&mut self.active_dpi_override, dpi);
        let old_lighting = std::mem::replace(&mut self.active_lighting, lighting);
        let (dpi_changed, lighting_changed) = (dpi != old_dpi, lighting != old_lighting);
        let saved = |id: &str| self.config.devices.get(id);
        // Going from one profile to another also starts from the saved stages, because the
        // override replaces one of them on the device.
        if dpi_changed && old_dpi.is_some() {
            let mouse = self.profile_mouse().map(|d| d.id.as_str());
            if let Some(command) = mouse.and_then(|id| saved(id)?.dpi_command(id)) {
                self.hid_worker.send(command);
            }
        }
        if lighting_changed && lighting.is_none() {
            for device in self.lit_devices() {
                let command = saved(&device.id).and_then(|s| s.lighting_command(&device.id));
                if let Some(command) = command {
                    self.hid_worker.send(command);
                }
            }
        }
        if dpi_changed && dpi.is_some() || lighting_changed && lighting.is_some() {
            self.send_overrides(|_| true);
        }
    }

    fn sync_divert_controls(&self) {
        let wanted = RemapEngine::required_divert_cids(&self.config, &self.snapshots);
        self.hid_worker
            .send(HardwareCommand::SyncDivertCids { wanted_cids: wanted });
        self.sync_thumbwheels(|id| RemapEngine::wants_thumbwheel_divert(&self.config, id));
    }

    fn sync_thumbwheels(&self, wanted: impl Fn(&str) -> bool) {
        for snap in self.snapshots.iter().filter(|s| s.online) {
            let Some(wheel) = &snap.thumbwheel else {
                continue;
            };
            let diverted = wanted(&snap.id);
            if wheel.diverted != diverted {
                self.hid_worker.send(HardwareCommand::SetThumbwheel {
                    device_id: snap.id.clone(),
                    inverted: wheel.inverted,
                    diverted,
                });
            }
        }
    }

    /// Starts, stops or restarts Flow to match the configuration.
    fn sync_flow(&mut self) {
        if self.flow.as_ref().map(|f| f.config()) == Some(&self.config.flow) {
            return;
        }
        // Drop the old link first so that it gives up its port.
        self.flow = None;
        let tx = self.flow_tx.clone();
        let hwnd = self.hwnd.0 as isize;
        self.flow = FlowService::start(&self.config.flow, move |event| {
            let _ = tx.send(event);
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), WM_FLOW_WAKEUP, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn on_flow_wakeup(&mut self) {
        while let Ok(event) = self.flow_rx.try_recv() {
            match event {
                FlowEvent::HandOff { host_index } => self.remap_engine.switch_host(host_index),
                FlowEvent::Status(text) => {
                    self.set_banner(text);
                    self.sync_ui();
                }
            }
        }
    }

    /// Takes the other linked devices along when one of them was moved to another host.
    fn follow_host_switch(&self, device_id: &str, host_index: u8) {
        let mut device_ids = self.remap_engine.linked_hosts();
        let linked = self
            .config
            .devices
            .get(device_id)
            .is_some_and(|d| d.linked_easy_switch);
        device_ids.retain(|id| id != device_id);
        if linked && !device_ids.is_empty() {
            self.hid_worker.send(HardwareCommand::SwitchLinkedHosts {
                device_ids,
                host_index,
            });
        }
    }

    // --- Actions Ring --------------------------------------------------------------------

    fn show_ring(&mut self, at: (i32, i32), bubbles: Vec<ActionsRingSlice>, title: &str) {
        let title = if title.is_empty() { "Close" } else { title }.to_owned();
        // There is only one overlay state, so the old ring has to go first.
        self.actions_ring = None;
        self.actions_ring =
            ActionsRingOverlay::show(self.hwnd, at, &self.config, bubbles, title);
    }

    /// Opens the ring of the program in front, or closes the one that is open.
    fn toggle_ring(&mut self, at: (i32, i32), exe: Option<&str>) {
        if self.actions_ring.is_some() {
            return self.close_ring();
        }
        let bubbles = self.config.resolve_actions_ring(exe).to_vec();
        let profile = exe.and_then(|exe| self.config.matching_app_profile(exe));
        let title = profile.map_or(String::new(), |p| p.name.clone());
        self.ring_is_preview = false;
        self.show_ring(at, bubbles, &title);
    }

    fn close_ring(&mut self) {
        self.actions_ring = None;
        if self.deck_window.is_none() {
            trim_working_set_to_tray();
        }
    }

    /// Plays feedback for the ring unless it is turned off for the ring as a whole.
    fn ring_haptic(&self, event: HapticEvent) {
        if self.config.general.actions_ring_haptic {
            self.remap_engine.haptic(event);
        }
    }

    /// The button that opened the ring was let go.
    fn on_ring_trigger_released(&mut self) {
        let mode = self.config.general.ring_trigger_mode;
        // A preview is opened with a click, so no button belongs to it.
        if self.ring_is_preview || mode == RingTriggerMode::TapToggle {
            return;
        }
        let Some(ring) = &mut self.actions_ring else {
            return;
        };
        // In the smart mode a ring that nothing was chosen from stays open for a click.
        if !ring.release_trigger() && mode == RingTriggerMode::HoldFlick {
            self.close_ring();
        }
    }

    fn on_ring_dial(&mut self) {
        if let Some((id, step)) = self
            .actions_ring
            .as_mut()
            .and_then(|r| r.take_custom_dial_step())
        {
            self.ring_haptic(HapticEvent::DialNotch);
            if !self.ring_is_preview {
                self.remap_engine
                    .execute_action(&RemapAction::CustomAdjustment { id, step })
            }
            return;
        }
        let step = self.actions_ring.as_mut().and_then(|r| r.take_dial_step());
        let Some((dial, step)) = step else {
            return;
        };
        self.ring_haptic(HapticEvent::DialNotch);
        if !self.ring_is_preview {
            self.remap_engine
                .execute_action(&RemapAction::RingDial { dial, step });
        }
    }

    fn on_ring_selected(&mut self) {
        let chosen = self.actions_ring.as_mut().and_then(|r| r.take_choice());
        self.close_ring();
        let Some(bubble) = chosen else {
            return;
        };
        self.ring_haptic(HapticEvent::RingSelect);
        if self.ring_is_preview {
            self.set_banner(format!("Preview only: {}", bubble.label));
            self.sync_ui();
        } else {
            self.remap_engine.execute_action(&bubble.action);
        }
    }

    // --- Events --------------------------------------------------------------------------

    fn on_hid_wakeup(&mut self) {
        let mut needs_ui_sync = false;
        while let Ok(ev) = self.hid_rx.try_recv() {
            match ev {
                DeviceEvent::SnapshotsUpdated(snaps) => {
                    let dpi_overridden = self.active_dpi_override.is_some();
                    for s in snaps.iter().filter(|s| s.online) {
                        let saved = self.config.devices.entry(s.id.clone()).or_default();
                        saved.observe(s, dpi_overridden);
                    }
                    let known = std::mem::replace(&mut self.snapshots, snaps);
                    let was_online = |id: &str| known.iter().any(|d| d.online && d.id == id);
                    self.remap_engine.update_snapshots(&self.snapshots);
                    self.sync_divert_controls();
                    self.send_overrides(|id| !was_online(id));
                    needs_ui_sync = true;
                }
                DeviceEvent::BatteryChanged {
                    device_id,
                    battery,
                    ..
                } => {
                    if let Some(d) = self.snapshots.iter_mut().find(|d| d.id == device_id) {
                        d.battery = Some(battery);
 self.remap_engine.update_snapshots(&self.snapshots);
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
                DeviceEvent::ThumbwheelEvent {
                    device_id,
                    rotation,
                } => {
                    self.remap_engine
                        .handle_thumbwheel_event(&device_id, rotation);
                }
                DeviceEvent::HostSwitched {
                    device_id,
                    host_index,
                } => self.follow_host_switch(&device_id, host_index),
                DeviceEvent::ReceiversUpdated(receivers) => {
                    self.receivers = receivers;
                    needs_ui_sync = true;
                }
                DeviceEvent::PairingStatusChanged {
                    receiver_id,
                    status,
                } => {
                    let mut known = self.receivers.iter_mut();
                    if let Some(r) = known.find(|r| r.receiver_id == receiver_id) {
                        r.pairing_status = status;
                    }
                    needs_ui_sync = true;
                }
                DeviceEvent::StatusBanner(msg) => {
                    self.set_banner(msg);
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
                    if self.foreground_exe.as_ref() != Some(&exe_name) {
                        // Another program came to the front, so the ring is not for it.
                        self.actions_ring = None;
                    }
                    self.foreground_exe = Some(exe_name);
                    let lighting = profile_name.as_ref().and_then(|name| {
                        let mut profiles = self.config.app_profiles.iter();
                        profiles.find(|p| p.name == *name)?.lighting
                    });
                    self.hid_worker
                        .set_game_override(profile_name.as_ref().and_then(|name| {
                            self.config
                                .app_profiles
                                .iter()
                                .find(|p| p.name == *name)?
                                .game_mode_override
                        }));
                    self.active_profile_name = profile_name;
                    self.apply_profile(dpi_override, lighting);
                    needs_ui_sync = true;
                }
                RemapUiEvent::OpenActionsRing {
                    center_x,
                    center_y,
                    foreground_exe,
                } => self.toggle_ring((center_x, center_y), foreground_exe.as_deref()),
                RemapUiEvent::StatusBanner(text) => {
                    self.set_banner(text);
                    needs_ui_sync = true;
                }
                RemapUiEvent::Toast { title, message } => {
                    use windows::Win32::UI::Shell::{
                        Shell_NotifyIconW, NIF_INFO, NIIF_INFO, NIM_MODIFY, NOTIFYICONDATAW,
                    };
                    let mut data = NOTIFYICONDATAW {
                        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: self.hwnd,
                        uID: 1,
                        uFlags: NIF_INFO,
                        dwInfoFlags: NIIF_INFO,
                        ..Default::default()
                    };
                    for (unit, c) in data
                        .szInfoTitle
                        .iter_mut()
                        .take(63)
                        .zip(title.encode_utf16())
                    {
                        *unit = c;
                    }
                    for (unit, c) in data.szInfo.iter_mut().take(255).zip(message.encode_utf16()) {
                        *unit = c;
                    }
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
                    }
                    self.set_banner(format!("{title}: {message}"));
                    needs_ui_sync = true;
                }
                RemapUiEvent::ReleaseActionsRingTrigger => self.on_ring_trigger_released(),
                RemapUiEvent::AiResult {
                    title,
                    provider,
                    text,
                } => {
                    logifeather::ui::ai_popup::show_ai_popup(title, provider, text);
                }
                RemapUiEvent::LocalAiModelsDetected(models) => {
                    self.set_banner(format!("Found {} local models", models.len()));
                    self.local_ai_models = Rc::new(models);
                    needs_ui_sync = true;
                }
                RemapUiEvent::HardwareAction(cmd) => {
                    if let HardwareCommand::SetLighting { device_id, .. } = &cmd {
                        self.remember(&device_id.clone(), &cmd);
                    } else if matches!(cmd, HardwareCommand::SyncLighting { .. }) {
                        self.remember("", &cmd);
                    }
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
        let mut changed = false;
        let mut stored = false;
        let mut later = Vec::new();
        for event in events {
            match event {
                DeckEvent::Hardware(command) => self.run_hardware(command),
                DeckEvent::SaveHardware(device_id, command) => {
                    self.save_hardware(&device_id, command);
                    stored = true;
                }
                DeckEvent::Edit(edit) => {
                    edit(&mut self.config);
                    changed = true;
                }
                // New settings end running actions, so these wait until the settings are in use.
                event @ (DeckEvent::Run(_) | DeckEvent::PreviewRing(..)) => later.push(event),
                DeckEvent::ToggleStartWithWindows => self.toggle_start_with_windows(),
                DeckEvent::OpenConfigFile => self.open_config_in_editor(),
                DeckEvent::ReloadConfig => match config_path() {
                    Ok(path) => {
                        self.load_config(&path, "The settings file was loaded again");
                    }
                    Err(e) => self.set_banner(e),
                },
                DeckEvent::ImportConfig(path) => {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO,
                    };
                    let trusted = unsafe {
                        MessageBoxW(
                            self.hwnd,
                            w!("Imported actions can run commands, send clipboard text to web services, or change system settings automatically. Only import settings from a source you trust. Continue?"),
                            w!("Import LogiFeather settings"),
                            MB_ICONWARNING | MB_YESNO | MB_DEFBUTTON2,
                        ) == IDYES
                    };
                    if trusted && self.load_config(&path, "The settings were imported") {
                        self.save_config();
                    }
                }
                DeckEvent::ExportConfig(path) => {
                    let result = self.config.export_to(&path);
                    self.set_banner(match result {
                        Ok(()) => format!("Exported to {}", path.display()),
                        Err(e) => format!("The settings were not exported: {e}"),
                    });
                }
                DeckEvent::Notice(text) => self.set_banner(text),
                DeckEvent::SaveAiApiKey(plain) => {
                    match logifeather::remap::web::protect_owned_key(plain) {
                        Ok(key) => {
                            self.config.general.ai_endpoint.api_key_protected = key;
                            changed = true;
                            self.set_banner("API key protected for this Windows account".into());
                        }
                        Err(error) => self.set_banner(error),
                    }
                }
                DeckEvent::ClearAiApiKey => {
                    self.config.general.ai_endpoint.api_key_protected.clear();
                    changed = true;
                    self.set_banner("Saved API key removed".into());
                }
                DeckEvent::DetectLocalAiModels(provider) => {
                    self.local_ai_models = Rc::default();
                    self.set_banner(format!("Checking {} for local models", provider.label()));
                    self.remap_engine.detect_local_models(provider);
                }
                DeckEvent::Refresh => self.refresh_devices(),
                DeckEvent::Quit => unsafe { PostQuitMessage(0) },
            }
        }
        if changed || stored {
            self.save_config();
        }
        if changed {
            self.use_config();
        } else if stored {
            self.sync_saved_devices();
        }
        for event in later {
            match event {
                DeckEvent::Run(action) => self.remap_engine.execute_action(&action),
                DeckEvent::PreviewRing(bubbles, title) => {
                    self.ring_is_preview = true;
                    self.show_ring(cursor(), bubbles, &title);
                }
                _ => {}
            }
        }
        self.sync_ui();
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
            TrayMenuAction::OpenActionsRing => {
                let exe = self.foreground_exe.clone();
                self.toggle_ring(cursor(), exe.as_deref());
            }
            TrayMenuAction::Hardware(command) => self.run_hardware(command),
            TrayMenuAction::SaveHardware(device_id, command) => {
                self.save_hardware(&device_id, command);
                self.save_config();
                self.sync_saved_devices();
                self.sync_ui();
            }
            TrayMenuAction::ToggleRemapping => {
                self.config.general.enable_remapping = !self.config.general.enable_remapping;
                self.save_config();
                self.use_config();
                self.sync_ui();
            }
            TrayMenuAction::ToggleStartWithWindows => {
                self.toggle_start_with_windows();
                self.sync_ui();
            }
            TrayMenuAction::OpenConfigFile => self.open_config_in_editor(),
            TrayMenuAction::RefreshDevices => self.refresh_devices(),
            TrayMenuAction::Quit => unsafe {
                PostQuitMessage(0);
            },
        }
    }
}

fn cursor() -> (i32, i32) {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    (point.x, point.y)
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
        WM_FLOW_WAKEUP => {
            (*ptr).on_flow_wakeup();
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
            (*ptr).ring_haptic(HapticEvent::RingHover);
            LRESULT(0)
        }
        WM_ACTIONS_RING_FOLDER_OPEN => {
            (*ptr).ring_haptic(HapticEvent::FolderOpen);
            LRESULT(0)
        }
        WM_ACTIONS_RING_SELECTED | WM_ACTIONS_RING_CLOSED | WM_ACTIONS_RING_DIAL_STEP => {
            let ctrl = &mut *ptr;
            // The message can come from a ring that was replaced in the meantime.
            let current = ctrl.actions_ring.as_ref().map(|r| r.hwnd().0 as isize);
            if current == Some(lparam.0) {
                match msg {
                    WM_ACTIONS_RING_SELECTED => ctrl.on_ring_selected(),
                    WM_ACTIONS_RING_DIAL_STEP => ctrl.on_ring_dial(),
                    _ => ctrl.close_ring(),
                }
            }
            LRESULT(0)
        }
        WM_SHOW_EXISTING_INSTANCE => {
            (*ptr).open_deck();
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            let _ = SetTimer(hwnd, TIMER_HOTPLUG_DEBOUNCE, 950, None);
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, wparam.0);
            match wparam.0 {
                TIMER_HOTPLUG_DEBOUNCE => (*ptr).refresh_devices(),
                TIMER_BANNER => {
                    (*ptr).status_banner = None;
                    (*ptr).sync_ui();
                }
                _ => {}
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
