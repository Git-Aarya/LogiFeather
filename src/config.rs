use crate::types::{
    ActionsRingSlice, DeviceControlAction, DeviceSnapshot, LogicalTrigger, MediaAction,
    OnboardMode, RemapAction, RgbEffectKind, SysAction, WheelMode,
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
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    TRIGGERS.iter().find(|(_, k)| *k == key).map(|(t, _)| *t)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppProfileRule {
    pub name: String,
    pub executables: Vec<String>,
    pub enabled: bool,
    pub dpi_override: Option<u16>,
    pub bindings: BTreeMap<String, RemapAction>,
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
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralSettings,
    pub devices: BTreeMap<String, SavedDeviceSettings>,
    pub global_bindings: BTreeMap<String, RemapAction>,
    pub app_profiles: Vec<AppProfileRule>,
    #[serde(deserialize_with = "read_ring")]
    pub actions_ring: Vec<ActionsRingSlice>,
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
            })
            .collect(),
        }
    }
}

impl AppConfig {
    pub fn matching_app_profile(&self, foreground_exe: &str) -> Option<&AppProfileRule> {
        if !self.general.enable_per_app_profiles {
            return None;
        }
        let exe = foreground_exe.rsplit(['\\', '/']).next()?;
        self.app_profiles
            .iter()
            .find(|p| p.enabled && p.executables.iter().any(|e| e.eq_ignore_ascii_case(exe)))
    }
    pub fn resolve_binding(
        &self,
        trigger: LogicalTrigger,
        foreground_exe: Option<&str>,
    ) -> Option<&RemapAction> {
        if !self.general.enable_remapping {
            return None;
        }
        let key = trigger_to_key(trigger);
        foreground_exe
            .and_then(|e| self.matching_app_profile(e))
            .and_then(|p| p.bindings.get(&key))
            .or_else(|| self.global_bindings.get(&key))
    }
    pub fn resolve_actions_ring(&self, foreground_exe: Option<&str>) -> &[ActionsRingSlice] {
        foreground_exe
            .and_then(|e| self.matching_app_profile(e))
            .and_then(|p| p.actions_ring_override.as_deref())
            .filter(|r| r.len() == 8)
            .unwrap_or(&self.actions_ring)
    }
    pub fn set_global_binding(&mut self, trigger: LogicalTrigger, action: RemapAction) {
        self.global_bindings.insert(trigger_to_key(trigger), action);
    }
    pub fn has_any_active_software_hook(&self) -> bool {
        let active = |bindings: &BTreeMap<String, RemapAction>| {
            bindings.iter().any(|(key, a)| {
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
        };
        self.general.enable_remapping
            && (active(&self.global_bindings)
                || self.general.enable_per_app_profiles
                    && self
                        .app_profiles
                        .iter()
                        .any(|p| p.enabled && active(&p.bindings)))
    }

    pub fn load_or_default() -> Self {
        config_path()
            .and_then(|path| Self::import_from(&path))
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<(), String> {
        self.export_to(&config_path()?)
    }
    pub fn import_from(path: &Path) -> Result<Self, String> {
        let data = fs::read_to_string(path).map_err(|e| e.to_string())?;
        toml::from_str(&data).map_err(|e| e.to_string())
    }
    pub fn export_to(&self, path: &Path) -> Result<(), String> {
        if self.actions_ring.len() != 8
            || self
                .app_profiles
                .iter()
                .filter_map(|p| p.actions_ring_override.as_ref())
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
    use LogicalTrigger::*;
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
}
