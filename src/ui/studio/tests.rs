use super::*;
use crate::catalog;
use crate::config::{trigger_to_key, ProfileLighting};
use crate::remap::smart_action_presets;
use crate::types::*;
use crate::ui::canvas::SoftwareCanvas;

fn control(cid: u16, name: &str) -> ReprogControlInfo {
    ReprogControlInfo {
        cid,
        tid: 0,
        name: name.into(),
        flags: 0,
        divertable: true,
        persist_divertable: false,
        raw_xy_capable: cid == 0xC3,
        diverted: false,
    }
}

fn mouse() -> DeviceSnapshot {
    let controls = [
        (0x52, "Middle Button"),
        (0x53, "Back"),
        (0x56, "Forward"),
        (0xC3, "Gesture"),
        (0xC4, "SmartShift"),
        (0xD7, "Action"),
        (0x1A0, "Haptic Panel"),
    ]
    .map(|(cid, name)| control(cid, name))
    .to_vec();
    let stage = |dpi_x, color| DpiStage {
        dpi_x,
        dpi_y: None,
        color_rgb: color,
    };
    let name = "MX Master 4";
    DeviceSnapshot {
        id: "mouse:1".into(),
        name: name.into(),
        kind: DeviceKind::Mouse,
        transport: TransportType::LogiBolt,
        online: true,
        firmware_version: Some("RBM 24.00".into()),
        supported_features: vec![(0x2202, 3)],
        battery: Some(BatteryInfo {
            percentage: 82,
            charging: ChargingState::Discharging,
            millivolts: Some(3910),
            source: BatterySource::UnifiedBattery1004,
        }),
        dpi: Some(DpiState {
            current_dpi: 1000,
            default_dpi: 1000,
            min_dpi: 200,
            max_dpi: 8000,
            step_dpi: 50,
            presets: vec![800, 1000, 3200],
            active_stage: 1,
            sensor_index: 0,
        }),
        dpi_profile: Some(DpiProfile {
            active_stage: 1,
            default_stage: 1,
            shift_stage: Some(0),
            stages: vec![
                stage(800, STAGE_COLORS[0]),
                stage(1000, STAGE_COLORS[1]),
                stage(3200, STAGE_COLORS[2]),
            ],
        }),
        report_rate: Some(ReportRateState {
            current_hz: 1000,
            supported_hz: vec![125, 250, 500, 1000, 2000, 4000],
            extended: true,
        }),
        sensor: Some(SensorSettings {
            angle_snapping: Some(false),
            lift_off_mm: Some(2),
        }),
        smartshift: Some(SmartShiftState {
            wheel_mode: WheelMode::Ratchet,
            auto_disengage: true,
            threshold: 25,
            default_threshold: 25,
            enhanced: true,
        }),
        hires_scroll: Some(HiResScrollState {
            hires_enabled: true,
            inverted: false,
            ratchet_engaged: true,
        }),
        thumbwheel: Some(ThumbwheelState {
            native_resolution: 18,
            diverted_resolution: 120,
            inverted: false,
            diverted: false,
            touch_capable: true,
            proxy_capable: true,
        }),
        haptic: Some(HapticState {
            supported: true,
            enabled: true,
            level: 60,
        }),
        host_switch: Some(HostSwitchState {
            num_hosts: 3,
            current_host: 0,
            host_names: vec!["DESKTOP".into(), "LAPTOP".into(), String::new()],
        }),
        silhouette: Some(catalog::silhouette(DeviceKind::Mouse, name, &controls)),
        controls,
        ..Default::default()
    }
}

fn onboard_slot(slot_index: u8, name: &str) -> OnboardSlotProfile {
    let button = |button_index, gshift, action| OnboardButtonSlot {
        button_index,
        gshift,
        action,
    };
    let buttons = [
        MouseButtonKind::Left,
        MouseButtonKind::Right,
        MouseButtonKind::Middle,
        MouseButtonKind::Back,
    ];
    let mut button_mappings: Vec<_> = (0..)
        .zip(buttons)
        .map(|(i, b)| button(i, false, OnboardButtonAction::Mouse { button: b }))
        .collect();
    button_mappings.push(button(
        4,
        false,
        OnboardButtonAction::Key {
            modifiers: vec![KeyMod::Ctrl, KeyMod::Shift],
            usage: 0x04,
        },
    ));
    button_mappings.push(button(5, false, OnboardButtonAction::Raw { bytes: [0; 4] }));
    button_mappings.push(button(4, true, OnboardButtonAction::Disabled));
    OnboardSlotProfile {
        slot_index,
        enabled: slot_index < 4,
        name: name.into(),
        dpi_stages: vec![400, 800, 1600],
        default_dpi_idx: 1,
        shift_dpi_idx: Some(0),
        button_mappings,
        hardware_writable: slot_index != 3,
        ..Default::default()
    }
}

fn keyboard() -> DeviceSnapshot {
    let controls: Vec<_> = (0..12).map(|i| control(0xE0 + i, "F")).collect();
    let name = "G515 LIGHTSPEED TKL";
    let layout = crate::ui::keys::layout(SilhouetteKind::TklKeyboard);
    let mut colors = PerKeyColors::default();
    for usage in [0x04, 0x07, 0x16, 0x1A] {
        colors.insert(usage, [0xFF, 0x9F, 0x0A]);
    }
    DeviceSnapshot {
        id: "keyboard:1".into(),
        name: name.into(),
        kind: DeviceKind::Keyboard,
        transport: TransportType::Lightspeed,
        online: true,
        battery: Some(BatteryInfo {
            percentage: 12,
            charging: ChargingState::Charging,
            millivolts: None,
            source: BatterySource::UnifiedBattery1004,
        }),
        lighting: Some(LightingState {
            protocol: LightingProtocol::RgbEffects8071,
            effect: RgbEffectKind::PerKey,
            rgb: [0x00, 0x47, 0xFF],
            brightness: 80,
            speed: 50,
            software_control: true,
        }),
        per_key_lighting: Some(PerKeyLightingState {
            supported_keys: layout.map(|k| k.usage).collect(),
            colors: Some(colors),
        }),
        keyboard_features: Some(KeyboardFeaturesState {
            fn_inverted: Some(true),
            game_mode_enabled: Some(false),
        }),
        disabled_keys: Some(DisabledKeysState {
            selectable: None,
            max_keys: 4,
            disabled: vec![0xE3, 0x65],
        }),
        onboard_profiles: Some(OnboardProfileState {
            mode: OnboardMode::SoftwareControl,
            active_slot: 1,
            slot_count: 5,
        }),
        onboard_memory: Some(OnboardMemoryState {
            host_mode: true,
            active_slot: 1,
            slots: ["Desktop", "Shooter", "Read only", "", ""]
                .iter()
                .zip(1..)
                .map(|(name, i)| onboard_slot(i, name))
                .collect(),
        }),
        silhouette: Some(catalog::silhouette(DeviceKind::Keyboard, name, &controls)),
        controls,
        ..Default::default()
    }
}

fn receivers() -> Vec<ReceiverInfo> {
    let receiver = |id: &str, name: &str, protocol, max_slots, status| ReceiverInfo {
        receiver_id: id.into(),
        name: name.into(),
        protocol,
        max_slots,
        slots: vec![ReceiverSlotInfo {
            slot: 1,
            device_name: "MX Master 4".into(),
            kind: DeviceKind::Mouse,
            online: true,
            ..Default::default()
        }],
        can_pair: true,
        can_unpair: true,
        pairing_status: status,
    };
    let passkey = PairingStatus::PasskeyRequired {
        passkey: "482913".into(),
    };
    vec![
        receiver("a", "Logi Bolt Receiver", ReceiverProtocol::Bolt, 6, passkey),
        receiver(
            "b",
            "LIGHTSPEED Receiver",
            ReceiverProtocol::Lightspeed,
            1,
            PairingStatus::Idle,
        ),
    ]
}

fn config() -> AppConfig {
    use SmartActionStep::*;
    let mut config = AppConfig::default();
    config.app_profiles[0].enabled = true;
    config.app_profiles[0].lighting = Some(ProfileLighting {
        effect: RgbEffectKind::Static,
        rgb: [0x34, 0xC7, 0x59],
        brightness: 70,
    });
    let every_step = vec![
        KeyTap { key: "A".into() },
        KeyDown { key: "B".into() },
        KeyUp { key: "B".into() },
        KeyChord {
            modifiers: vec![KeyMod::Ctrl, KeyMod::Shift],
            key: "P".into(),
        },
        MouseButton {
            button: MouseButtonKind::Left,
            press: PressKind::Click,
        },
        MouseScroll { dx: 0, dy: -3 },
        DelayMs { ms: 120 },
        TextPaste {
            text: "Hello".into(),
        },
        LaunchApp {
            program: "notepad.exe".into(),
            args: vec!["a file.txt".into()],
        },
        OpenUrl {
            url: "https://example.com".into(),
        },
        Media {
            action: MediaAction::PlayPause,
        },
        System {
            action: SysAction::Copy,
        },
        Device {
            action: DeviceControlAction::CycleDpi,
        },
        HapticPulse {
            waveform: HapticWaveform::Knock,
        },
        SwitchProfile {
            profile: "Gaming".into(),
        },
        LightingPreset {
            effect: RgbEffectKind::Static,
            rgb: [0, 71, 255],
            brightness: 40,
        },
    ];
    config.smart_actions = vec![
        SmartAction {
            id: "action-1".into(),
            name: "Everything".into(),
            repeat_mode: MacroRepeatMode::Sequence,
            on_release_steps: every_step[..2].to_vec(),
            steps: every_step,
            ..Default::default()
        },
        smart_action_presets().remove(0),
    ];
    let child = config.actions_ring[0].clone();
    config.actions_ring[2].folder_children = vec![child.clone(), child];
    config.actions_ring[2].label = "Clipboard".into();
    let smart = RemapAction::SmartAction {
        id: "action-1".into(),
    };
    let device = config.devices.entry("mouse:1".into()).or_default();
    let key = trigger_to_key(LogicalTrigger::ActionButton);
    device.bindings.insert(key, smart);
    config
}

fn data() -> DeckData {
    DeckData {
        snapshots: Rc::new(vec![mouse(), keyboard()]),
        config: Rc::new(config()),
        receivers: Rc::new(receivers()),
        startup_registered: true,
        foreground_exe: Some("Code.exe".into()),
        active_profile: Some("Code Editors".into()),
        banner: None,
    }
}

fn canvas(scale: f32) -> SoftwareCanvas {
    let px = |v: f32| (v * scale).round() as i32;
    SoftwareCanvas::new(px(WIDTH), px(HEIGHT), scale).unwrap()
}

fn on_page(data: &DeckData, page: Page, device: &str) -> Studio {
    let mut studio = Studio::new(data.clone());
    studio.page = page;
    studio.device = Some(device.to_owned());
    studio
}

/// Runs muted frames as the window does, then applies the changes to the data.
fn settle(studio: &mut Studio, ui: &mut Ui) {
    ui.cv.begin(Default::default());
    for round in 0..6 {
        let unsettled = studio.frame(ui);
        if round > 0 && !unsettled && !ui.has_pick() {
            break;
        }
    }
    let mut data = studio.data.clone();
    for event in std::mem::take(&mut studio.outbox) {
        if let DeckEvent::Edit(change) = event {
            change(Rc::make_mut(&mut data.config));
        }
    }
    studio.set_data(data);
    ui.edit = None;
    studio.requests.clear();
}

fn snapshot(studio: &mut Studio, ui: &mut Ui, name: &str) {
    settle(studio, ui);
    let rect = ui.cv.full_rect();
    ui.cv.begin(rect);
    assert!(!studio.frame(ui), "{name} is still changing its layout");
    ui.cv.save_snapshot(name);
}

const DEVICES: [&str; 2] = ["mouse:1", "keyboard:1"];

#[test]
fn every_page_settles_at_every_scale() {
    let data = data();
    for scale in [0.8, 1.0, 1.25, 2.0] {
        let mut ui = Ui::new(canvas(scale));
        for (page, title, _) in Page::ALL {
            for device in DEVICES {
                let mut studio = on_page(&data, page, device);
                if scale != 1.25 {
                    settle(&mut studio, &mut ui);
                    continue;
                }
                let name = format!("{:?}-{}", page, &device[..5]);
                snapshot(&mut studio, &mut ui, &name);
                assert!(!ui.hot_areas().is_empty(), "{title}");
                if studio.max_scroll > 0.0 {
                    studio.scroll = studio.max_scroll;
                    snapshot(&mut studio, &mut ui, &format!("{name}-end"));
                }
            }
        }
    }
}

#[test]
fn sheets_menus_and_editors() {
    use super::assignments::Binding;
    use super::picker::{Picker, Target};
    let data = data();
    let mut ui = Ui::new(canvas(1.25));
    let mut show = |studio: &mut Studio, name: &str| snapshot(studio, &mut ui, name);
    for action in [
        RemapAction::KeyChord {
            modifiers: vec![KeyMod::Ctrl, KeyMod::Shift],
            key: "P".into(),
        },
        RemapAction::SmartAction {
            id: "action-1".into(),
        },
        RemapAction::DpiCycleUp,
        RemapAction::System {
            action: SysAction::Copy,
        },
        RemapAction::LaunchCommand {
            program: "notepad.exe".into(),
            args: vec!["a b.txt".into()],
        },
        RemapAction::ToggleGameMode,
    ] {
        let mut studio = on_page(&data, Page::Assignments, "mouse:1");
        let target = Target::Control(Binding {
            device_id: "mouse:1".into(),
            scope: Scope::Device,
            gshift: false,
            trigger: LogicalTrigger::MouseBack,
        });
        studio.picker = Some(Picker::new(target, "Back", &action));
        let name = action_icon_name(&action);
        show(&mut studio, &format!("Picker-{name}"));
    }
    let mut studio = on_page(&data, Page::Assignments, "mouse:1");
    studio.control = Some(LogicalTrigger::GestureButton);
    show(&mut studio, "Gesture");
    studio.scope = Scope::Profile(0);
    studio.control = Some(LogicalTrigger::ThumbwheelLeft);
    show(&mut studio, "Thumbwheel");
    let mut studio = on_page(&data, Page::Ring, "mouse:1");
    studio.ring_slot = 2;
    show(&mut studio, "Ring-folder");
    studio.ring_child = Some(1);
    show(&mut studio, "Ring-child");
    let mut offline = data.clone();
    Rc::make_mut(&mut offline.snapshots)[0].online = false;
    offline.banner = Some("The device did not answer in time".into());
    let mut studio = on_page(&offline, Page::Sensitivity, "mouse:1");
    show(&mut studio, "Offline");

    let mut studio = on_page(&data, Page::Sensitivity, "mouse:1");
    ui.open_menu(
        Id("thumbwheel-mode", 0),
        RectF::xywh(740.0, 640.0, 200.0, 28.0),
        Some(3),
        (1..30).map(|n| format!("Item {n}")).collect(),
    );
    snapshot(&mut studio, &mut ui, "Menu");
}

#[test]
fn pages_without_devices_or_settings() {
    let mut ui = Ui::new(canvas(1.0));
    let mut empty = AppConfig::default();
    empty.app_profiles.clear();
    let mut bare = mouse();
    bare = DeviceSnapshot {
        id: bare.id,
        name: bare.name,
        ..Default::default()
    };
    for snapshots in [vec![], vec![bare]] {
        let data = DeckData {
            snapshots: Rc::new(snapshots),
            config: Rc::new(empty.clone()),
            banner: Some("The device did not answer".into()),
            ..Default::default()
        };
        for (page, ..) in Page::ALL {
            let mut studio = on_page(&data, page, "mouse:1");
            settle(&mut studio, &mut ui);
        }
    }
}

/// Presses the center of an area, then releases it a little further to the right.
fn press(studio: &mut Studio, ui: &mut Ui, area: RectF) {
    let (x, y) = area.center();
    ui.mouse = (x, y);
    ui.input.click = Some((x, y));
    settle(studio, ui);
    if ui.dragging() {
        ui.mouse.0 += 20.0;
        settle(studio, ui);
        ui.input.released = true;
        settle(studio, ui);
        ui.end_drag();
    }
}

fn click_everything(page: Page) {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    for device in DEVICES {
        let mut offset = 0.0;
        loop {
            let start = |ui: &mut Ui| {
                let mut studio = on_page(&data, page, device);
                ui.mouse = (-999.0, -999.0);
                ui.close_menu();
                settle(&mut studio, ui);
                studio.scroll = f32::min(offset, studio.max_scroll);
                settle(&mut studio, ui);
                studio
            };
            let max_scroll = start(&mut ui).max_scroll;
            for area in ui.hot_areas() {
                let mut studio = start(&mut ui);
                press(&mut studio, &mut ui, area);
                if ui.menu_open() {
                    // The menu is on top, so its rows are the last areas.
                    let rows = ui.hot_areas();
                    let row = rows[rows.len() / 2];
                    press(&mut studio, &mut ui, row);
                    assert!(!ui.menu_open());
                }
                studio.data.config.export_to(&temp_file()).unwrap();
            }
            if offset >= max_scroll {
                break;
            }
            offset += 500.0;
        }
    }
}

fn temp_file() -> PathBuf {
    let thread = std::thread::current();
    let test = thread.name().unwrap_or_default().replace("::", "-");
    std::env::temp_dir().join(format!("logifeather-{}-{test}.toml", std::process::id()))
}

macro_rules! click_tests {
    ($($name:ident => $page:ident),*) => {$(
        #[test]
        fn $name() {
            click_everything(Page::$page);
            let _ = std::fs::remove_file(temp_file());
        }
    )*};
}
click_tests! {
    click_sensitivity => Sensitivity,
    click_assignments => Assignments,
    click_onboard => Onboard,
    click_lighting => Lighting,
    click_smart_actions => Smart,
    click_ring => Ring,
    click_profiles => Profiles,
    click_settings => Settings
}
