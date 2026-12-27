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
        SmartAction {
            id: "action-5".into(),
            name: "Again and again".into(),
            trigger: SmartActionTrigger::IntervalSecs { seconds: 90 },
            steps: vec![Action {
                action: Box::new(RemapAction::ToggleMicMute),
            }],
            ..Default::default()
        },
    ];
    config.custom_adjustments = vec![CustomAdjustmentConfig {
        id: "adjustment-1".into(),
        name: "Layers".into(),
        ..Default::default()
    }];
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
        local_ai_models: Rc::new(Vec::new()),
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
const PAGES: [Page; 10] = [
    Page::Sensitivity,
    Page::Assignments,
    Page::GameMode,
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
    let keyboard = with_global(&[Assignments, GameMode, Lighting, Onboard]);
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

    // A keyboard without the feature has no page for it.
    let plain = &mut Rc::make_mut(&mut data.snapshots)[1];
    (plain.keyboard_features, plain.disabled_keys) = (None, None);
    let keyboard = with_global(&[Assignments, Lighting, Onboard]);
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
    let start = || on_page(&data, Page::GameMode, "keyboard:1");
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

/// Opens every menu on the page of `start` and chooses the entry that is `from_end` lines above
/// the end of it, until `hit` finds what it looks for.
fn choose_somewhere(start: impl Fn() -> Studio, from_end: usize, hit: impl Fn(&Studio) -> bool) {
    let mut ui = Ui::new(canvas(1.0));
    settle(&mut start(), &mut ui);
    let areas = ui.hot_areas();
    let found = areas.into_iter().any(|area| {
        let mut trial = start();
        ui.close_menu();
        settle(&mut trial, &mut ui);
        press(&mut trial, &mut ui, area);
        let rows = ui.hot_areas();
        if ui.menu_open() && rows.len() >= from_end {
            press(&mut trial, &mut ui, rows[rows.len() - from_end]);
        }
        hit(&trial)
    });
    assert!(found, "one of the menus does it");
}

/// [`on_page`], scrolled down to where the wanted control is.
fn scrolled(data: &DeckData, page: Page, device: &str, scroll: f32) -> Studio {
    let mut studio = on_page(data, page, device);
    (studio.max_scroll, studio.scroll) = (scroll, scroll);
    studio
}

#[test]
fn game_mode_presets_are_applied_saved_and_deleted() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let start = || {
        let mut studio = scrolled(&data, Page::GameMode, "keyboard:1", 400.0);
        studio.new_name = "Raid".into();
        studio
    };
    settle(&mut start(), &mut ui);
    let disabled = |studio: &Studio| {
        let keyboard = &studio.data.snapshots[1];
        keyboard.disabled_keys.as_ref().unwrap().disabled.clone()
    };
    // Windows key, Menu, left Alt and Caps Lock. The keyboard has no room for a fifth key.
    find_area(&mut ui, start, |s| disabled(s) == [0xE3, 0x65, 0xE2, 0x39]);

    let presets = |studio: &Studio| studio.saved("keyboard:1").game_mode_presets;
    let save = find_area(&mut ui, start, |s| !presets(s).is_empty());
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, save);
    let expected = GameModePreset {
        name: "Raid".into(),
        disabled_keys: vec![0xE3, 0x65],
    };
    assert_eq!(presets(&studio), [expected]);
    assert_eq!(studio.new_name, "");
    // Without a name, nothing is saved.
    press(&mut studio, &mut ui, save);
    assert_eq!(presets(&studio).len(), 1);
}

#[test]
fn gshift_has_a_switch_and_a_key_of_its_own() {
    let data = data();
    let start = || on_page(&data, Page::Assignments, "keyboard:1");
    let mut ui = Ui::new(canvas(1.0));
    find_area(&mut ui, start, |studio| studio.layer == KeycontrolLayer::GShift);
    let key = |studio: &Studio| studio.saved("keyboard:1").gshift_trigger_key;
    // The six choices end with Pause.
    for (from_end, usage) in [(5, 0x39), (4, 0xE6), (3, 0x65), (2, 0xE4), (1, 0x48)] {
        choose_somewhere(start, from_end, |studio| key(studio) == Some(usage));
    }
}

#[test]
fn macros_are_assigned_and_removed_with_a_click() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let start = || {
        let mut studio = on_page(&data, Page::Assignments, "keyboard:1");
        studio.key_tab = keycontrol::Tab::Macros;
        studio.macro_id = Some("action-4".into());
        studio
    };
    let assigned = |studio: &Studio| {
        let entries = studio.saved("keyboard:1").keycontrol;
        let entry = entries.into_iter().find(|e| e.usage == 0x14);
        entry.map(|e| (e.layer, e.action))
    };
    let key = find_area(&mut ui, start, |studio| assigned(studio).is_some());
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, key);
    let id = "action-4".into();
    let expected = (KeycontrolLayer::Base, RemapAction::SmartAction { id });
    assert_eq!(assigned(&studio), Some(expected));
    press(&mut studio, &mut ui, key);
    assert_eq!(assigned(&studio), None);
}

#[test]
fn ready_made_animations_play_with_one_click() {
    let mut data = data();
    let keyboard = &mut Rc::make_mut(&mut data.snapshots)[1];
    keyboard.lighting.as_mut().unwrap().effect = RgbEffectKind::CustomAnimation;
    let mut ui = Ui::new(canvas(1.0));
    let start = || {
        let mut studio = on_page(&data, Page::Lighting, "keyboard:1");
        studio.new_name = "Mine".into();
        studio
    };
    let saved = |studio: &Studio| studio.saved("keyboard:1");
    let fire = find_area(&mut ui, start, |s| saved(s).custom_animation.name == "Fire");
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, fire);
    let animation = saved(&studio).custom_animation;
    assert_eq!(animation.frames.len(), 8);
    assert!(animation.frames.iter().all(|frame| !frame.keys.is_empty()));

    let save = find_area(&mut ui, start, |s| !saved(s).saved_animations.is_empty());
    press(&mut studio, &mut ui, save);
    let kept = saved(&studio).saved_animations;
    assert_eq!((kept.len(), kept[0].name.as_str()), (1, "Mine"));
    assert_eq!(kept[0].frames, animation.frames);
}

#[test]
fn power_saving_times_are_stored() {
    let data = data();
    let saved = |studio: &Studio| studio.saved("keyboard:1");
    let lighting = || scrolled(&data, Page::Lighting, "keyboard:1", 700.0);
    let mut ui = Ui::new(canvas(1.0));
    settle(&mut lighting(), &mut ui);
    choose_somewhere(lighting, 6, |s| saved(s).inactivity_dim_secs == Some(60));
    choose_somewhere(lighting, 5, |s| saved(s).inactivity_sleep_secs == Some(300));
    let haptics = || on_page(&data, Page::Haptics, "mouse:1");
    let level = |studio: &Studio| studio.saved("mouse:1").haptic_battery_saver_pct;
    choose_somewhere(haptics, 1, |s| level(s) == 20);
    choose_somewhere(haptics, 4, |s| level(s) == 5);
}

#[test]
fn profiles_can_decide_about_game_mode_and_the_wheel() {
    let mut data = data();
    let profile = &mut Rc::make_mut(&mut data.config).app_profiles[0];
    profile.thumbwheel_mode = Some(ThumbwheelMode::CustomAdjustment);
    let mut ui = Ui::new(canvas(1.0));
    let start = || scrolled(&data, Page::Profiles, "keyboard:1", 300.0);
    settle(&mut start(), &mut ui);
    let profile = |studio: &Studio| studio.data.config.app_profiles[0].clone();
    for wanted in [Some(true), Some(false)] {
        find_area(&mut ui, start, |s| profile(s).game_mode_override == wanted);
    }
    choose_somewhere(start, 1, |studio| {
        profile(studio).thumbwheel_adjustment_id.as_deref() == Some("adjustment-1")
    });
}

#[test]
fn smart_actions_start_on_a_timer_and_run_any_action() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let start = || {
        let mut studio = on_page(&data, Page::Smart, "mouse:1");
        studio.smart_id = Some("action-3".into());
        studio
    };
    let action = |studio: &Studio| studio.data.config.smart_action("action-3").unwrap().clone();
    let trigger = SmartActionTrigger::IntervalSecs { seconds: 600 };
    find_area(&mut ui, start, |studio| action(studio).trigger == trigger);

    // The step only exists once an action was chosen for it.
    let mut studio = start();
    let at = |index| StepRef {
        action: "action-3".into(),
        on_release: false,
        index,
    };
    for (index, chosen) in [
        (0, RemapAction::ToggleMicMute),
        (0, RemapAction::ToggleGameMode),
        (1, RemapAction::ToggleMicMute),
    ] {
        studio.apply_choice(picker::Target::Step(at(index)), chosen.clone());
        settle(&mut studio, &mut ui);
        let steps = action(&studio).steps;
        let last = SmartActionStep::Action {
            action: Box::new(chosen),
        };
        assert_eq!((steps.len(), steps.last()), (index + 1, Some(&last)));
    }
}

fn on_back_button() -> picker::Target {
    picker::Target::Control(assignments::Binding {
        device_id: "mouse:1".into(),
        scope: Scope::Device,
        gshift: false,
        trigger: LogicalTrigger::MouseBack,
    })
}

/// The picker for a mouse button that has `action` now.
fn choosing(data: &DeckData, action: &RemapAction) -> Studio {
    let mut studio = on_page(data, Page::Assignments, "mouse:1");
    studio.picker = Some(picker::Picker::new(on_back_button(), "Back", action));
    studio
}

/// One action for every editor.
fn edited_actions() -> Vec<(&'static str, RemapAction)> {
    use RemapAction::*;
    let steps = vec![ToggleMicMute, ToggleGameMode, OpenActionsRing];
    let state = |label: &str| MultiToggleState {
        label: label.into(),
        action: ToggleMicMute,
        ..Default::default()
    };
    vec![
        (
            "keys",
            KeyChord {
                modifiers: vec![KeyMod::Ctrl, KeyMod::Shift],
                key: "P".into(),
            },
        ),
        (
            "text",
            TextMacro {
                text: "Hello".into(),
            },
        ),
        ("character", PasteUnicode { codepoint: 0x2014 }),
        (
            "program",
            LaunchCommand {
                program: "notepad.exe".into(),
                args: vec!["a b.txt".into()],
            },
        ),
        (
            "path",
            OpenPath {
                path: "C:\\Projects".into(),
            },
        ),
        (
            "website",
            OpenUrl {
                url: "example.com".into(),
            },
        ),
        (
            "sound",
            PlaySound {
                path: String::new(),
            },
        ),
        (
            "click",
            MouseClick {
                button: MouseButtonKind::Left,
                clicks: ClickCount::Double,
                x: Some(100),
                y: Some(200),
            },
        ),
        ("scroll", MouseScrollAction { dx: 0, dy: 3 }),
        (
            "move",
            MouseMove {
                mode: MouseMoveMode::Absolute,
                x: 10,
                y: 20,
            },
        ),
        (
            "script",
            RunShell {
                command: "clean.py".into(),
                shell: "python.exe".into(),
                hidden: true,
                copy_output: false,
            },
        ),
        (
            "request",
            HttpWebhook {
                method: HttpMethod::Post,
                url: "https://example.com/hook".into(),
                body: "{}".into(),
                copy_response: false,
            },
        ),
        (
            "steps",
            MultiAction {
                name: "Start".into(),
                steps,
                delay_ms: 100,
            },
        ),
        (
            "toggle",
            MultiToggle {
                id: "toggle-7".into(),
                name: "Meeting".into(),
                states: ["On", "Off", "Away"].map(state).into(),
            },
        ),
        (
            "delay",
            DelayedAction {
                delay_secs: 90,
                action: Box::new(ToggleMicMute),
                repeat: true,
            },
        ),
        (
            "toast",
            ShowToast {
                title: "Break".into(),
                message: String::new(),
            },
        ),
        (
            "settings",
            WindowsSetting {
                page: WindowsSettingPage::Custom("ms-settings:network-proxy".into()),
            },
        ),
        (
            "timer",
            Widget {
                action: WidgetAction::TimerStart {
                    seconds: 1500,
                    label: "Focus".into(),
                },
            },
        ),
        (
            "dpi",
            Device {
                action: DeviceControlAction::SetDpi(1200),
            },
        ),
        (
            "volume",
            SystemControl {
                action: SystemControlAction::VolumeSet(30),
            },
        ),
        (
            "translate",
            AiAction {
                action: AiPromptAction::TranslateClipboard {
                    language: "French".into(),
                },
            },
        ),
        (
            "prompt",
            AiAction {
                action: AiPromptAction::CustomPrompt {
                    prompt: "Make a list".into(),
                },
            },
        ),
        (
            "summarize",
            AiAction {
                action: AiPromptAction::SummarizeClipboard,
            },
        ),
        (
            "screenshot",
            AiAction {
                action: AiPromptAction::ScreenshotAsk {
                    prompt: "What is this?".into(),
                    screenshot: AiScreenshotMode::SelectRegion,
                },
            },
        ),
        (
            "ask",
            AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "Ask Claude".into(),
                    prompt: "Help me with this:".into(),
                    provider: Some(AiProvider::Claude),
                    mode: Some(AiExecutionMode::WebAutoPaste),
                    screenshot: AiScreenshotMode::ActiveWindow,
                    include_selection: true,
                    auto_submit: true,
                },
            },
        ),
    ]
}

#[test]
fn click_every_editor() {
    let actions = edited_actions();
    std::thread::scope(|scope| {
        for part in actions.chunks(6) {
            scope.spawn(move || {
                let data = data();
                for (name, action) in part {
                    click_all_areas(&format!("editor-{name}"), || choosing(&data, action));
                }
            });
        }
    });
}

fn chosen_for_back(studio: &Studio) -> Option<RemapAction> {
    let key = trigger_to_key(LogicalTrigger::MouseBack);
    studio.saved("mouse:1").bindings.get(&key).cloned()
}

#[test]
fn editors_assign_complete_actions() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    for (name, action) in edited_actions() {
        let start = || choosing(&data, &action);
        find_area(&mut ui, start, |studio| {
            let chosen = chosen_for_back(studio);
            let complete = match &action {
                // The beginning of the address is filled in.
                RemapAction::OpenUrl { .. } => RemapAction::OpenUrl {
                    url: "https://example.com".into(),
                },
                action => action.clone(),
            };
            assert!(chosen.is_none() || chosen == Some(complete), "{name}: {chosen:?}");
            chosen.is_some()
        });
    }
}

/// The settings page with changed AI settings, scrolled to where they are.
fn ai_settings(change: impl Fn(&mut AiEndpointConfig)) -> Studio {
    let mut data = data();
    let config = Rc::make_mut(&mut data.config);
    change(&mut config.general.ai_endpoint);
    data.local_ai_models = Rc::new(vec!["llama3.2".into(), "qwen3:8b".into()]);
    scrolled(&data, Page::Settings, "mouse:1", 420.0)
}

fn ai_of(studio: &Studio) -> AiEndpointConfig {
    studio.data.config.general.ai_endpoint.clone()
}

/// Clicks on every area of the page until one of them leads to the wanted event.
fn finds_event(start: impl Fn() -> Studio, clicks: usize, hit: impl Fn(&DeckEvent) -> bool) {
    let mut ui = Ui::new(canvas(1.0));
    settle(&mut start(), &mut ui);
    let areas = ui.hot_areas();
    let found = areas.into_iter().any(|area| {
        let mut trial = start();
        ui.close_menu();
        settle(&mut trial, &mut ui);
        for _ in 0..clicks {
            trial.outbox.clear();
            ui.mouse = area.center();
            ui.input.click = Some(area.center());
            ui.cv.begin(Default::default());
            trial.frame(&mut ui);
        }
        trial.outbox.iter().any(&hit)
    });
    assert!(found, "one of the areas does it");
}

/// Enters a text in the field with this ID.
fn enter(studio: &mut Studio, id: Id, text: &str) {
    let mut ui = Ui::new(canvas(1.0));
    settle(studio, &mut ui);
    ui.input.typed = Some((id, text.into()));
    settle(studio, &mut ui);
}

#[test]
fn another_ai_tool_starts_without_the_old_key() {
    let start = || {
        ai_settings(|ai| {
            ai.mode = AiExecutionMode::DirectApi;
            ai.api_key_protected = "secret".into();
            ai.model = "gpt-5".into();
        })
    };
    // From the end of the menu.
    for (row, provider) in [(1, AiProvider::CustomWeb), (4, AiProvider::Ollama), (7, AiProvider::Gemini)] {
        choose_somewhere(start, row, |studio| {
            let ai = ai_of(studio);
            let is_clean = !ai.has_saved_key() && ai.model.is_empty();
            assert!(ai.provider == AiProvider::ChatGpt || is_clean);
            ai.provider == provider
        });
    }
}

#[test]
fn ai_tools_are_asked_on_the_web_or_directly() {
    let mut ui = Ui::new(canvas(1.0));
    let start = || ai_settings(|_| {});
    assert_eq!(ai_of(&start()).mode, AiExecutionMode::WebAutoPaste);
    find_area(&mut ui, start, |s| ai_of(s).mode == AiExecutionMode::DirectApi);
    find_area(&mut ui, start, |s| !ai_of(s).auto_paste_web);
    find_area(&mut ui, start, |s| ai_of(s).auto_submit_web);
    find_area(&mut ui, start, |s| !ai_of(s).auto_copy_selection);
    choose_somewhere(start, 1, |s| {
        ai_of(s).default_screenshot == AiScreenshotMode::SelectWindow
    });
    let direct = || ai_settings(|ai| ai.mode = AiExecutionMode::DirectApi);
    choose_somewhere(direct, 1, |s| ai_of(s).output_mode == AiOutputMode::ClipboardOnly);
}

#[test]
fn api_keys_are_only_passed_on() {
    let direct = |key: &'static str| {
        move || {
            ai_settings(move |ai| {
                ai.mode = AiExecutionMode::DirectApi;
                ai.api_key_protected = key.into();
            })
        }
    };
    let id = Id("ai-key", 0);
    let with_key = || {
        let mut studio = direct("")();
        enter(&mut studio, id, " sk-test ");
        studio
    };
    let studio = with_key();
    assert_eq!(studio.ai_key, "sk-test");
    // Nothing is in the settings yet, and leaving the page forgets it.
    assert!(!format!("{:?}", studio.data.config).contains("sk-test"));
    finds_event(with_key, 1, |e| matches!(e, DeckEvent::SaveAiApiKey(key) if key == "sk-test"));
    let mut studio = with_key();
    studio.open(Page::Smart);
    assert!(studio.ai_key.is_empty());

    // The text box hides what is typed.
    let mut ui = Ui::new(canvas(1.0));
    settle(&mut with_key(), &mut ui);
    let secret = ui.hot_areas().into_iter().any(|area| {
        let mut studio = with_key();
        settle(&mut studio, &mut ui);
        ui.input.click = Some(area.center());
        ui.cv.begin(Default::default());
        studio.frame(&mut ui);
        ui.close_menu();
        ui.edit.take().is_some_and(|edit| edit.id == id && edit.secret)
    });
    assert!(secret);

    // Removing it takes a second click.
    let is_clear = |e: &DeckEvent| matches!(e, DeckEvent::ClearAiApiKey);
    finds_event(direct("secret"), 2, is_clear);

    // It stays when the path of the address changes, but not when the server does.
    let address = Id("assistant", 3);
    let mut studio = direct("secret")();
    enter(&mut studio, address, "https://api.openai.com/v2/chat");
    assert!(ai_of(&studio).has_saved_key());
    enter(&mut studio, address, "https://example.com/v1");
    assert!(!ai_of(&studio).has_saved_key());
    // A first address is no change.
    let mut studio = ai_settings(|ai| {
        ai.provider = AiProvider::CustomApi;
        ai.api_key_protected = "secret".into();
    });
    enter(&mut studio, address, "example.com/v1");
    assert_eq!(ai_of(&studio).api_url, "https://example.com/v1");
    assert!(ai_of(&studio).has_saved_key());
}

#[test]
fn local_models_are_detected_and_chosen() {
    let start = || ai_settings(|ai| ai.provider = AiProvider::Ollama);
    finds_event(start, 1, |e| {
        matches!(e, DeckEvent::DetectLocalAiModels(AiProvider::Ollama))
    });
    let detected = || {
        let mut studio = start();
        studio.models_of = Some(AiProvider::Ollama);
        studio
    };
    choose_somewhere(detected, 1, |studio| ai_of(studio).model == "qwen3:8b");
    let mut studio = start();
    enter(&mut studio, Id("assistant", 3), "192.168.1.5:11434/v1/chat/completions");
    let address = "http://192.168.1.5:11434/v1/chat/completions";
    assert_eq!(ai_of(&studio).api_url, address);
}

#[test]
fn any_ai_action_can_get_options_of_its_own() {
    let data = data();
    let ask_of = |studio: &Studio| {
        let draft = studio.picker.as_ref().and_then(|p| p.draft.clone());
        match draft {
            Some(RemapAction::AiAction { action }) => Some(action),
            _ => None,
        }
    };
    let start = |action: AiPromptAction| {
        let data = data.clone();
        move || {
            let action = action.clone();
            choosing(&data, &RemapAction::AiAction { action })
        }
    };
    let summarize = start(AiPromptAction::SummarizeClipboard);
    choose_somewhere(&summarize, 1, |studio| match ask_of(studio) {
        Some(AiPromptAction::AskWithOptions {
            prompt,
            screenshot: AiScreenshotMode::SelectWindow,
            include_selection,
            ..
        }) => prompt == "Summarize this text:" && include_selection,
        _ => false,
    });
    // Another cloud tool is asked on its web page, because it has no key here.
    choose_somewhere(&summarize, 6, |studio| match ask_of(studio) {
        Some(AiPromptAction::AskWithOptions { provider, mode, .. }) => {
            provider == Some(AiProvider::Claude) && mode == Some(AiExecutionMode::WebAutoPaste)
        }
        _ => false,
    });
    let mut ui = Ui::new(canvas(1.0));
    let picture = start(AiPromptAction::ScreenshotAsk {
        prompt: "What is this?".into(),
        screenshot: AiScreenshotMode::FullScreen,
    });
    find_area(&mut ui, &picture, |studio| {
        let ask = ask_of(studio);
        matches!(ask, Some(AiPromptAction::AskWithOptions { include_selection: true, .. }))
    });
    let mut studio = picture();
    enter(&mut studio, Id("ask", 0), "Why does this fail?");
    match ask_of(&studio) {
        Some(AiPromptAction::AskWithOptions {
            prompt, screenshot, ..
        }) => assert_eq!(
            (&*prompt, screenshot),
            ("Why does this fail?", AiScreenshotMode::FullScreen)
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn typing_searches_all_actions() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_F1, VK_RETURN};
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let mut studio = choosing(&data, &RemapAction::Passthrough);
    settle(&mut studio, &mut ui);
    assert!(studio.is_capturing());
    // Enter does nothing before there is a result, and other keys type nothing.
    studio.key_pressed(VK_RETURN.0, Vec::new());
    studio.key_pressed(VK_F1.0, Vec::new());
    for key in b"MUTEX" {
        studio.key_pressed((*key).into(), Vec::new());
    }
    studio.key_pressed(VK_BACK.0, Vec::new());
    settle(&mut studio, &mut ui);
    assert!(studio.picker.is_some());
    studio.key_pressed(VK_RETURN.0, Vec::new());
    settle(&mut studio, &mut ui);
    assert!(studio.picker.is_none() && !studio.is_capturing());
    let chosen = chosen_for_back(&studio).expect("the first result was assigned");
    let label = action_label(&studio.data.config, &chosen).to_lowercase();
    assert!(label.contains("mute"), "{label}");

    // Escape leaves the search first, and then the picker.
    let mut studio = choosing(&data, &RemapAction::Passthrough);
    studio.key_pressed(b'M'.into(), Vec::new());
    assert!(studio.escape() && studio.picker.is_some());
    assert!(studio.escape() && studio.picker.is_none());
    assert!(!studio.escape());
}

#[test]
fn favorites_are_starred_and_unstarred() {
    let data = data();
    let mut ui = Ui::new(canvas(1.0));
    let start = || choosing(&data, &RemapAction::ToggleGameMode);
    let favorites = |studio: &Studio| studio.data.config.favorite_action_ids.clone();
    let star = find_area(&mut ui, start, |studio| !favorites(studio).is_empty());
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, star);
    assert_eq!(favorites(&studio).len(), 1);
    assert!(studio.picker.is_some(), "the picker stays open");
    press(&mut studio, &mut ui, star);
    assert!(favorites(&studio).is_empty());
}

#[test]
fn a_part_of_an_action_is_chosen_in_a_picker_of_its_own() {
    use super::editor::Part;
    let data = data();
    let steps = |studio: &Studio| {
        let draft = studio.picker.as_ref().and_then(|p| p.draft.as_ref());
        match draft {
            Some(RemapAction::MultiAction { steps, .. }) => steps.clone(),
            other => panic!("{other:?}"),
        }
    };
    let list = RemapAction::MultiAction {
        name: String::new(),
        steps: vec![RemapAction::ToggleMicMute],
        delay_ms: 0,
    };
    let mut ui = Ui::new(canvas(1.0));
    let start = || choosing(&data, &list);
    // The picker for a new step has no draft, because there is no action yet.
    let is_open = |studio: &Studio| {
        let picker = studio.picker.as_ref();
        picker.is_some_and(|p| p.draft.is_none() && p.is_for(Part::Step(1)))
    };
    let add = find_area(&mut ui, start, is_open);
    let mut studio = start();
    settle(&mut studio, &mut ui);
    press(&mut studio, &mut ui, add);
    for key in b"MUTE" {
        studio.key_pressed((*key).into(), Vec::new());
    }
    studio.key_pressed(0x0D, Vec::new());
    settle(&mut studio, &mut ui);
    assert_eq!(steps(&studio).len(), 2);
    // Going back from the picker for a part keeps the list as it is.
    press(&mut studio, &mut ui, add);
    assert_eq!(chosen_for_back(&studio), None);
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
    use super::picker::Picker;
    let data = data();
    let mut ui = Ui::new(canvas(1.25));
    let mut show = |studio: &mut Studio, name: &str| snapshot(studio, &mut ui, name);
    for (name, action) in edited_actions() {
        show(&mut choosing(&data, &action), &format!("Editor-{name}"));
    }
    for (name, provider, mode) in [
        ("web", AiProvider::ChatGpt, AiExecutionMode::WebAutoPaste),
        ("direct", AiProvider::Claude, AiExecutionMode::DirectApi),
        ("local", AiProvider::Ollama, AiExecutionMode::DirectApi),
    ] {
        let mut studio = ai_settings(|ai| (ai.provider, ai.mode) = (provider, mode));
        studio.models_of = Some(provider);
        studio.ai_key = "sk-example".into();
        show(&mut studio, &format!("Assistant-{name}"));
    }
    let mut studio = choosing(&data, &RemapAction::ToggleGameMode);
    show(&mut studio, "Picker-category");
    let picker = Picker::new(on_back_button(), "Back", &RemapAction::Passthrough);
    studio.picker = Some(picker);
    show(&mut studio, "Picker-all");
    for key in b"MUTE" {
        studio.key_pressed((*key).into(), Vec::new());
    }
    show(&mut studio, "Picker-search");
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
    for tab in [keycontrol::Tab::Functions, keycontrol::Tab::Macros] {
        studio.key_tab = tab;
        show(&mut studio, &format!("Keycontrol-{tab:?}"));
    }
    studio.layer = KeycontrolLayer::GShift;
    studio.key_tab = keycontrol::Tab::Keys;
    show(&mut studio, "Keycontrol-gshift");
    for id in ["action-3", "action-4", "action-5"] {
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
    if pages_of(&data, device).contains(&page) {
        let name = format!("{page:?}-{}", &device[..5]);
        click_all_areas(&name, || on_page(&data, page, device));
    }
}

/// Clicks on everything that `open` shows, each time from the start. The settings have to stay
/// valid.
fn click_all_areas(name: &str, open: impl Fn() -> Studio) {
    let name = format!("logifeather-{}-{name}.toml", std::process::id());
    let file = std::env::temp_dir().join(name);
    let mut ui = Ui::new(canvas(1.0));
    let mut offset = 0.0;
    loop {
        let start = |ui: &mut Ui| {
            let mut studio = open();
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
    click_game_mode => GameMode,
    click_haptics => Haptics,
    click_onboard => Onboard,
    click_lighting => Lighting,
    click_smart_actions => Smart,
    click_ring => Ring,
    click_profiles => Profiles,
    click_settings => Settings
}
