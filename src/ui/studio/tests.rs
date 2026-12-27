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

/// A gaming mouse without lighting, haptic feedback or a wheel that changes its mode.
fn gaming_mouse() -> DeviceSnapshot {
    let mouse = mouse();
    let controls = vec![
        control(0x52, "Middle Button"),
        control(0x53, "Back"),
        control(0x56, "Forward"),
    ];
    let name = "G305 LIGHTSPEED";
    DeviceSnapshot {
        id: "gaming:1".into(),
        name: name.into(),
        kind: DeviceKind::Mouse,
        transport: TransportType::Lightspeed,
        online: true,
        battery: mouse.battery,
        dpi: mouse.dpi,
        report_rate: Some(ReportRateState {
            current_hz: 1000,
            supported_hz: vec![125, 250, 500, 1000],
            extended: false,
        }),
        onboard_profiles: keyboard().onboard_profiles,
        onboard_memory: keyboard().onboard_memory,
        silhouette: Some(catalog::silhouette(DeviceKind::Mouse, name, &controls)),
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
        SmartAction {
            id: "action-3".into(),
            name: "With a program".into(),
            trigger: SmartActionTrigger::OnAppFocus {
                exe: "Spotify.exe".into(),
            },
            ..Default::default()
        },
        SmartAction {
            id: "action-4".into(),
            name: "With a shortcut".into(),
            trigger: SmartActionTrigger::Hotkey {
                modifiers: vec![KeyMod::Shift],
                key: "N".into(),
            },
            ..Default::default()
        },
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
    let entry = |usage, layer, action| KeycontrolEntry {
        usage,
        layer,
        action,
    };
    let device = config.devices.entry("keyboard:1".into()).or_default();
    device.keycontrol = vec![
        entry(0x04, KeycontrolLayer::Base, RemapAction::OpenActionsRing),
        entry(0x05, KeycontrolLayer::CtrlMod, RemapAction::ToggleMicMute),
    ];
    config
}

fn data() -> DeckData {
    DeckData {
        snapshots: Rc::new(vec![mouse(), keyboard(), gaming_mouse()]),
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
        match event {
            DeckEvent::Edit(change) => change(Rc::make_mut(&mut data.config)),
            DeckEvent::SaveHardware(id, command) => {
                let config = Rc::make_mut(&mut data.config);
                config.devices.entry(id).or_default().record(&command);
            }
            _ => {}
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

const DEVICES: [&str; 3] = ["mouse:1", "keyboard:1", "gaming:1"];
const PAGES: [Page; 9] = [
    Page::Sensitivity,
    Page::Assignments,
    Page::Ring,
    Page::Haptics,
    Page::Onboard,
    Page::Lighting,
    Page::Smart,
    Page::Profiles,
    Page::Settings,
];

fn pages_of(data: &DeckData, device: &str) -> Vec<Page> {
    let studio = on_page(data, Page::Settings, device);
    studio.visible_pages().into_iter().map(|(p, ..)| p).collect()
}

#[test]
fn each_device_shows_only_its_own_pages() {
    use Page::*;
    let mut data = data();
    let global = [Smart, Profiles, Settings];
    let with_global = |own: &[Page]| [own, &global[..]].concat();
    let keyboard = with_global(&[Assignments, Lighting, Onboard]);
    assert_eq!(pages_of(&data, "keyboard:1"), keyboard);
    let productivity = with_global(&[Sensitivity, Assignments, Ring, Haptics]);
    assert_eq!(pages_of(&data, "mouse:1"), productivity);
    let gaming = with_global(&[Sensitivity, Assignments, Onboard]);
    assert_eq!(pages_of(&data, "gaming:1"), gaming);

    // The setting adds the ring to every mouse, but never to a keyboard.
    let config = Rc::make_mut(&mut data.config);
    config.general.actions_ring_all_mice = true;
    let gaming = with_global(&[Sensitivity, Assignments, Onboard, Ring]);
    assert_eq!(pages_of(&data, "gaming:1"), gaming);
    assert_eq!(pages_of(&data, "keyboard:1"), keyboard);
}

#[test]
fn leaves_pages_that_the_device_does_not_have() {
    let data = data();
    let mut studio = Studio::new(data.clone());
    assert_eq!(studio.page, Page::Sensitivity);
    studio.open(Page::Ring);
    studio.scroll = 120.0;
    studio.select_device("keyboard:1");
    assert_eq!((studio.page, studio.scroll), (Page::Assignments, 0.0));
    // A page that both devices have stays open.
    studio.select_device("mouse:1");
    assert_eq!(studio.page, Page::Assignments);

    // The device goes away while one of its pages is open.
    studio.open(Page::Haptics);
    studio.scroll = 120.0;
    let mut fewer = data;
    Rc::make_mut(&mut fewer.snapshots).remove(0);
    studio.set_data(fewer);
    assert_eq!((studio.page, studio.scroll), (Page::Assignments, 0.0));
    // Pages for the whole program do not depend on a device.
    studio.open(Page::Settings);
    studio.set_data(DeckData::default());
    assert_eq!(studio.page, Page::Settings);
}

/// Finds the area on the page of `start` that does what `hit` looks for.
fn find_area(ui: &mut Ui, start: impl Fn() -> Studio, hit: impl Fn(&Studio) -> bool) -> RectF {
    settle(&mut start(), ui);
    let areas = ui.hot_areas();
    let found = areas.into_iter().find(|area| {
        let mut trial = start();
        // The area before may have opened a menu.
        ui.close_menu();
        settle(&mut trial, ui);
        press(&mut trial, ui, *area);
        hit(&trial)
    });
    found.expect("one of the areas does it")
}

#[test]
fn keys_are_assigned_per_layer() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let start = || {
        let mut studio = on_page(&data, Page::Assignments, "keyboard:1");
        studio.layer = KeycontrolLayer::AltMod;
        studio
    };
    let key = find_area(&mut ui, start, |studio| studio.key == Some(0x06));
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, key);
    assert_eq!(studio.key, Some(0x06));

    // The picker stores the choice for this key and layer only.
    let binding = keycontrol::KeyBinding {
        device_id: "keyboard:1".into(),
        profile: None,
        layer: KeycontrolLayer::AltMod,
        usage: 0x06,
    };
    let entries = |studio: &Studio| studio.data.config.devices["keyboard:1"].keycontrol.clone();
    let before = entries(&studio).len();
    studio.apply_choice(picker::Target::Key(binding), RemapAction::ToggleMicMute);
    settle(&mut studio, &mut ui);
    let stored = entries(&studio);
    assert_eq!(stored.len(), before + 1);
    let last = stored.last().unwrap();
    assert_eq!((last.usage, last.layer), (0x06, KeycontrolLayer::AltMod));
    assert_eq!(last.action, RemapAction::ToggleMicMute);
}

#[test]
fn game_mode_keys_are_chosen_on_the_drawing() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let start = || {
        let mut studio = on_page(&data, Page::Assignments, "keyboard:1");
        studio.picks_game_keys = true;
        studio
    };
    let disabled = |studio: &Studio| {
        let keyboard = &studio.data.snapshots[1];
        keyboard.disabled_keys.as_ref().unwrap().disabled.clone()
    };
    let key = find_area(&mut ui, start, |studio| disabled(studio).contains(&0x04));
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, key);
    assert_eq!(disabled(&studio), [0xE3, 0x65, 0x04]);
    assert_eq!(studio.key, None);
    press(&mut studio, &mut ui, key);
    assert_eq!(disabled(&studio), [0xE3, 0x65]);
}

#[test]
fn a_silenced_ring_trigger_turns_ring_haptics_on() {
    let mut data = data();
    let config = Rc::make_mut(&mut data.config);
    config.general.actions_ring_haptic = false;
    let device = config.devices.entry("mouse:1".into()).or_default();
    device.haptic_triggers.dial_notch.enabled = false;
    let mut ui = Ui::new(canvas(1.0));
    // Low enough to show the switches of the ring.
    let start = || {
        let mut studio = on_page(&data, Page::Haptics, "mouse:1");
        studio.max_scroll = 400.0;
        studio.scroll = 400.0;
        studio
    };
    let triggers = |studio: &Studio| studio.saved("mouse:1").haptic_triggers;
    let on = |studio: &Studio| studio.data.config.general.actions_ring_haptic;
    // The height of the cards is only known after the first frames.
    settle(&mut start(), &mut ui);
    find_area(&mut ui, start, |studio| {
        on(studio) && triggers(studio).dial_notch.enabled
    });
}

#[test]
fn lighting_tabs_start_their_effect() {
    use lighting::Tab;
    let data = data();
    let mut ui = Ui::new(canvas(1.25));
    let effect = |studio: &Studio| {
        let shown = studio.data.snapshots[1].lighting.as_ref().unwrap().effect;
        let saved = studio.data.config.devices["keyboard:1"].lighting_effect;
        assert_eq!(saved, Some(shown));
        shown
    };
    let mut studio = on_page(&data, Page::Lighting, "keyboard:1");
    settle(&mut studio, &mut ui);
    // The first areas after the header and the rail belong to the row of tabs.
    let row = ui.hot_areas().into_iter().filter(|a| a.left > RAIL_W && a.top > HEADER_H);
    let tabs: Vec<_> = row.take(5).collect();
    for (i, expected) in [
        (2, RgbEffectKind::CustomAnimation),
        (3, RgbEffectKind::ScreenSampler),
        (4, RgbEffectKind::AudioVisualizer),
        (1, RgbEffectKind::PerKey),
    ] {
        press(&mut studio, &mut ui, tabs[i]);
        assert_eq!(effect(&studio), expected);
        snapshot(&mut studio, &mut ui, &format!("Lighting-{expected:?}"));
    }
    // The presets open without a change until one of them is chosen.
    press(&mut studio, &mut ui, tabs[0]);
    assert_eq!(studio.lighting_tab, Some(Tab::Presets));
    assert_eq!(effect(&studio), RgbEffectKind::PerKey);
}

#[test]
fn every_page_settles_at_every_scale() {
    let data = data();
    for scale in [0.8, 1.0, 1.25, 2.0] {
        let mut ui = Ui::new(canvas(scale));
        for device in DEVICES {
            for page in pages_of(&data, device) {
                let mut studio = on_page(&data, page, device);
                if scale != 1.25 {
                    settle(&mut studio, &mut ui);
                    continue;
                }
                let name = format!("{:?}-{}", page, &device[..5]);
                snapshot(&mut studio, &mut ui, &name);
                assert!(!ui.hot_areas().is_empty(), "{name}");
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
        RemapAction::Plugin {
            action: PluginAction::VscodeQuickOpen,
        },
        RemapAction::RingDial {
            dial: RingDialKind::Zoom,
            step: 1,
        },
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
    let mut studio = on_page(&data, Page::Assignments, "keyboard:1");
    studio.key = Some(0x05);
    studio.layer = KeycontrolLayer::CtrlMod;
    show(&mut studio, "Keycontrol-ctrl");
    studio.picks_game_keys = true;
    show(&mut studio, "Keycontrol-game");
    for id in ["action-3", "action-4"] {
        let mut studio = on_page(&data, Page::Smart, "mouse:1");
        studio.smart_id = Some(id.into());
        show(&mut studio, &format!("Smart-{id}"));
    }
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
        for page in PAGES {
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
    std::thread::scope(|scope| {
        for device in DEVICES {
            scope.spawn(move || click_device_page(page, device));
        }
    });
}

fn click_device_page(page: Page, device: &str) {
    let data = data();
    if !pages_of(&data, device).contains(&page) {
        return;
    }
    let name = format!("logifeather-{}-{page:?}-{}.toml", std::process::id(), &device[..5]);
    let file = std::env::temp_dir().join(name);
    let mut ui = Ui::new(canvas(1.0));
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
            studio.data.config.export_to(&file).unwrap();
        }
        if offset >= max_scroll {
            break;
        }
        offset += 500.0;
    }
    let _ = std::fs::remove_file(file);
}

macro_rules! click_tests {
    ($($name:ident => $page:ident),*) => {$(
        #[test]
        fn $name() {
            click_everything(Page::$page);
        }
    )*};
}
click_tests! {
    click_sensitivity => Sensitivity,
    click_assignments => Assignments,
    click_haptics => Haptics,
    click_onboard => Onboard,
    click_lighting => Lighting,
    click_smart_actions => Smart,
    click_ring => Ring,
    click_profiles => Profiles,
    click_settings => Settings
}
