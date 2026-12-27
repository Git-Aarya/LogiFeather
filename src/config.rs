use crate::types::{
    ActionsRingSlice, AiEndpointConfig, AudioVisualizerConfig, CustomAdjustmentConfig,
    DeviceControlAction, DeviceSnapshot, DpiProfile, FlowConfig, GameModePreset, GesturePreset,
    HapticTriggerConfig, HardwareCommand, KeycontrolEntry, LogicalTrigger, MediaAction,
    OnboardMode, OnboardSlotProfile, PerKeyColors, PowerPerformanceMode, RemapAction,
    RgbAnimation, RgbEffectKind, RingTriggerMode, SensorSettings, SmartAction, SysAction,
    ThumbwheelMode, WheelMode,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

static FORCE_PORTABLE_MODE: AtomicBool = AtomicBool::new(false);

pub fn enable_portable_mode() {
    FORCE_PORTABLE_MODE.store(true, Ordering::Relaxed);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub poll_interval_secs: u64,
    pub low_battery_threshold: u8,
    pub low_battery_notifications: bool,
    pub enable_remapping: bool,
    pub enable_per_app_profiles: bool,
    pub actions_ring_haptic: bool,
    pub cursor_glow_effects: bool,
    /// Lighting changes on one device are applied to every device with lighting.
    pub lightsync_sync_all: bool,
    /// Tap-to-toggle, hold-and-flick, or smart both mode for the Actions Ring overlay.
    pub ring_trigger_mode: RingTriggerMode,
    /// Show the Actions Ring studio tab for gaming mice as well as productivity mice (never keyboards).
    pub actions_ring_all_mice: bool,
    /// URL or app opened by the Prompt Builder plugin action.
    pub prompt_builder_url: String,
    /// Vendor-agnostic AI endpoint configuration for clipboard AI prompts and chat launching.
    pub ai_endpoint: AiEndpointConfig,
}
impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized: false,
            poll_interval_secs: 90,
            low_battery_threshold: 15,
            low_battery_notifications: true,
            enable_remapping: true,
            enable_per_app_profiles: true,
            actions_ring_haptic: true,
            cursor_glow_effects: true,
            lightsync_sync_all: false,
            ring_trigger_mode: RingTriggerMode::Both,
            actions_ring_all_mice: false,
            prompt_builder_url: "https://chatgpt.com".to_string(),
            ai_endpoint: AiEndpointConfig::default(),
        }
    }
}

/// Trigger key (see [`trigger_to_key`]) to action.
pub type Bindings = BTreeMap<String, RemapAction>;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedDeviceSettings {
    pub dpi: Option<u16>,
    pub dpi_presets: Option<Vec<u16>>,
    pub report_rate_hz: Option<u16>,
    pub smartshift_mode: Option<WheelMode>,
    pub smartshift_auto: Option<bool>,
    pub smartshift_threshold: Option<u8>,
    pub hires_scroll: Option<bool>,
    pub invert_vertical_scroll: Option<bool>,
    pub invert_thumbwheel: Option<bool>,
    pub haptic_enabled: Option<bool>,
    pub haptic_level: Option<u8>,
    pub lighting_effect: Option<RgbEffectKind>,
    pub lighting_rgb: Option<[u8; 3]>,
    pub lighting_brightness: Option<u8>,
    pub lighting_speed: Option<u8>,
    pub onboard_mode: Option<OnboardMode>,
    pub onboard_slot: Option<u8>,
    pub fn_inverted: Option<bool>,
    pub game_mode: Option<bool>,
    /// Takes precedence over `dpi` and `dpi_presets`, which mirror it for older files.
    pub dpi_profile: Option<DpiProfile>,
    pub sensor: SensorSettings,
    /// Locally edited onboard slots, including names the firmware cannot store.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub onboard_slots: Vec<OnboardSlotProfile>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: Bindings,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub gshift_bindings: Bindings,
    pub thumbwheel_mode: Option<ThumbwheelMode>,
    pub gesture_preset: Option<GesturePreset>,
    pub per_key_colors: PerKeyColors,
    /// HID usage IDs; `None` leaves the firmware selection alone.
    pub game_mode_disabled_keys: Option<Vec<u8>>,
    /// Follow other linked devices when one of them changes host.
    pub linked_easy_switch: bool,
    pub haptic_triggers: HapticTriggerConfig,
    /// Per-key multi-layer keyboard assignments (KEYCONTROL).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keycontrol: Vec<KeycontrolEntry>,
    pub audio_visualizer: AudioVisualizerConfig,
    pub custom_animation: RgbAnimation,
    pub power_mode: Option<PowerPerformanceMode>,
    pub inactivity_dim_secs: Option<u16>,
    pub inactivity_sleep_secs: Option<u16>,
    /// Scroll speed multiplier (1..=10).
    pub scroll_speed_multiplier: Option<u8>,
    /// Thumbwheel sensitivity (1..=10).
    pub thumbwheel_sensitivity: Option<u8>,
    /// Custom adjustment ID when `thumbwheel_mode` is `ThumbwheelMode::CustomAdjustment`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbwheel_adjustment_id: Option<String>,
    /// Auto-mute haptics when battery drops at or below this percentage (0 = disabled).
    pub haptic_battery_saver_pct: u8,
    /// Automatically turn on Game Mode when a fullscreen game or game profile activates.
    pub game_mode_auto_fullscreen: bool,
    /// Saved custom Game Mode disabled-key presets.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub game_mode_presets: Vec<GameModePreset>,
    /// Keyboard HID usage ID that acts as the G-Shift hold key (e.g. Caps Lock = 0x39).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gshift_trigger_key: Option<u8>,
    /// Named custom LIGHTSYNC animations saved for this device.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub saved_animations: Vec<RgbAnimation>,
}

impl SavedDeviceSettings {
    /// Partial polls must not erase previously observed features.
    pub fn apply_from_snapshot(&mut self, snap: &DeviceSnapshot) {
        if let Some(state) = &snap.dpi {
            self.dpi = Some(state.current_dpi);
            self.dpi_presets = Some(state.presets.clone());
        }
        if let Some(state) = &snap.report_rate {
            self.report_rate_hz = Some(state.current_hz);
        }
        if let Some(state) = &snap.smartshift {
            self.smartshift_mode = Some(state.wheel_mode);
            self.smartshift_auto = Some(state.auto_disengage);
            self.smartshift_threshold = Some(state.threshold);
        }
        if let Some(state) = &snap.hires_scroll {
            self.hires_scroll = Some(state.hires_enabled);
            self.invert_vertical_scroll = Some(state.inverted);
        }
        if let Some(state) = &snap.thumbwheel {
            self.invert_thumbwheel = Some(state.inverted);
        }
        if let Some(state) = &snap.haptic {
            self.haptic_enabled = Some(state.enabled);
            self.haptic_level = Some(state.level);
        }
        if let Some(state) = &snap.lighting {
            self.lighting_effect = Some(state.effect);
            self.lighting_rgb = Some(state.rgb);
            self.lighting_brightness = Some(state.brightness);
            self.lighting_speed = Some(state.speed);
        }
        if let Some(state) = &snap.onboard_profiles {
            self.onboard_mode = Some(state.mode);
            self.onboard_slot = Some(state.active_slot);
        }
        if let Some(state) = &snap.keyboard_features {
            self.fn_inverted = state.fn_inverted.or(self.fn_inverted);
            self.game_mode = state.game_mode_enabled.or(self.game_mode);
        }
        if let Some(state) = &snap.dpi_profile {
            self.dpi_profile = Some(state.clone());
        }
        if let Some(state) = &snap.sensor {
            self.sensor.angle_snapping = state.angle_snapping.or(self.sensor.angle_snapping);
            self.sensor.lift_off_mm = state.lift_off_mm.or(self.sensor.lift_off_mm);
        }
        if let Some(colors) = snap
            .per_key_lighting
            .as_ref()
            .and_then(|s| s.colors.as_ref())
        {
            self.per_key_colors = colors.clone();
        }
        if let Some(state) = &snap.disabled_keys {
            self.game_mode_disabled_keys = Some(state.disabled.clone());
        }
    }

    /// Learns what was changed on the device itself.
    ///
    /// An app profile replaces lighting and DPI for a while, which must not end up here. Of these
    /// only the active DPI stage is still learned once they are known, because buttons of the
    /// device can change it, and not even that while the DPI is `dpi_overridden`.
    pub fn observe(&mut self, snap: &DeviceSnapshot, dpi_overridden: bool) {
        let before = self.clone();
        self.apply_from_snapshot(snap);
        if let Some(mut profile) = before.effective_dpi_profile() {
            let now = snap.dpi_profile.as_ref();
            let same = now.filter(|now| !dpi_overridden && now.presets() == profile.presets());
            self.dpi = before.dpi;
            if let Some(now) = same {
                profile.active_stage = now.active_stage;
                self.dpi = profile.active().map(|stage| stage.dpi_x);
            }
            self.dpi_presets = Some(profile.presets());
            self.dpi_profile = Some(profile);
        }
        if before.lighting_effect.is_some() {
            self.lighting_effect = before.lighting_effect;
            self.lighting_rgb = before.lighting_rgb;
            self.lighting_brightness = before.lighting_brightness;
            self.lighting_speed = before.lighting_speed;
            self.per_key_colors = before.per_key_colors;
        }
    }

    /// Stores the settings that a command makes. Commands without lasting effect change nothing.
    pub fn record(&mut self, command: &HardwareCommand) {
        use HardwareCommand::*;
        match command {
            SetDpi { dpi, .. } => self.dpi = Some(*dpi),
            SetDpiProfile { profile, .. } => {
                self.dpi = profile.active().map(|s| s.dpi_x).or(self.dpi);
                self.dpi_presets = Some(profile.presets());
                self.dpi_profile = Some(profile.clone());
            }
            SetReportRate { hz, .. } => {
                self.report_rate_hz = Some(*hz);
                // A rate chosen by hand replaces the power mode, which is a rate as well.
                self.power_mode = None;
            }
            SetPowerMode { mode, .. } => self.power_mode = Some(*mode),
            SetSensorSettings { settings, .. } => self.sensor = settings.clone(),
            SetSmartShift {
                mode,
                auto_disengage,
                threshold,
                ..
            } => {
                self.smartshift_mode = Some(*mode);
                self.smartshift_auto = Some(*auto_disengage);
                self.smartshift_threshold = Some(*threshold);
            }
            SetHiResScroll {
                hires_enabled,
                inverted,
                ..
            } => {
                self.hires_scroll = Some(*hires_enabled);
                self.invert_vertical_scroll = Some(*inverted);
            }
            SetThumbwheel { inverted, .. } => self.invert_thumbwheel = Some(*inverted),
            SetHaptic { enabled, level, .. } => {
                self.haptic_enabled = Some(*enabled);
                self.haptic_level = Some(*level);
            }
            SetLighting {
                effect,
                rgb,
                brightness,
                speed,
                ..
            }
            | SyncLighting {
                effect,
                rgb,
                brightness,
                speed,
            } => {
                self.lighting_effect = Some(*effect);
                self.lighting_rgb = Some(*rgb);
                self.lighting_brightness = Some(*brightness);
                self.lighting_speed = Some(*speed);
            }
            SetPerKeyLighting {
                colors,
                base_rgb,
                brightness,
                ..
            } => {
                self.lighting_effect = Some(RgbEffectKind::PerKey);
                self.lighting_rgb = Some(*base_rgb);
                self.lighting_brightness = Some(*brightness);
                self.per_key_colors = colors.clone();
            }
            SetAudioVisualizer {
                config, brightness, ..
            } => {
                self.lighting_effect = Some(RgbEffectKind::AudioVisualizer);
                self.lighting_brightness = Some(*brightness);
                self.audio_visualizer = config.clone();
            }
            SetCustomAnimation {
                animation,
                brightness,
                ..
            } => {
                self.lighting_effect = Some(RgbEffectKind::CustomAnimation);
                self.lighting_brightness = Some(*brightness);
                self.custom_animation = animation.clone();
            }
            SetOnboardMode { mode, slot, .. } => {
                self.onboard_mode = Some(*mode);
                self.onboard_slot = Some(*slot);
            }
            SetFnInversion { inverted, .. } => self.fn_inverted = Some(*inverted),
            SetGameMode { enabled, .. } => self.game_mode = Some(*enabled),
            SetGameModeDisabledKeys { keys, .. } => {
                self.game_mode_disabled_keys = Some(keys.clone());
            }
            _ => {}
        }
    }

    /// Command that brings the stored DPI stages back.
    pub fn dpi_command(&self, device_id: &str) -> Option<HardwareCommand> {
        let device_id = device_id.to_owned();
        Some(match self.effective_dpi_profile() {
            Some(profile) => HardwareCommand::SetDpiProfile { device_id, profile },
            None => HardwareCommand::SetDpi {
                device_id,
                dpi: self.dpi?,
            },
        })
    }

    /// Command that brings the stored lighting back.
    pub fn lighting_command(&self, device_id: &str) -> Option<HardwareCommand> {
        let device_id = device_id.to_owned();
        let brightness = self.lighting_brightness.unwrap_or(100);
        Some(match self.lighting_effect? {
            RgbEffectKind::AudioVisualizer => HardwareCommand::SetAudioVisualizer {
                device_id,
                config: self.audio_visualizer.clone(),
                brightness,
            },
            RgbEffectKind::CustomAnimation => HardwareCommand::SetCustomAnimation {
                device_id,
                animation: self.custom_animation.clone(),
                brightness,
            },
            RgbEffectKind::PerKey => HardwareCommand::SetPerKeyLighting {
                device_id,
                colors: self.per_key_colors.clone(),
                base_rgb: self.lighting_rgb?,
                brightness,
            },
            effect => HardwareCommand::SetLighting {
                device_id,
                effect,
                rgb: self.lighting_rgb?,
                brightness,
                speed: self.lighting_speed.unwrap_or(5),
            },
        })
    }

    /// The stored DPI profile, or one derived from the older preset list.
    pub fn effective_dpi_profile(&self) -> Option<DpiProfile> {
        self.dpi_profile.clone().or_else(|| {
            let presets = self.dpi_presets.as_ref().filter(|p| !p.is_empty())?;
            Some(DpiProfile::from_presets(presets, self.dpi))
        })
    }
}

const TRIGGERS: &[(LogicalTrigger, &str)] = &[
    (LogicalTrigger::MouseBack, "mouse_back"),
    (LogicalTrigger::MouseForward, "mouse_forward"),
    (LogicalTrigger::MouseMiddle, "mouse_middle"),
    (LogicalTrigger::GestureButton, "gesture_button"),
    (LogicalTrigger::SmartShiftButton, "smartshift_button"),
    (LogicalTrigger::ActionButton, "action_button"),
    (LogicalTrigger::HapticPanel, "haptic_panel"),
    (LogicalTrigger::ThumbwheelLeft, "thumbwheel_left"),
    (LogicalTrigger::ThumbwheelRight, "thumbwheel_right"),
    (LogicalTrigger::DpiButton, "dpi_button"),
];

pub fn trigger_to_key(trigger: LogicalTrigger) -> String {
    match trigger {
        LogicalTrigger::HidppCid(id) => format!("cid:0x{id:04x}"),
        LogicalTrigger::GKey(n) => format!("g_key:{n}"),
        LogicalTrigger::KeyboardKey(u) => format!("key:0x{u:02x}"),
        _ => TRIGGERS
            .iter()
            .find(|(t, _)| *t == trigger)
            .unwrap()
            .1
            .to_owned(),
    }
}
pub fn key_to_trigger(key: &str) -> Option<LogicalTrigger> {
    if let Some(hex) = key.strip_prefix("cid:0x") {
        return u16::from_str_radix(hex, 16)
            .ok()
            .map(LogicalTrigger::HidppCid);
    }
    if let Some(n) = key.strip_prefix("g_key:") {
        return n.parse().ok().map(LogicalTrigger::GKey);
    }
    if let Some(hex) = key.strip_prefix("key:0x") {
        return u8::from_str_radix(hex, 16)
            .ok()
            .map(LogicalTrigger::KeyboardKey);
    }
    TRIGGERS.iter().find(|(_, k)| *k == key).map(|(t, _)| *t)
}

/// Lighting shown while a profile is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileLighting {
    pub effect: RgbEffectKind,
    pub rgb: [u8; 3],
    pub brightness: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppProfileRule {
    pub name: String,
    pub executables: Vec<String>,
    pub enabled: bool,
    pub dpi_override: Option<u16>,
    pub bindings: Bindings,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub gshift_bindings: Bindings,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keycontrol: Vec<KeycontrolEntry>,
    /// `None` inherits the device setting.
    pub thumbwheel_mode: Option<ThumbwheelMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbwheel_adjustment_id: Option<String>,
    pub gesture_preset: Option<GesturePreset>,
    /// Optional Game Mode override while this profile is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_mode_override: Option<bool>,
    /// `None` keeps the lighting of each device.
    pub lighting: Option<ProfileLighting>,
    #[serde(deserialize_with = "read_optional_ring")]
    pub actions_ring_override: Option<Vec<ActionsRingSlice>>,
}

fn read_ring<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<ActionsRingSlice>, D::Error> {
    <[ActionsRingSlice; 8]>::deserialize(d).map(Vec::from)
}
fn read_optional_ring<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<ActionsRingSlice>>, D::Error> {
    read_ring(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionsRingConfig {
    /// Exactly eight bubbles. Folders inside them may hold fewer.
    #[serde(deserialize_with = "read_ring")]
    pub slices: Vec<ActionsRingSlice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralSettings,
    pub devices: BTreeMap<String, SavedDeviceSettings>,
    pub global_bindings: Bindings,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub global_gshift_bindings: Bindings,
    pub app_profiles: Vec<AppProfileRule>,
    #[serde(deserialize_with = "read_ring")]
    pub actions_ring: Vec<ActionsRingSlice>,
    /// Rings keyed by profile name or executable file name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub app_rings: BTreeMap<String, ActionsRingConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub smart_actions: Vec<SmartAction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_adjustments: Vec<CustomAdjustmentConfig>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub favorite_action_ids: Vec<String>,
    pub flow: FlowConfig,
}

fn system(action: SysAction) -> RemapAction {
    RemapAction::System { action }
}

fn profile(name: &str, exes: &[&str], back: RemapAction, forward: RemapAction) -> AppProfileRule {
    AppProfileRule {
        name: name.into(),
        executables: exes.iter().map(|s| s.to_string()).collect(),
        bindings: BTreeMap::from([
            ("mouse_back".into(), back),
            ("mouse_forward".into(), forward),
        ]),
        ..Default::default()
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        use RemapAction::{OpenActionsRing, Passthrough};
        use SysAction::*;
        let gesture = RemapAction::Gesture {
            click: Box::new(system(TaskView)),
            up: Box::new(system(MaximizeWindow)),
            down: Box::new(system(ShowDesktop)),
            left: Box::new(system(VirtualDesktopLeft)),
            right: Box::new(system(VirtualDesktopRight)),
            threshold_px: 38,
        };
        let cycle = RemapAction::Device {
            action: DeviceControlAction::CycleDpi,
        };
        Self {
            general: GeneralSettings::default(),
            devices: BTreeMap::new(),
            global_bindings: BTreeMap::from([
                ("mouse_back".into(), Passthrough),
                ("mouse_forward".into(), Passthrough),
                ("mouse_middle".into(), Passthrough),
                ("gesture_button".into(), gesture),
                ("haptic_panel".into(), OpenActionsRing),
            ]),
            app_profiles: vec![
                profile(
                    "Code Editors",
                    &["Code.exe", "Cursor.exe"],
                    system(PrevTab),
                    system(NextTab),
                ),
                profile(
                    "Web Browsers",
                    &["msedge.exe", "chrome.exe", "firefox.exe"],
                    system(PrevTab),
                    system(NextTab),
                ),
                profile(
                    "Video Editing",
                    &["Resolve.exe", "Adobe Premiere Pro.exe"],
                    system(Undo),
                    system(Redo),
                ),
                profile(
                    "Gaming",
                    &["cs2.exe", "VALORANT-Win64-Shipping.exe"],
                    Passthrough,
                    cycle.clone(),
                ),
            ],
            global_gshift_bindings: Bindings::new(),
            app_rings: BTreeMap::new(),
            smart_actions: Vec::new(),
            custom_adjustments: Vec::new(),
            favorite_action_ids: Vec::new(),
            flow: FlowConfig::default(),
            actions_ring: [
                ("Copy", "Ctrl+C", system(Copy)),
                ("Paste", "Ctrl+V", system(Paste)),
                ("Screen Snip", "Win+Shift+S", system(ScreenshotSnip)),
                ("Task View", "Win+Tab", system(TaskView)),
                (
                    "Play/Pause",
                    "Media",
                    RemapAction::Media {
                        action: MediaAction::PlayPause,
                    },
                ),
                ("Desktop Left", "Win+Ctrl+Left", system(VirtualDesktopLeft)),
                (
                    "Desktop Right",
                    "Win+Ctrl+Right",
                    system(VirtualDesktopRight),
                ),
                ("Cycle DPI", "Next stage", cycle),
            ]
            .into_iter()
            .map(|(label, subtitle, action)| ActionsRingSlice {
                label: label.into(),
                subtitle: subtitle.into(),
                action,
                ..Default::default()
            })
            .collect(),
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

impl AppConfig {
    pub fn matching_app_profile(&self, foreground_exe: &str) -> Option<&AppProfileRule> {
        if !self.general.enable_per_app_profiles {
            return None;
        }
        let exe = file_name(foreground_exe);
        self.app_profiles
            .iter()
            .find(|p| p.enabled && p.executables.iter().any(|e| e.eq_ignore_ascii_case(exe)))
    }
    pub fn resolve_binding(
        &self,
        trigger: LogicalTrigger,
        foreground_exe: Option<&str>,
    ) -> Option<&RemapAction> {
        self.resolve_binding_for(trigger, None, foreground_exe, false)
    }
    /// Looks in the app profile, then the device, then the global bindings. With `gshift`, all
    /// three G-Shift layers come first; controls they leave unassigned keep their normal action.
    pub fn resolve_binding_for(
        &self,
        trigger: LogicalTrigger,
        device_id: Option<&str>,
        foreground_exe: Option<&str>,
        gshift: bool,
    ) -> Option<&RemapAction> {
        let profile = foreground_exe.and_then(|e| self.matching_app_profile(e));
        self.resolve_binding_in(profile, device_id, trigger, gshift)
    }
    /// [`Self::resolve_binding_for`] with the app profile already chosen.
    pub fn resolve_binding_in<'a>(
        &'a self,
        profile: Option<&'a AppProfileRule>,
        device_id: Option<&str>,
        trigger: LogicalTrigger,
        gshift: bool,
    ) -> Option<&'a RemapAction> {
        if !self.general.enable_remapping {
            return None;
        }
        let key = trigger_to_key(trigger);
        let device = device_id.and_then(|id| self.devices.get(id));
        let shifted = [
            profile.map(|p| &p.gshift_bindings),
            device.map(|d| &d.gshift_bindings),
            Some(&self.global_gshift_bindings),
        ];
        let normal = [
            profile.map(|p| &p.bindings),
            device.map(|d| &d.bindings),
            Some(&self.global_bindings),
        ];
        shifted
            .into_iter()
            .filter(|_| gshift)
            .chain(normal)
            .flatten()
            .find_map(|layer| layer.get(&key))
    }
    pub fn resolve_actions_ring(&self, foreground_exe: Option<&str>) -> &[ActionsRingSlice] {
        foreground_exe
            .filter(|_| self.general.enable_per_app_profiles)
            .and_then(|exe| {
                let profile = self.matching_app_profile(exe);
                let named = || profile.and_then(|p| self.app_rings.get(&p.name));
                let by_exe = || {
                    let exe = file_name(exe);
                    let mut rings = self.app_rings.iter();
                    rings
                        .find(|(k, _)| k.eq_ignore_ascii_case(exe))
                        .map(|(_, ring)| ring)
                };
                profile
                    .and_then(|p| p.actions_ring_override.as_ref())
                    .or_else(|| named().or_else(by_exe).map(|ring| &ring.slices))
            })
            .filter(|ring| ring.len() == 8)
            .unwrap_or(&self.actions_ring)
    }
    pub fn set_global_binding(&mut self, trigger: LogicalTrigger, action: RemapAction) {
        self.global_bindings.insert(trigger_to_key(trigger), action);
    }
    /// `None` when neither the profile nor the device has chosen a mode.
    pub fn thumbwheel_mode_in(
        &self,
        profile: Option<&AppProfileRule>,
        device_id: Option<&str>,
    ) -> Option<ThumbwheelMode> {
        let device = device_id.and_then(|id| self.devices.get(id));
        profile
            .and_then(|p| p.thumbwheel_mode)
            .or_else(|| device?.thumbwheel_mode)
    }
    pub fn gesture_preset_in(
        &self,
        profile: Option<&AppProfileRule>,
        device_id: Option<&str>,
    ) -> GesturePreset {
        let device = device_id.and_then(|id| self.devices.get(id));
        profile
            .and_then(|p| p.gesture_preset)
            .or_else(|| device?.gesture_preset)
            .unwrap_or_default()
    }
    pub fn smart_action(&self, id: &str) -> Option<&SmartAction> {
        self.smart_actions.iter().find(|a| a.id == id)
    }
    pub fn active_profiles(&self) -> impl Iterator<Item = &AppProfileRule> {
        self.app_profiles
            .iter()
            .filter(|p| p.enabled && self.general.enable_per_app_profiles)
    }
    /// Every binding map that can currently take effect, normal and G-Shift alike. `device_id`
    /// limits the per-device maps to one device.
    pub fn active_binding_layers<'a>(
        &'a self,
        device_id: Option<&'a str>,
    ) -> impl Iterator<Item = &'a Bindings> {
        let profiles = self
            .active_profiles()
            .flat_map(|p| [&p.bindings, &p.gshift_bindings]);
        let devices = self
            .devices
            .iter()
            .filter(move |(id, _)| device_id.is_none_or(|wanted| wanted == id.as_str()))
            .flat_map(|(_, d)| [&d.bindings, &d.gshift_bindings]);
        [&self.global_bindings, &self.global_gshift_bindings]
            .into_iter()
            .chain(devices)
            .chain(profiles)
            .filter(|_| self.general.enable_remapping)
    }
    pub fn has_any_active_software_hook(&self) -> bool {
        self.active_binding_layers(None).flatten().any(|(key, a)| {
            !matches!(a, RemapAction::Passthrough)
                && matches!(
                    key_to_trigger(key),
                    Some(
                        LogicalTrigger::MouseBack
                            | LogicalTrigger::MouseForward
                            | LogicalTrigger::MouseMiddle
                    )
                )
        })
    }

    pub fn load_or_default() -> Self {
        let Ok(path) = config_path() else {
            return Self::default();
        };
        Self::import_from(&path).unwrap_or_else(|_| {
            // The next save replaces an unreadable file, so keep a copy that can be repaired.
            if path.is_file() {
                let _ = fs::copy(&path, path.with_extension("unreadable.toml"));
            }
            Self::default()
        })
    }
    pub fn save(&self) -> Result<(), String> {
        self.write_settings(&config_path()?)
    }
    pub fn import_from(path: &Path) -> Result<Self, String> {
        let data = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut config: Self = toml::from_str(&data).map_err(|e| e.to_string())?;
        for profile in config.devices.values_mut().flat_map(|d| &mut d.dpi_profile) {
            profile.normalize();
        }
        Ok(config)
    }
    pub fn export_to(&self, path: &Path) -> Result<(), String> {
        let mut backup = self.clone();
        backup.general.ai_endpoint.api_key_protected.clear();
        backup.write_settings(path)
    }
    fn write_settings(&self, path: &Path) -> Result<(), String> {
        let overrides = self
            .app_profiles
            .iter()
            .filter_map(|p| p.actions_ring_override.as_ref());
        let app_rings = self.app_rings.values().map(|r| &r.slices);
        if std::iter::once(&self.actions_ring)
            .chain(overrides)
            .chain(app_rings)
            .any(|r| r.len() != 8)
        {
            return Err("Actions rings require exactly eight slices".into());
        }
        let data = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(path, data.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

pub fn config_path() -> Result<PathBuf, String> {
    let portable = env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("logifeather.portable.toml");
    if FORCE_PORTABLE_MODE.load(Ordering::Relaxed) || portable.is_file() {
        return Ok(portable);
    }
    let base = env::var_os("APPDATA")
        .filter(|p| !p.is_empty())
        .ok_or("APPDATA is unavailable")?;
    Ok(PathBuf::from(base).join("LogiFeather").join("config.toml"))
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        HapticEvent, MacroRepeatMode, OnboardButtonAction, OnboardButtonSlot, SmartActionStep,
    };
    use LogicalTrigger::*;

    fn with_dpi(stages: &[u16], active: usize) -> DeviceSnapshot {
        let mut profile = DpiProfile::from_presets(stages, None);
        profile.active_stage = active;
        DeviceSnapshot {
            dpi_profile: Some(profile),
            ..Default::default()
        }
    }

    #[test]
    fn profiles_do_not_change_the_stored_dpi() {
        let mut saved = SavedDeviceSettings::default();
        saved.observe(&with_dpi(&[800, 1600], 0), false);
        saved.observe(&with_dpi(&[800, 1600], 1), false);
        let known = saved.clone();
        assert_eq!(saved.dpi, Some(1600));
        // The hardware layer changes the active stage when an app profile wants another speed.
        // Its reports can still arrive after the profile has ended.
        for overridden in [true, false] {
            saved.observe(&with_dpi(&[800, 3200], 1), overridden);
            assert_eq!(saved, known);
        }
        saved.observe(&with_dpi(&[800, 1600], 0), true);
        assert_eq!(saved, known);
        saved.observe(&with_dpi(&[800, 1600], 0), false);
        assert_eq!(saved.dpi, Some(800));
        let Some(HardwareCommand::SetDpiProfile { profile, .. }) = saved.dpi_command("mouse")
        else {
            panic!("the stages are known");
        };
        assert_eq!((profile.presets(), profile.active_stage), (vec![800, 1600], 0));
    }

    #[test]
    fn stored_lighting_comes_back() {
        let mut saved = SavedDeviceSettings::default();
        assert!(saved.lighting_command("kb").is_none());
        let painted = HardwareCommand::SetPerKeyLighting {
            device_id: "kb".into(),
            colors: PerKeyColors(BTreeMap::from([(4, [1, 2, 3])])),
            base_rgb: [9, 9, 9],
            brightness: 70,
        };
        let breathing = HardwareCommand::SetLighting {
            device_id: "kb".into(),
            effect: RgbEffectKind::Breathing,
            rgb: [0, 71, 255],
            brightness: 40,
            speed: 3,
        };
        let sound = HardwareCommand::SetAudioVisualizer {
            device_id: "kb".into(),
            config: AudioVisualizerConfig {
                sensitivity: 150,
                ..Default::default()
            },
            brightness: 60,
        };
        let animated = HardwareCommand::SetCustomAnimation {
            device_id: "kb".into(),
            animation: RgbAnimation {
                loop_frames: false,
                ..Default::default()
            },
            brightness: 50,
        };
        for command in [sound, painted, animated, breathing] {
            saved.record(&command);
            let restored = saved.lighting_command("kb");
            assert_eq!(format!("{restored:?}"), format!("{:?}", Some(command)));
        }
        let known = saved.clone();
        let snapshot = DeviceSnapshot {
            lighting: Some(crate::types::LightingState {
                protocol: crate::types::LightingProtocol::RgbEffects8071,
                effect: RgbEffectKind::Static,
                rgb: [255, 0, 0],
                brightness: 100,
                speed: 5,
                software_control: true,
            }),
            ..Default::default()
        };
        saved.observe(&snapshot, false);
        assert_eq!(saved, known);
        let mut unknown = SavedDeviceSettings::default();
        unknown.observe(&snapshot, false);
        assert_eq!(unknown.lighting_rgb, Some([255, 0, 0]));
    }

    #[test]
    fn trigger_keys() {
        for t in TRIGGERS
            .iter()
            .map(|(t, _)| *t)
            .chain([GKey(1), HidppCid(0xc3)])
        {
            assert_eq!(key_to_trigger(&trigger_to_key(t)), Some(t));
        }
        assert_eq!(trigger_to_key(HidppCid(0xc3)), "cid:0x00c3");
        assert_eq!(trigger_to_key(SmartShiftButton), "smartshift_button");
        for key in ["cid:0x10000", "g_key:256", "other"] {
            assert_eq!(key_to_trigger(key), None);
        }
    }
    #[test]
    fn action_button_macro_roundtrip() {
        let config: AppConfig = toml::from_str(
            r#"
            [global_bindings.action_button]
            kind = "macro_sequence"
            name = "Example"
            steps = [
                { step = "key_down", key = "ctrl" },
                { step = "key_tap", key = "a" },
                { step = "key_up", key = "ctrl" },
                { step = "delay_ms", ms = 100 },
                { step = "text", text = "hello" },
            ]
        "#,
        )
        .unwrap();
        let action = config.resolve_binding(ActionButton, None).unwrap();
        assert_eq!(action.short_label(), "Macro: Example");
        let parsed: AppConfig = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(parsed.resolve_binding(ActionButton, None), Some(action));
    }
    #[test]
    fn profile_precedence() {
        let mut c = AppConfig::default();
        assert!(c.app_profiles.iter().all(|p| !p.enabled));
        assert!(!c.has_any_active_software_hook());
        c.app_profiles[0].enabled = true;
        assert!(c.has_any_active_software_hook());
        assert_eq!(
            c.resolve_binding(MouseBack, Some(r"C:\Tools\CODE.EXE")),
            Some(&system(SysAction::PrevTab))
        );
        assert_eq!(
            c.resolve_binding(HapticPanel, Some("cursor.exe")),
            Some(&RemapAction::OpenActionsRing)
        );
        c.general.enable_per_app_profiles = false;
        assert_eq!(
            c.resolve_binding(MouseBack, Some("code.exe")),
            Some(&RemapAction::Passthrough)
        );
        c.set_global_binding(MouseBack, RemapAction::Disabled);
        assert!(c.has_any_active_software_hook());
        c.general.enable_remapping = false;
        assert!(!c.has_any_active_software_hook());
        assert_eq!(c.resolve_binding(MouseBack, None), None);
    }
    #[test]
    fn local_save_retains_protected_key() {
        let mut config = AppConfig::default();
        let path = env::temp_dir().join(format!("lf-key-save-{}.toml", std::process::id()));
        config.general.ai_endpoint.api_key_protected = "test-protected-blob".into();
        config.write_settings(&path).unwrap();
        let restored = AppConfig::import_from(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(restored.general.ai_endpoint, config.general.ai_endpoint);
    }
    #[test]
    fn roundtrip_and_replacement() {
        let mut c = AppConfig::default();
        let path = env::temp_dir().join(format!("logifeather-test-{}.toml", std::process::id()));
        c.export_to(&path).unwrap();
        assert_eq!(AppConfig::import_from(&path).unwrap(), c);
        c.devices.insert(
            "mouse.1".into(),
            SavedDeviceSettings {
                dpi: Some(1600),
                ..Default::default()
            },
        );
        c.set_global_binding(
            HidppCid(0x80),
            RemapAction::Device {
                action: DeviceControlAction::SetDpi(800),
            },
        );
        let mut ring = c.actions_ring.clone();
        ring.swap(0, 1);
        c.app_profiles[0].enabled = true;
        c.app_profiles[0].actions_ring_override = Some(ring);
        c.export_to(&path).unwrap();
        let loaded = AppConfig::import_from(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(loaded, c);
        assert_eq!(
            loaded.resolve_actions_ring(Some("code.exe"))[0].label,
            "Paste"
        );
    }
    #[test]
    fn partial_settings_and_invalid_rings() {
        let c: AppConfig = toml::from_str("[general]\nstart_minimized=true").unwrap();
        assert_eq!(c.general.poll_interval_secs, 90);
        assert_eq!(c.actions_ring.len(), 8);
        assert!(toml::from_str::<AppConfig>("actions_ring=[]").is_err());
        assert!(toml::from_str::<AppConfig>("[[app_profiles]]\nactions_ring_override=[]").is_err());
    }
    #[test]
    fn version_one_file_keeps_its_values() {
        let ring: String = (0..8)
            .map(|i| {
                format!(
                    "[[actions_ring]]\nlabel='L{i}'\nsubtitle=''\n\
                     [actions_ring.action]\nkind='system'\naction='copy'\n"
                )
            })
            .collect();
        let c: AppConfig = toml::from_str(&format!(
            "[devices.'mouse:1']\ndpi=1000\ndpi_presets=[400,1000,1600]\nhaptic_level=60\n\
             [global_bindings.mouse_back]\nkind='disabled'\n\
             [[app_profiles]]\nname='Editor'\nexecutables=['a.exe']\nenabled=true\n{ring}"
        ))
        .unwrap();
        let device = &c.devices["mouse:1"];
        assert_eq!(device.haptic_level, Some(60));
        assert_eq!(device.dpi_profile, None);
        let profile = device.effective_dpi_profile().unwrap();
        assert_eq!(profile.presets(), [400, 1000, 1600]);
        assert_eq!(profile.active().unwrap().dpi_x, 1000);
        assert_eq!(c.actions_ring[7].label, "L7");
        assert!(!c.actions_ring[7].is_folder());
        assert!(!c.flow.enabled);
        assert_eq!(
            c.resolve_binding(MouseBack, Some("a.exe")),
            Some(&RemapAction::Disabled)
        );
    }
    #[test]
    fn version_two_fields_roundtrip() {
        let mut c = AppConfig::default();
        let mut device = SavedDeviceSettings {
            dpi_profile: Some(DpiProfile {
                shift_stage: Some(0),
                ..DpiProfile::from_presets(&[400, 1600], Some(1600))
            }),
            sensor: SensorSettings {
                angle_snapping: Some(false),
                lift_off_mm: Some(2),
            },
            onboard_slots: vec![OnboardSlotProfile {
                name: "FPS".into(),
                dpi_stages: vec![400, 800],
                shift_dpi_idx: Some(0),
                button_mappings: vec![
                    OnboardButtonSlot::default(),
                    OnboardButtonSlot {
                        button_index: 3,
                        gshift: true,
                        action: OnboardButtonAction::Raw {
                            bytes: [0, 1, 2, 255],
                        },
                    },
                ],
                ..Default::default()
            }],
            thumbwheel_mode: Some(ThumbwheelMode::Zoom),
            game_mode_disabled_keys: Some(vec![]),
            linked_easy_switch: true,
            ..Default::default()
        };
        device.haptic_triggers.ring_hover.enabled = false;
        device.per_key_colors.insert(0x04, [0, 0x47, 255]);
        device
            .gshift_bindings
            .insert("g_key:1".into(), RemapAction::DpiShiftHold);
        c.devices.insert("kb".into(), device);
        c.smart_actions.push(SmartAction {
            id: "greet".into(),
            repeat_mode: MacroRepeatMode::Sequence,
            steps: vec![
                SmartActionStep::MouseScroll { dx: 0, dy: -3 },
                SmartActionStep::Device {
                    action: DeviceControlAction::SetDpi(800),
                },
                SmartActionStep::LightingPreset {
                    effect: RgbEffectKind::Ripple,
                    rgb: [1, 2, 3],
                    brightness: 50,
                },
            ],
            on_release_steps: vec![SmartActionStep::KeyUp { key: "a".into() }],
            ..Default::default()
        });
        let mut slices = c.actions_ring.clone();
        slices[0].icon = "folder".into();
        slices[0].folder_children = vec![slices[1].clone(), slices[2].clone()];
        c.app_rings
            .insert("paint.exe".into(), ActionsRingConfig { slices });
        c.flow.linked_host_slot = Some(1);

        let text = toml::to_string_pretty(&c).unwrap();
        assert!(text.contains("0x04 = \"#0047ff\""));
        let loaded: AppConfig = toml::from_str(&text).unwrap();
        assert_eq!(loaded, c);
        assert_eq!(
            loaded.devices["kb"]
                .haptic_triggers
                .waveform_for(HapticEvent::RingHover),
            None
        );
        assert!(loaded.smart_action("greet").is_some());
    }
    #[test]
    fn binding_layers() {
        let mut c = AppConfig::default();
        let cycle = |up| match up {
            true => RemapAction::DpiCycleUp,
            false => RemapAction::DpiCycleDown,
        };
        let mut device = SavedDeviceSettings::default();
        device.bindings.insert("mouse_back".into(), cycle(true));
        c.devices.insert("m".into(), device);
        let find = |c: &AppConfig, exe, gshift| {
            c.resolve_binding_for(MouseBack, Some("m"), exe, gshift)
                .cloned()
        };
        assert!(c.has_any_active_software_hook());
        assert_eq!(find(&c, None, false), Some(cycle(true)));
        // An unassigned G-Shift control keeps its normal action.
        assert_eq!(find(&c, None, true), Some(cycle(true)));
        c.global_gshift_bindings
            .insert("mouse_back".into(), cycle(false));
        assert_eq!(find(&c, None, true), Some(cycle(false)));
        assert_eq!(find(&c, None, false), Some(cycle(true)));
        c.app_profiles[0].enabled = true;
        assert_eq!(
            find(&c, Some("code.exe"), false),
            Some(system(SysAction::PrevTab))
        );
        assert_eq!(find(&c, Some("code.exe"), true), Some(cycle(false)));
    }
    #[test]
    fn app_ring_lookup() {
        let mut c = AppConfig::default();
        let ring = |label: &str| {
            let mut slices = AppConfig::default().actions_ring;
            slices[0].label = label.into();
            ActionsRingConfig { slices }
        };
        c.app_rings.insert("Paint.exe".into(), ring("exe"));
        c.app_rings.insert("Code Editors".into(), ring("profile"));
        c.app_profiles[0].enabled = true;
        let first = |c: &AppConfig, exe| c.resolve_actions_ring(Some(exe))[0].label.clone();
        assert_eq!(first(&c, r"C:\Apps\paint.EXE"), "exe");
        assert_eq!(first(&c, "code.exe"), "profile");
        assert_eq!(first(&c, "other.exe"), "Copy");
        c.app_rings.get_mut("Paint.exe").unwrap().slices.pop();
        assert_eq!(first(&c, "paint.exe"), "Copy");
        assert!(c.export_to(Path::new("unused.toml")).is_err());
        c.general.enable_per_app_profiles = false;
        assert_eq!(first(&c, "code.exe"), "Copy");
    }
    #[test]
    fn stale_values_are_tolerated() {
        let mut profile = DpiProfile {
            active_stage: 9,
            default_stage: 9,
            shift_stage: Some(9),
            ..DpiProfile::from_presets(&[1, 2, 3, 4, 5, 6], None)
        };
        profile.normalize();
        assert_eq!(profile.stages.len(), 5);
        assert_eq!((profile.active_stage, profile.default_stage), (4, 4));
        assert_eq!(profile.shift_stage, None);

        let device: SavedDeviceSettings = toml::from_str(
            "[per_key_colors]\n0x05='#010203'\nbad='#010203'\n0x06='red'\n0x07='#ééé'",
        )
        .unwrap();
        assert_eq!(device.per_key_colors.0, BTreeMap::from([(0x05, [1, 2, 3])]));
    }
    #[test]
    fn unknown_snapshot_values_keep_saved_settings() {
        let mut saved = SavedDeviceSettings {
            sensor: SensorSettings {
                angle_snapping: Some(true),
                lift_off_mm: None,
            },
            game_mode_disabled_keys: Some(vec![0xe3]),
            ..Default::default()
        };
        saved.per_key_colors.insert(4, [9; 3]);
        let expected = saved.clone();
        saved.apply_from_snapshot(&DeviceSnapshot {
            sensor: Some(SensorSettings::default()),
            per_key_lighting: Some(Default::default()),
            ..Default::default()
        });
        assert_eq!(saved, expected);
    }
}
