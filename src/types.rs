use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};

pub const LOGITECH_VID: u16 = 0x046D;
pub const MAX_DPI_STAGES: usize = 5;
pub const MAX_ONBOARD_SLOTS: usize = 5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportType {
    #[default]
    UsbWired,
    Lightspeed,
    LogiBolt,
    Unifying,
    BluetoothHid,
    BluetoothLeGatt,
}

impl TransportType {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::UsbWired => "USB",
            Self::Lightspeed => "LIGHTSPEED",
            Self::LogiBolt => "LOGI BOLT",
            Self::Unifying => "UNIFYING",
            Self::BluetoothHid => "BLUETOOTH",
            Self::BluetoothLeGatt => "BLUETOOTH LE",
        }
    }

    pub fn is_wireless(self) -> bool {
        !matches!(self, Self::UsbWired)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Trackball,
    Touchpad,
    Headset,
    Numpad,
    Receiver,
    #[default]
    Unknown,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mouse => "Mouse",
            Self::Keyboard => "Keyboard",
            Self::Trackball => "Trackball",
            Self::Touchpad => "Touchpad",
            Self::Headset => "Headset",
            Self::Numpad => "Numpad",
            Self::Receiver => "Receiver",
            Self::Unknown => "Peripheral",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargingState {
    Discharging,
    Charging,
    AlmostFull,
    Full,
    SlowCharging,
    Error,
}

impl ChargingState {
    pub fn is_charging(self) -> bool {
        matches!(
            self,
            Self::Charging | Self::AlmostFull | Self::Full | Self::SlowCharging
        )
    }

    pub fn status_label(self) -> &'static str {
        match self {
            Self::Discharging => "On Battery",
            Self::Charging => "Charging",
            Self::AlmostFull => "Top-off Charging",
            Self::Full => "Fully Charged",
            Self::SlowCharging => "Slow Charging",
            Self::Error => "Charge Fault",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatterySource {
    UnifiedBattery1004,
    BatteryStatus1000,
    BatteryVoltage1001,
    AdcMeasurement1F20,
    BleGatt180F,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub percentage: u8,
    pub charging: ChargingState,
    pub millivolts: Option<u16>,
    pub source: BatterySource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiState {
    pub current_dpi: u16,
    pub default_dpi: u16,
    pub min_dpi: u16,
    pub max_dpi: u16,
    pub step_dpi: u16,
    pub presets: Vec<u16>,
    pub active_stage: usize,
    pub sensor_index: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DpiStage {
    pub dpi_x: u16,
    /// `None` means the Y axis follows `dpi_x`.
    pub dpi_y: Option<u16>,
    pub color_rgb: [u8; 3],
}

impl Default for DpiStage {
    fn default() -> Self {
        Self {
            dpi_x: 800,
            dpi_y: None,
            color_rgb: [0x00, 0x47, 0xFF],
        }
    }
}

/// Up to [`MAX_DPI_STAGES`] stages. All stage fields are 0-based indices into `stages`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DpiProfile {
    pub active_stage: usize,
    pub default_stage: usize,
    /// Stage applied only while a DPI-shift (sniper) button is held.
    pub shift_stage: Option<usize>,
    pub stages: Vec<DpiStage>,
}

impl DpiProfile {
    pub fn from_presets(presets: &[u16], active_dpi: Option<u16>) -> Self {
        let stages: Vec<_> = presets
            .iter()
            .take(MAX_DPI_STAGES)
            .map(|&dpi_x| DpiStage {
                dpi_x,
                ..Default::default()
            })
            .collect();
        let active_stage = active_dpi
            .and_then(|dpi| stages.iter().position(|s| s.dpi_x == dpi))
            .unwrap_or(0);
        Self {
            active_stage,
            default_stage: active_stage,
            shift_stage: None,
            stages,
        }
    }

    /// Clamps hand-edited or stale indices so every stage lookup stays in range.
    pub fn normalize(&mut self) {
        self.stages.truncate(MAX_DPI_STAGES);
        let last = self.stages.len().saturating_sub(1);
        self.active_stage = self.active_stage.min(last);
        self.default_stage = self.default_stage.min(last);
        self.shift_stage = self.shift_stage.filter(|&s| s < self.stages.len());
    }

    pub fn active(&self) -> Option<&DpiStage> {
        self.stages.get(self.active_stage)
    }

    pub fn presets(&self) -> Vec<u16> {
        self.stages.iter().map(|s| s.dpi_x).collect()
    }
}

/// `None` means unsupported by the device, or left at the firmware value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SensorSettings {
    pub angle_snapping: Option<bool>,
    /// Firmware level rather than a measured height: 1 low, 2 medium, 3 high.
    pub lift_off_mm: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportRateState {
    pub current_hz: u16,
    pub supported_hz: Vec<u16>,
    pub extended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelMode {
    Ratchet,
    FreeSpin,
}

impl WheelMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ratchet => "Ratchet",
            Self::FreeSpin => "Free-Spin",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartShiftState {
    pub wheel_mode: WheelMode,
    pub auto_disengage: bool,
    /// Torque/sensitivity threshold (1..=50 in HID++ 0x2110/0x2111; 25 is balanced).
    pub threshold: u8,
    pub default_threshold: u8,
    pub enhanced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HiResScrollState {
    pub hires_enabled: bool,
    pub inverted: bool,
    pub ratchet_engaged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbwheelState {
    /// Ratchets per revolution in native mode, or zero if unknown.
    #[serde(default)]
    pub native_resolution: u16,
    /// Increments per revolution when diverted, or zero if unknown.
    #[serde(default)]
    pub diverted_resolution: u16,
    pub inverted: bool,
    pub diverted: bool,
    pub touch_capable: bool,
    pub proxy_capable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HapticWaveform {
    SharpStateChange,
    DampStateChange,
    SharpCollision,
    DampCollision,
    SubtleCollision,
    HappyAlert,
    AngryAlert,
    Completed,
    Square,
    Wave,
    Firework,
    Mad,
    Knock,
    Jingle,
    Ringing,
    WhisperCollision,
}

impl HapticWaveform {
    pub fn all_presets() -> &'static [HapticWaveform] {
        &[
            Self::SharpStateChange,
            Self::SubtleCollision,
            Self::Knock,
            Self::HappyAlert,
            Self::Completed,
            Self::Jingle,
            Self::Square,
            Self::AngryAlert,
        ]
    }

    pub fn id(self) -> u8 {
        match self {
            Self::SharpStateChange => 0x00,
            Self::DampStateChange => 0x01,
            Self::SharpCollision => 0x02,
            Self::DampCollision => 0x03,
            Self::SubtleCollision => 0x04,
            Self::HappyAlert => 0x05,
            Self::AngryAlert => 0x06,
            Self::Completed => 0x07,
            Self::Square => 0x08,
            Self::Wave => 0x09,
            Self::Firework => 0x0A,
            Self::Mad => 0x0B,
            Self::Knock => 0x0C,
            Self::Jingle => 0x0D,
            Self::Ringing => 0x0E,
            Self::WhisperCollision => 0x1B,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SharpStateChange => "Sharp Click",
            Self::DampStateChange => "Soft Bump",
            Self::SharpCollision => "Crisp Snap",
            Self::DampCollision => "Muted Thud",
            Self::SubtleCollision => "Subtle Tick",
            Self::HappyAlert => "Happy Alert",
            Self::AngryAlert => "Warning Pulse",
            Self::Completed => "Completed",
            Self::Square => "Square Pulse",
            Self::Wave => "Smooth Wave",
            Self::Firework => "Burst",
            Self::Mad => "Heavy Buzz",
            Self::Knock => "Double Knock",
            Self::Jingle => "Chime",
            Self::Ringing => "Ring",
            Self::WhisperCollision => "Whisper",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HapticState {
    pub supported: bool,
    pub enabled: bool,
    /// Intensity level 0..=100 (mapped to firmware 0/25/50/75/100 or 0..=100 scale).
    pub level: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HapticEvent {
    RingHover,
    RingSelect,
    FolderOpen,
    DialNotch,
    DpiChange,
    HostSwitch,
    SmartShiftToggle,
    SmartActionDone,
    LowBattery,
    AppSwitch,
    DesktopSwitch,
    TimerAlarm,
    ToggleStateChanged,
    CopyPaste,
}

/// Uses an explicit flag because an absent TOML value would read back as the enabled default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticTrigger {
    pub enabled: bool,
    pub waveform: HapticWaveform,
}

impl Default for HapticTrigger {
    fn default() -> Self {
        Self {
            enabled: true,
            waveform: HapticWaveform::SubtleCollision,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticTriggerConfig {
    pub ring_hover: HapticTrigger,
    pub ring_select: HapticTrigger,
    pub folder_open: HapticTrigger,
    pub dial_notch: HapticTrigger,
    pub dpi_change: HapticTrigger,
    pub host_switch: HapticTrigger,
    pub smartshift_toggle: HapticTrigger,
    pub smart_action_done: HapticTrigger,
    pub low_battery: HapticTrigger,
    pub app_switch: HapticTrigger,
    pub desktop_switch: HapticTrigger,
    pub timer_alarm: HapticTrigger,
    pub toggle_state_changed: HapticTrigger,
    pub copy_paste: HapticTrigger,
}

impl Default for HapticTriggerConfig {
    fn default() -> Self {
        use HapticWaveform::*;
        let trigger = |enabled, waveform| HapticTrigger { enabled, waveform };
        Self {
            ring_hover: trigger(true, SubtleCollision),
            ring_select: trigger(true, SharpStateChange),
            folder_open: trigger(true, DampStateChange),
            dial_notch: trigger(true, WhisperCollision),
            dpi_change: trigger(false, SharpCollision),
            host_switch: trigger(false, Completed),
            smartshift_toggle: trigger(false, DampStateChange),
            smart_action_done: trigger(true, Completed),
            low_battery: trigger(false, AngryAlert),
            app_switch: trigger(false, SubtleCollision),
            desktop_switch: trigger(false, DampStateChange),
            timer_alarm: trigger(true, Ringing),
            toggle_state_changed: trigger(true, SharpStateChange),
            copy_paste: trigger(false, WhisperCollision),
        }
    }
}

impl HapticTriggerConfig {
    /// Waveform to play for `event`, or `None` when that trigger is turned off.
    pub fn waveform_for(&self, event: HapticEvent) -> Option<HapticWaveform> {
        let trigger = match event {
            HapticEvent::RingHover => self.ring_hover,
            HapticEvent::RingSelect => self.ring_select,
            HapticEvent::FolderOpen => self.folder_open,
            HapticEvent::DialNotch => self.dial_notch,
            HapticEvent::DpiChange => self.dpi_change,
            HapticEvent::HostSwitch => self.host_switch,
            HapticEvent::SmartShiftToggle => self.smartshift_toggle,
            HapticEvent::SmartActionDone => self.smart_action_done,
            HapticEvent::LowBattery => self.low_battery,
            HapticEvent::AppSwitch => self.app_switch,
            HapticEvent::DesktopSwitch => self.desktop_switch,
            HapticEvent::TimerAlarm => self.timer_alarm,
            HapticEvent::ToggleStateChanged => self.toggle_state_changed,
            HapticEvent::CopyPaste => self.copy_paste,
        };
        trigger.enabled.then_some(trigger.waveform)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RgbEffectKind {
    Off,
    #[default]
    Static,
    Breathing,
    Cycle,
    Wave,
    Ripple,
    Starlight,
    EchoPress,
    /// Individually painted keys; colors travel in `HardwareCommand::SetPerKeyLighting`.
    PerKey,
    /// Host-driven colors sampled from the screen until another effect is set.
    ScreenSampler,
    /// Host-driven colors reacting to Windows WASAPI loopback audio.
    AudioVisualizer,
    /// Multi-frame host-driven key animation sequence.
    CustomAnimation,
}

impl RgbEffectKind {
    /// Effects that need nothing beyond a color, brightness and speed.
    pub fn all() -> &'static [RgbEffectKind] {
        &[
            Self::Static,
            Self::Breathing,
            Self::Cycle,
            Self::Wave,
            Self::Ripple,
            Self::Starlight,
            Self::EchoPress,
            Self::Off,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Static => "Static",
            Self::Breathing => "Breathing",
            Self::Cycle => "Color Cycle",
            Self::Wave => "Color Wave",
            Self::Ripple => "Ripple",
            Self::Starlight => "Starlight",
            Self::EchoPress => "Echo Press",
            Self::PerKey => "Freestyle (Per-Key)",
            Self::ScreenSampler => "Screen Sampler",
            Self::AudioVisualizer => "Audio Visualizer",
            Self::CustomAnimation => "Animations",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioVizMode {
    #[default]
    SpectrumWave,
    BassPulse,
    ReactiveBars,
}

impl AudioVizMode {
    pub fn all() -> &'static [AudioVizMode] {
        &[Self::SpectrumWave, Self::BassPulse, Self::ReactiveBars]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SpectrumWave => "Spectrum Wave",
            Self::BassPulse => "Bass Pulse",
            Self::ReactiveBars => "Reactive Bars",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioVisualizerConfig {
    pub mode: AudioVizMode,
    pub primary_rgb: [u8; 3],
    pub secondary_rgb: [u8; 3],
    /// Sensitivity percentage 10..=200.
    pub sensitivity: u8,
}

impl Default for AudioVisualizerConfig {
    fn default() -> Self {
        Self {
            mode: AudioVizMode::SpectrumWave,
            primary_rgb: [0x00, 0x47, 0xFF],
            secondary_rgb: [0x5B, 0x8C, 0xFF],
            sensitivity: 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RgbAnimationFrame {
    pub duration_ms: u16,
    pub base_rgb: [u8; 3],
    pub keys: PerKeyColors,
}

impl Default for RgbAnimationFrame {
    fn default() -> Self {
        Self {
            duration_ms: 350,
            base_rgb: [0x00, 0x1A, 0x66],
            keys: PerKeyColors::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RgbAnimation {
    pub name: String,
    pub loop_frames: bool,
    pub frames: Vec<RgbAnimationFrame>,
}

impl Default for RgbAnimation {
    fn default() -> Self {
        Self {
            name: "Custom Wave".to_string(),
            loop_frames: true,
            frames: vec![
                RgbAnimationFrame {
                    duration_ms: 400,
                    base_rgb: [0x00, 0x47, 0xFF],
                    keys: PerKeyColors::default(),
                },
                RgbAnimationFrame {
                    duration_ms: 400,
                    base_rgb: [0x5B, 0x8C, 0xFF],
                    keys: PerKeyColors::default(),
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerPerformanceMode {
    #[default]
    Performance,
    Endurance,
}

impl PowerPerformanceMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Performance => "HI (Performance)",
            Self::Endurance => "LO (Endurance)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeycontrolLayer {
    #[default]
    Base,
    GShift,
    ShiftMod,
    CtrlMod,
    AltMod,
    Layer2,
}

impl KeycontrolLayer {
    pub fn all() -> &'static [KeycontrolLayer] {
        &[
            Self::Base,
            Self::GShift,
            Self::Layer2,
            Self::ShiftMod,
            Self::CtrlMod,
            Self::AltMod,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Base => "Base",
            Self::GShift => "G-Shift",
            Self::ShiftMod => "Shift + Key",
            Self::CtrlMod => "Ctrl + Key",
            Self::AltMod => "Alt + Key",
            Self::Layer2 => "Layer 2",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeycontrolEntry {
    /// HID keyboard usage ID (0x04 = A .. 0x65 = App).
    pub usage: u8,
    pub layer: KeycontrolLayer,
    pub action: RemapAction,
}

impl Default for KeycontrolEntry {
    fn default() -> Self {
        Self {
            usage: 0x04,
            layer: KeycontrolLayer::Base,
            action: RemapAction::Passthrough,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingProtocol {
    RgbEffects8071,
    ColorLedEffects8070,
    Backlight1982,
    LampArrayWin11,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingState {
    pub protocol: LightingProtocol,
    pub effect: RgbEffectKind,
    pub rgb: [u8; 3],
    pub brightness: u8,
    pub speed: u8,
    pub software_control: bool,
}

/// RGB per key, indexed by HID keyboard usage ID.
///
/// TOML only allows string keys, so this is stored as `0x04 = "#0047ff"`. Unreadable entries are
/// skipped so that one typo cannot invalidate the whole configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, String>", into = "BTreeMap<String, String>")]
pub struct PerKeyColors(pub BTreeMap<u8, [u8; 3]>);

impl Deref for PerKeyColors {
    type Target = BTreeMap<u8, [u8; 3]>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for PerKeyColors {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl From<PerKeyColors> for BTreeMap<String, String> {
    fn from(colors: PerKeyColors) -> Self {
        colors
            .iter()
            .map(|(key, [r, g, b])| (format!("0x{key:02x}"), format!("#{r:02x}{g:02x}{b:02x}")))
            .collect()
    }
}

impl From<BTreeMap<String, String>> for PerKeyColors {
    fn from(map: BTreeMap<String, String>) -> Self {
        let parse = |key: &str, color: &str| {
            let key = u8::from_str_radix(key.strip_prefix("0x")?, 16).ok()?;
            let hex = color.strip_prefix('#').filter(|h| h.len() == 6)?;
            let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
            Some((key, [r, g, b]))
        };
        Self(map.iter().filter_map(|(k, c)| parse(k, c)).collect())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerKeyLightingState {
    /// HID usage IDs the firmware can address individually.
    pub supported_keys: Vec<u8>,
    /// Colors last written by this process. Firmware cannot report them, so `None` means unknown.
    pub colors: Option<PerKeyColors>,
}

/// Keys that Game Mode suppresses in firmware.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisabledKeysState {
    /// HID usage IDs that may be disabled; `None` when any usage is accepted.
    pub selectable: Option<Vec<u8>>,
    pub max_keys: u8,
    pub disabled: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardMode {
    OnboardMemory,
    SoftwareControl,
}

impl OnboardMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::OnboardMemory => "Onboard Memory",
            Self::SoftwareControl => "Software Control",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardProfileState {
    pub mode: OnboardMode,
    pub active_slot: u8,
    pub slot_count: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardFunction {
    TiltLeft,
    TiltRight,
    DpiUp,
    DpiDown,
    DpiCycle,
    DpiDefault,
    DpiShift,
    ProfileNext,
    ProfilePrev,
    ProfileCycle,
    GShift,
}

impl OnboardFunction {
    pub fn all() -> &'static [OnboardFunction] {
        &[
            Self::DpiUp,
            Self::DpiDown,
            Self::DpiCycle,
            Self::DpiDefault,
            Self::DpiShift,
            Self::GShift,
            Self::ProfileNext,
            Self::ProfilePrev,
            Self::ProfileCycle,
            Self::TiltLeft,
            Self::TiltRight,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TiltLeft => "Wheel Tilt Left",
            Self::TiltRight => "Wheel Tilt Right",
            Self::DpiUp => "DPI Up",
            Self::DpiDown => "DPI Down",
            Self::DpiCycle => "DPI Cycle",
            Self::DpiDefault => "Default DPI",
            Self::DpiShift => "DPI Shift",
            Self::ProfileNext => "Next Profile",
            Self::ProfilePrev => "Previous Profile",
            Self::ProfileCycle => "Cycle Profiles",
            Self::GShift => "G-Shift",
        }
    }
}

/// An assignment the firmware can run on its own, without host software.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OnboardButtonAction {
    #[default]
    Disabled,
    Mouse {
        button: MouseButtonKind,
    },
    Key {
        #[serde(default)]
        modifiers: Vec<KeyMod>,
        /// HID keyboard usage ID.
        usage: u8,
    },
    Consumer {
        /// HID consumer-page usage ID.
        usage: u16,
    },
    Function {
        function: OnboardFunction,
    },
    /// Unrecognized entry (such as a stored macro), kept verbatim so rewriting a slot preserves it.
    Raw {
        bytes: [u8; 4],
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnboardButtonSlot {
    /// 0-based position in the firmware button table.
    pub button_index: u8,
    /// Whether this entry belongs to the G-Shift layer.
    pub gshift: bool,
    pub action: OnboardButtonAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnboardSlotProfile {
    /// 1-based, matching `OnboardProfileState::active_slot`.
    pub slot_index: u8,
    pub enabled: bool,
    pub name: String,
    pub dpi_stages: Vec<u16>,
    /// 0-based indices into `dpi_stages`.
    pub default_dpi_idx: u8,
    pub shift_dpi_idx: Option<u8>,
    pub report_rate_hz: u16,
    pub lighting_effect: RgbEffectKind,
    pub lighting_rgb: [u8; 3],
    pub lighting_brightness: u8,
    pub button_mappings: Vec<OnboardButtonSlot>,
    /// `false` when the slot could only be read, so edits cannot be flashed.
    pub hardware_writable: bool,
}

impl Default for OnboardSlotProfile {
    fn default() -> Self {
        Self {
            slot_index: 1,
            enabled: false,
            name: String::new(),
            dpi_stages: Vec::new(),
            default_dpi_idx: 0,
            shift_dpi_idx: None,
            report_rate_hz: 1000,
            lighting_effect: RgbEffectKind::Static,
            lighting_rgb: [0x00, 0x47, 0xFF],
            lighting_brightness: 100,
            button_mappings: Vec::new(),
            hardware_writable: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnboardMemoryState {
    /// `true` while the host drives the device instead of its stored profiles.
    pub host_mode: bool,
    /// 1-based.
    pub active_slot: u8,
    pub slots: Vec<OnboardSlotProfile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiverProtocol {
    Bolt,
    Lightspeed,
    Unifying,
}

impl ReceiverProtocol {
    pub fn transport(self) -> TransportType {
        match self {
            Self::Bolt => TransportType::LogiBolt,
            Self::Lightspeed => TransportType::Lightspeed,
            Self::Unifying => TransportType::Unifying,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingStatus {
    #[default]
    Idle,
    Scanning {
        timeout_secs: u8,
    },
    PasskeyRequired {
        passkey: String,
    },
    Paired {
        device_name: String,
    },
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReceiverSlotInfo {
    /// 1-based pairing slot, equal to the HID++ device index.
    pub slot: u8,
    pub device_name: String,
    pub kind: DeviceKind,
    pub wpid: Option<u16>,
    pub serial: Option<String>,
    pub online: bool,
    /// `DeviceSnapshot::id` of the paired device, when it has been discovered.
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiverInfo {
    pub receiver_id: String,
    pub name: String,
    pub protocol: ReceiverProtocol,
    pub max_slots: u8,
    /// Occupied slots only.
    pub slots: Vec<ReceiverSlotInfo>,
    pub can_pair: bool,
    pub can_unpair: bool,
    pub pairing_status: PairingStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardFeaturesState {
    pub fn_inverted: Option<bool>,
    pub game_mode_enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostSwitchState {
    pub num_hosts: u8,
    /// 0-based host slot index (displayed as 1..=num_hosts in UI).
    pub current_host: u8,
    pub host_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReprogControlInfo {
    pub cid: u16,
    pub tid: u16,
    pub name: String,
    pub flags: u16,
    pub divertable: bool,
    pub persist_divertable: bool,
    pub raw_xy_capable: bool,
    pub diverted: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SilhouetteKind {
    #[default]
    Generic,
    MxMaster4,
    ErgoMouse,
    CompactMouse,
    GamingMouse,
    Trackball,
    FullKeyboard,
    TklKeyboard,
    CompactKeyboard,
}

/// Clickable control on a device drawing. `x` and `y` are fractions (0.0..=1.0) of its bounds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlHotspot {
    pub x: f32,
    pub y: f32,
    /// `0` when the control has no reprogrammable HID++ control ID.
    pub cid: u16,
    pub trigger: LogicalTrigger,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSilhouette {
    pub kind: SilhouetteKind,
    pub hotspots: Vec<ControlHotspot>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeviceSnapshot {
    pub id: String,
    pub name: String,
    pub codename: Option<String>,
    pub vendor_id: u16,
    pub product_id: u16,
    pub wpid: Option<u16>,
    pub serial: Option<String>,
    pub kind: DeviceKind,
    pub transport: TransportType,
    pub device_index: u8,
    pub online: bool,
    pub sharing_conflict: Option<String>,
    pub firmware_version: Option<String>,
    pub protocol_version: Option<(u8, u8)>,
    pub supported_features: Vec<(u16, u8)>,
    pub battery: Option<BatteryInfo>,
    pub dpi: Option<DpiState>,
    pub report_rate: Option<ReportRateState>,
    pub smartshift: Option<SmartShiftState>,
    pub hires_scroll: Option<HiResScrollState>,
    pub thumbwheel: Option<ThumbwheelState>,
    pub haptic: Option<HapticState>,
    pub lighting: Option<LightingState>,
    pub onboard_profiles: Option<OnboardProfileState>,
    pub keyboard_features: Option<KeyboardFeaturesState>,
    pub host_switch: Option<HostSwitchState>,
    pub controls: Vec<ReprogControlInfo>,
    pub dpi_profile: Option<DpiProfile>,
    pub sensor: Option<SensorSettings>,
    /// Filled after `HardwareCommand::ReadOnboardMemory`; reading flash is too slow for discovery.
    pub onboard_memory: Option<OnboardMemoryState>,
    pub per_key_lighting: Option<PerKeyLightingState>,
    pub disabled_keys: Option<DisabledKeysState>,
    pub silhouette: Option<DeviceSilhouette>,
}

impl DeviceSnapshot {
    pub fn is_mouse(&self) -> bool {
        matches!(
            self.kind,
            DeviceKind::Mouse | DeviceKind::Trackball | DeviceKind::Touchpad
        )
    }

    pub fn is_keyboard(&self) -> bool {
        matches!(self.kind, DeviceKind::Keyboard | DeviceKind::Numpad)
    }

    pub fn is_mx_series(&self) -> bool {
        let lower = self.name.to_ascii_lowercase();
        lower.contains("mx ")
            || lower.contains("ergo")
            || lower.contains("lift")
            || lower.contains("craft")
            || self.haptic.is_some()
            || self.smartshift.is_some()
            || self.thumbwheel.is_some()
    }

    /// True when the device has pointer sensitivity, scroll wheel, or polling controls.
    pub fn supports_sensitivity(&self) -> bool {
        self.is_mouse()
            || self.dpi.is_some()
            || self.report_rate.is_some()
            || self.smartshift.is_some()
            || self.hires_scroll.is_some()
            || self.thumbwheel.is_some()
    }

    /// True when the device should show the Actions Ring page. Keyboards never show it;
    /// productivity mice always show it, and gaming mice show it when `allow_all_mice` is true.
    pub fn supports_actions_ring(&self, allow_all_mice: bool) -> bool {
        if !self.is_mouse() {
            return false;
        }
        allow_all_mice || self.is_mx_series()
    }

    pub fn supports_haptics(&self) -> bool {
        self.haptic.as_ref().is_some_and(|h| h.supported)
    }

    pub fn supports_lighting(&self) -> bool {
        self.lighting.is_some() || self.per_key_lighting.is_some()
    }

    pub fn supports_onboard_memory(&self) -> bool {
        self.onboard_profiles.is_some() || self.onboard_memory.is_some()
    }

    pub fn supports_keycontrol(&self) -> bool {
        self.is_keyboard()
    }

    pub fn supports_game_mode(&self) -> bool {
        self.disabled_keys.is_some()
            || self
                .keyboard_features
                .as_ref()
                .and_then(|k| k.game_mode_enabled)
                .is_some()
    }

    pub fn supports_easy_switch(&self) -> bool {
        self.host_switch.as_ref().is_some_and(|h| h.num_hosts > 1)
    }

    /// Shows the result of `command` before the device has confirmed it. Commands for other
    /// devices and commands whose result cannot be predicted change nothing.
    pub fn expect(&mut self, command: &HardwareCommand) {
        use HardwareCommand::*;
        let own = self.id.as_str();
        match command {
            SetDpiProfile { device_id, profile } if device_id == own => {
                if let (Some(dpi), Some(stage)) = (&mut self.dpi, profile.active()) {
                    dpi.current_dpi = stage.dpi_x;
                    dpi.presets = profile.presets();
                    dpi.active_stage = profile.active_stage;
                }
                self.dpi_profile = Some(profile.clone());
            }
            SetReportRate { device_id, hz } if device_id == own => {
                if let Some(rate) = &mut self.report_rate {
                    rate.current_hz = *hz;
                }
            }
            SetSmartShift { device_id, mode, auto_disengage, threshold } if device_id == own => {
                if let Some(wheel) = &mut self.smartshift {
                    wheel.wheel_mode = *mode;
                    wheel.auto_disengage = *auto_disengage;
                    wheel.threshold = *threshold;
                }
            }
            SetHiResScroll { device_id, hires_enabled, inverted } if device_id == own => {
                if let Some(scroll) = &mut self.hires_scroll {
                    scroll.hires_enabled = *hires_enabled;
                    scroll.inverted = *inverted;
                }
            }
            SetThumbwheel { device_id, inverted, diverted } if device_id == own => {
                if let Some(wheel) = &mut self.thumbwheel {
                    wheel.inverted = *inverted;
                    wheel.diverted = *diverted;
                }
            }
            SetHaptic { device_id, enabled, level } if device_id == own => {
                if let Some(haptic) = &mut self.haptic {
                    haptic.enabled = *enabled;
                    haptic.level = *level;
                }
            }
            SetLighting { device_id, effect, rgb, brightness, speed } if device_id == own => {
                if let Some(lighting) = &mut self.lighting {
                    lighting.effect = *effect;
                    lighting.rgb = *rgb;
                    lighting.brightness = *brightness;
                    lighting.speed = *speed;
                }
            }
            SetPerKeyLighting { device_id, colors, base_rgb, brightness } if device_id == own => {
                if let Some(lighting) = &mut self.lighting {
                    lighting.effect = RgbEffectKind::PerKey;
                    lighting.rgb = *base_rgb;
                    lighting.brightness = *brightness;
                }
                if let Some(keys) = &mut self.per_key_lighting {
                    keys.colors = Some(colors.clone());
                }
            }
            SetAudioVisualizer { device_id, brightness, .. } if device_id == own => {
                if let Some(lighting) = &mut self.lighting {
                    lighting.effect = RgbEffectKind::AudioVisualizer;
                    lighting.brightness = *brightness;
                }
            }
            SetCustomAnimation { device_id, brightness, .. } if device_id == own => {
                if let Some(lighting) = &mut self.lighting {
                    lighting.effect = RgbEffectKind::CustomAnimation;
                    lighting.brightness = *brightness;
                }
            }
            SetSensorSettings { device_id, settings } if device_id == own => {
                self.sensor = Some(settings.clone());
            }
            SetFnInversion { device_id, inverted } if device_id == own => {
                if let Some(keyboard) = &mut self.keyboard_features {
                    keyboard.fn_inverted = Some(*inverted);
                }
            }
            SetGameMode { device_id, enabled } if device_id == own => {
                if let Some(keyboard) = &mut self.keyboard_features {
                    keyboard.game_mode_enabled = Some(*enabled);
                }
            }
            SetGameModeDisabledKeys { device_id, keys } if device_id == own => {
                if let Some(state) = &mut self.disabled_keys {
                    state.disabled = keys.clone();
                }
            }
            SetOnboardMode { device_id, mode, slot } if device_id == own => {
                if let Some(onboard) = &mut self.onboard_profiles {
                    onboard.mode = *mode;
                    onboard.active_slot = *slot;
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogicalTrigger {
    MouseBack,
    MouseForward,
    MouseMiddle,
    GestureButton,
    SmartShiftButton,
    ActionButton,
    HapticPanel,
    ThumbwheelLeft,
    ThumbwheelRight,
    DpiButton,
    HidppCid(u16),
    GKey(u8),
    KeyboardKey(u8),
}

impl LogicalTrigger {
    pub fn common_mouse_triggers() -> &'static [LogicalTrigger] {
        &[
            Self::MouseBack,
            Self::MouseForward,
            Self::MouseMiddle,
            Self::GestureButton,
            Self::ActionButton,
            Self::HapticPanel,
            Self::SmartShiftButton,
            Self::ThumbwheelLeft,
            Self::ThumbwheelRight,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MouseBack => "Back Button (Side)",
            Self::MouseForward => "Forward Button (Side)",
            Self::MouseMiddle => "Middle Wheel Click",
            Self::GestureButton => "Thumb Gesture Button",
            Self::SmartShiftButton => "Wheel Mode Shift Button",
            Self::ActionButton => "Thumb Action Button",
            Self::HapticPanel => "Haptic Sense Panel (MX 4)",
            Self::ThumbwheelLeft => "Thumbwheel Scroll Left",
            Self::ThumbwheelRight => "Thumbwheel Scroll Right",
            Self::DpiButton => "DPI Cycle Button",
            Self::HidppCid(_) => "Custom HID++ Control",
            Self::GKey(_) => "Programmable G-Key",
            Self::KeyboardKey(_) => "Keyboard Key (KEYCONTROL)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyMod {
    Ctrl,
    Shift,
    Alt,
    Win,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaAction {
    PlayPause,
    NextTrack,
    PrevTrack,
    Stop,
    VolumeUp,
    VolumeDown,
    VolumeMute,
}

impl MediaAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Play / Pause",
            Self::NextTrack => "Next Track",
            Self::PrevTrack => "Previous Track",
            Self::Stop => "Stop Media",
            Self::VolumeUp => "Volume Up",
            Self::VolumeDown => "Volume Down",
            Self::VolumeMute => "Mute Audio",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SysAction {
    TaskView,
    ShowDesktop,
    VirtualDesktopLeft,
    VirtualDesktopRight,
    SnapWindowLeft,
    SnapWindowRight,
    MaximizeWindow,
    MinimizeWindow,
    ScreenshotSnip,
    ClipboardHistory,
    EmojiPicker,
    LockWorkstation,
    BrowserBack,
    BrowserForward,
    NextTab,
    PrevTab,
    CloseTab,
    Copy,
    Paste,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
}

impl SysAction {
    pub fn all() -> &'static [SysAction] {
        &[
            Self::TaskView,
            Self::ShowDesktop,
            Self::VirtualDesktopLeft,
            Self::VirtualDesktopRight,
            Self::Copy,
            Self::Paste,
            Self::Undo,
            Self::Redo,
            Self::NextTab,
            Self::PrevTab,
            Self::CloseTab,
            Self::ScreenshotSnip,
            Self::ClipboardHistory,
            Self::SnapWindowLeft,
            Self::SnapWindowRight,
            Self::ZoomIn,
            Self::ZoomOut,
            Self::EmojiPicker,
            Self::LockWorkstation,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TaskView => "Task View (Win+Tab)",
            Self::ShowDesktop => "Show Desktop",
            Self::VirtualDesktopLeft => "Desktop Left",
            Self::VirtualDesktopRight => "Desktop Right",
            Self::SnapWindowLeft => "Snap Window Left",
            Self::SnapWindowRight => "Snap Window Right",
            Self::MaximizeWindow => "Maximize Window",
            Self::MinimizeWindow => "Minimize Window",
            Self::ScreenshotSnip => "Screen Snip",
            Self::ClipboardHistory => "Clipboard History",
            Self::EmojiPicker => "Emoji Panel",
            Self::LockWorkstation => "Lock PC",
            Self::BrowserBack => "Back",
            Self::BrowserForward => "Forward",
            Self::NextTab => "Next Tab",
            Self::PrevTab => "Previous Tab",
            Self::CloseTab => "Close Tab",
            Self::Copy => "Copy (Ctrl+C)",
            Self::Paste => "Paste (Ctrl+V)",
            Self::Undo => "Undo (Ctrl+Z)",
            Self::Redo => "Redo (Ctrl+Y)",
            Self::ZoomIn => "Zoom In",
            Self::ZoomOut => "Zoom Out",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceControlAction {
    CycleDpi,
    SetDpi(u16),
    ToggleSmartShift,
    SwitchHost(u8),
    CycleLightingEffect,
    PlayHaptic(HapticWaveform),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum MacroStep {
    KeyTap {
        #[serde(default)]
        modifiers: Vec<KeyMod>,
        key: String,
    },
    KeyDown {
        key: String,
    },
    KeyUp {
        key: String,
    },
    DelayMs {
        ms: u32,
    },
    Text {
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButtonKind {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl MouseButtonKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left Click",
            Self::Right => "Right Click",
            Self::Middle => "Middle Click",
            Self::Back => "Back",
            Self::Forward => "Forward",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressKind {
    #[default]
    Click,
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThumbwheelMode {
    #[default]
    HorizontalScroll,
    Zoom,
    TabSwitch,
    Volume,
    Brightness,
    BrushSize,
    TimelineScrub,
    WindowCycle,
    /// Runs the named `CustomAdjustmentConfig` referenced by `thumbwheel_adjustment_id`.
    CustomAdjustment,
    /// Runs the `ThumbwheelLeft` / `ThumbwheelRight` bindings.
    Custom,
}

impl ThumbwheelMode {
    pub fn all() -> &'static [ThumbwheelMode] {
        &[
            Self::HorizontalScroll,
            Self::Zoom,
            Self::TabSwitch,
            Self::Volume,
            Self::Brightness,
            Self::BrushSize,
            Self::TimelineScrub,
            Self::WindowCycle,
            Self::CustomAdjustment,
            Self::Custom,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HorizontalScroll => "Horizontal Scroll",
            Self::Zoom => "Zoom",
            Self::TabSwitch => "Switch Tabs",
            Self::Volume => "Volume",
            Self::Brightness => "Brightness",
            Self::BrushSize => "Brush Size",
            Self::TimelineScrub => "Timeline Scrub",
            Self::WindowCycle => "Window Cycle",
            Self::CustomAdjustment => "Custom Adjustment",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GesturePreset {
    /// Uses the directions stored in the `RemapAction::Gesture` binding.
    #[default]
    Custom,
    WindowManagement,
    VirtualDesktops,
    MediaControls,
    Navigation,
    ZoomRotate,
}

impl GesturePreset {
    pub fn all() -> &'static [GesturePreset] {
        &[
            Self::WindowManagement,
            Self::VirtualDesktops,
            Self::MediaControls,
            Self::Navigation,
            Self::ZoomRotate,
            Self::Custom,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::WindowManagement => "Window Management",
            Self::VirtualDesktops => "Virtual Desktops",
            Self::MediaControls => "Media Controls",
            Self::Navigation => "Navigation",
            Self::ZoomRotate => "Zoom & Rotate",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroRepeatMode {
    #[default]
    Once,
    RepeatWhileHolding,
    /// The first press starts repeating and the next press stops it.
    Toggle,
    /// Runs `steps` on press and `on_release_steps` on release.
    Sequence,
}

impl MacroRepeatMode {
    pub fn all() -> &'static [MacroRepeatMode] {
        &[
            Self::Once,
            Self::RepeatWhileHolding,
            Self::Toggle,
            Self::Sequence,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Once => "No Repeat",
            Self::RepeatWhileHolding => "Repeat While Holding",
            Self::Toggle => "Toggle",
            Self::Sequence => "Sequence",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum SmartActionStep {
    KeyTap {
        key: String,
    },
    KeyDown {
        key: String,
    },
    KeyUp {
        key: String,
    },
    KeyChord {
        #[serde(default)]
        modifiers: Vec<KeyMod>,
        key: String,
    },
    MouseButton {
        button: MouseButtonKind,
        #[serde(default)]
        press: PressKind,
    },
    /// Wheel notches; positive values scroll right and up.
    MouseScroll {
        #[serde(default)]
        dx: i16,
        #[serde(default)]
        dy: i16,
    },
    DelayMs {
        ms: u32,
    },
    TextPaste {
        text: String,
    },
    LaunchApp {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    OpenUrl {
        url: String,
    },
    Media {
        action: MediaAction,
    },
    System {
        action: SysAction,
    },
    Device {
        action: DeviceControlAction,
    },
    HapticPulse {
        waveform: HapticWaveform,
    },
    SwitchProfile {
        profile: String,
    },
    LightingPreset {
        effect: RgbEffectKind,
        rgb: [u8; 3],
        brightness: u8,
    },
    /// Runs any universal `RemapAction` inside a Smart Action pipeline.
    Action {
        action: Box<RemapAction>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "trigger", rename_all = "snake_case")]
pub enum SmartActionTrigger {
    #[default]
    Manual,
    /// Runs automatically when this executable gains foreground focus.
    OnAppFocus {
        exe: String,
    },
    /// Runs when this global keyboard shortcut is pressed.
    Hotkey {
        #[serde(default)]
        modifiers: Vec<KeyMod>,
        key: String,
    },
    /// Runs automatically on a recurring interval while the app is running.
    IntervalSecs {
        seconds: u32,
    },
}

/// Reusable action list, referenced from bindings through `RemapAction::SmartAction`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartAction {
    pub id: String,
    pub name: String,
    pub category: String,
    pub repeat_mode: MacroRepeatMode,
    pub trigger: SmartActionTrigger,
    pub steps: Vec<SmartActionStep>,
    /// Only used by `MacroRepeatMode::Sequence`.
    pub on_release_steps: Vec<SmartActionStep>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RingTriggerMode {
    TapToggle,
    HoldFlick,
    #[default]
    Both,
}

impl RingTriggerMode {
    pub fn all() -> &'static [RingTriggerMode] {
        &[Self::Both, Self::TapToggle, Self::HoldFlick]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TapToggle => "Tap to Toggle",
            Self::HoldFlick => "Hold & Flick",
            Self::Both => "Smart (Tap or Hold-Flick)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RingDialKind {
    Volume,
    Brightness,
    Zoom,
    TimelineScrub,
    BrushSize,
    HorizontalScroll,
}

impl RingDialKind {
    pub fn all() -> &'static [RingDialKind] {
        &[
            Self::Volume,
            Self::Brightness,
            Self::Zoom,
            Self::TimelineScrub,
            Self::BrushSize,
            Self::HorizontalScroll,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Volume => "Volume Dial",
            Self::Brightness => "Brightness Dial",
            Self::Zoom => "Zoom Dial",
            Self::TimelineScrub => "Timeline Scrub",
            Self::BrushSize => "Brush Size Dial",
            Self::HorizontalScroll => "Horizontal Scroll",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginAction {
    // Windows System & Utilities
    ToggleMicMute,
    Dictation,
    Calculator,
    WindowsSettings,
    NewVirtualDesktop,
    CloseVirtualDesktop,
    FileExplorer,
    NotificationCenter,
    // Browser (Chrome / Edge / Brave)
    BrowserNewTab,
    BrowserReopenTab,
    BrowserIncognito,
    BrowserFind,
    BrowserDevTools,
    BrowserBookmark,
    BrowserReload,
    BrowserZoomReset,
    // Code Editors (VS Code / Cursor / IDEs)
    VscodeCommandPalette,
    VscodeQuickOpen,
    VscodeToggleTerminal,
    VscodeFormatDoc,
    VscodeFindInFiles,
    VscodeToggleSidebar,
    VscodeSplitEditor,
    VscodeCommentLine,
    VscodeGoToDef,
    // Creative (Photoshop / Premiere / Resolve)
    PhotoshopBrushUp,
    PhotoshopBrushDown,
    PhotoshopNewLayer,
    PhotoshopMergeVisible,
    PhotoshopZoomFit,
    PhotoshopDeselect,
    PhotoshopCrop,
    PhotoshopExport,
    PremiereRazor,
    PremiereRippleDelete,
    PremiereAddMarker,
    PremiereFrameBack,
    PremiereFrameForward,
    // Conferencing (Zoom / Teams / Discord)
    ZoomToggleMute,
    ZoomToggleVideo,
    ZoomShareScreen,
    ZoomRaiseHand,
    TeamsToggleMute,
    TeamsToggleVideo,
    DiscordToggleMute,
    DiscordToggleDeafen,
    // Office (Excel / PowerPoint / Word)
    ExcelAutoSum,
    ExcelFilterToggle,
    ExcelInsertRow,
    PptStartSlideShow,
    PptNextSlide,
    PptPrevSlide,
    // Media & Prompt
    SpotifyLike,
    SpotifyShuffle,
    SpotifyRepeat,
    #[serde(rename = "open_ai_prompt")]
    PromptBuilder,
}

impl PluginAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::ToggleMicMute => "Mute Microphone",
            Self::Dictation => "Voice Dictation",
            Self::Calculator => "Calculator",
            Self::WindowsSettings => "Windows Settings",
            Self::NewVirtualDesktop => "New Desktop",
            Self::CloseVirtualDesktop => "Close Desktop",
            Self::FileExplorer => "File Explorer",
            Self::NotificationCenter => "Notifications",
            Self::BrowserNewTab => "New Tab",
            Self::BrowserReopenTab => "Reopen Closed Tab",
            Self::BrowserIncognito => "Private Window",
            Self::BrowserFind => "Find in Page",
            Self::BrowserDevTools => "DevTools",
            Self::BrowserBookmark => "Bookmark Page",
            Self::BrowserReload => "Reload Page",
            Self::BrowserZoomReset => "Reset Zoom",
            Self::VscodeCommandPalette => "Command Palette",
            Self::VscodeQuickOpen => "Quick Open File",
            Self::VscodeToggleTerminal => "Toggle Terminal",
            Self::VscodeFormatDoc => "Format Document",
            Self::VscodeFindInFiles => "Search Workspace",
            Self::VscodeToggleSidebar => "Toggle Sidebar",
            Self::VscodeSplitEditor => "Split Editor",
            Self::VscodeCommentLine => "Toggle Comment",
            Self::VscodeGoToDef => "Go to Definition",
            Self::PhotoshopBrushUp => "Brush Larger",
            Self::PhotoshopBrushDown => "Brush Smaller",
            Self::PhotoshopNewLayer => "New Layer",
            Self::PhotoshopMergeVisible => "Merge Visible",
            Self::PhotoshopZoomFit => "Fit to Screen",
            Self::PhotoshopDeselect => "Deselect",
            Self::PhotoshopCrop => "Crop Tool",
            Self::PhotoshopExport => "Quick Export",
            Self::PremiereRazor => "Razor Cut",
            Self::PremiereRippleDelete => "Ripple Delete",
            Self::PremiereAddMarker => "Add Marker",
            Self::PremiereFrameBack => "Step Back 1 Frame",
            Self::PremiereFrameForward => "Step Forward 1 Frame",
            Self::ZoomToggleMute => "Zoom: Mute Mic",
            Self::ZoomToggleVideo => "Zoom: Camera",
            Self::ZoomShareScreen => "Zoom: Share Screen",
            Self::ZoomRaiseHand => "Zoom: Raise Hand",
            Self::TeamsToggleMute => "Teams: Mute Mic",
            Self::TeamsToggleVideo => "Teams: Camera",
            Self::DiscordToggleMute => "Discord: Mute",
            Self::DiscordToggleDeafen => "Discord: Deafen",
            Self::ExcelAutoSum => "Excel: AutoSum",
            Self::ExcelFilterToggle => "Excel: Filter",
            Self::ExcelInsertRow => "Excel: Insert Row",
            Self::PptStartSlideShow => "Slides: Present",
            Self::PptNextSlide => "Slides: Next",
            Self::PptPrevSlide => "Slides: Previous",
            Self::SpotifyLike => "Spotify: Like",
            Self::SpotifyShuffle => "Spotify: Shuffle",
            Self::SpotifyRepeat => "Spotify: Repeat",
            Self::PromptBuilder => "Prompt Builder",
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Self::ToggleMicMute
            | Self::Dictation
            | Self::Calculator
            | Self::WindowsSettings
            | Self::NewVirtualDesktop
            | Self::CloseVirtualDesktop
            | Self::FileExplorer
            | Self::NotificationCenter => "Windows",
            Self::BrowserNewTab
            | Self::BrowserReopenTab
            | Self::BrowserIncognito
            | Self::BrowserFind
            | Self::BrowserDevTools
            | Self::BrowserBookmark
            | Self::BrowserReload
            | Self::BrowserZoomReset => "Browser",
            Self::VscodeCommandPalette
            | Self::VscodeQuickOpen
            | Self::VscodeToggleTerminal
            | Self::VscodeFormatDoc
            | Self::VscodeFindInFiles
            | Self::VscodeToggleSidebar
            | Self::VscodeSplitEditor
            | Self::VscodeCommentLine
            | Self::VscodeGoToDef => "VS Code",
            Self::PhotoshopBrushUp
            | Self::PhotoshopBrushDown
            | Self::PhotoshopNewLayer
            | Self::PhotoshopMergeVisible
            | Self::PhotoshopZoomFit
            | Self::PhotoshopDeselect
            | Self::PhotoshopCrop
            | Self::PhotoshopExport => "Photoshop",
            Self::PremiereRazor
            | Self::PremiereRippleDelete
            | Self::PremiereAddMarker
            | Self::PremiereFrameBack
            | Self::PremiereFrameForward => "Premiere",
            Self::ZoomToggleMute
            | Self::ZoomToggleVideo
            | Self::ZoomShareScreen
            | Self::ZoomRaiseHand
            | Self::TeamsToggleMute
            | Self::TeamsToggleVideo
            | Self::DiscordToggleMute
            | Self::DiscordToggleDeafen => "Meetings",
            Self::ExcelAutoSum
            | Self::ExcelFilterToggle
            | Self::ExcelInsertRow
            | Self::PptStartSlideShow
            | Self::PptNextSlide
            | Self::PptPrevSlide => "Office",
            Self::SpotifyLike | Self::SpotifyShuffle | Self::SpotifyRepeat => "Spotify",
            Self::PromptBuilder => "Quick Tools",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardAction {
    Clear,
    Unformat,
    Lowercase,
    Uppercase,
    TitleCase,
    ToggleCase,
    TrimWhitespace,
    UrlEncode,
    UrlDecode,
    HtmlEncode,
    HtmlDecode,
    Base64Encode,
    Base64Decode,
    FormatJson,
    PastePlainText,
}

impl ClipboardAction {
    pub fn all() -> &'static [Self] {
        &[
            Self::Clear,
            Self::Unformat,
            Self::PastePlainText,
            Self::Lowercase,
            Self::Uppercase,
            Self::TitleCase,
            Self::ToggleCase,
            Self::TrimWhitespace,
            Self::UrlEncode,
            Self::UrlDecode,
            Self::HtmlEncode,
            Self::HtmlDecode,
            Self::Base64Encode,
            Self::Base64Decode,
            Self::FormatJson,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "Clear Clipboard",
            Self::Unformat => "Unformat Clipboard",
            Self::Lowercase => "Make Clipboard Lowercase",
            Self::Uppercase => "Make Clipboard UPPERCASE",
            Self::TitleCase => "Make Clipboard Title Case",
            Self::ToggleCase => "Toggle Clipboard Case",
            Self::TrimWhitespace => "Trim Clipboard Whitespace",
            Self::UrlEncode => "URL Encode Clipboard",
            Self::UrlDecode => "URL Decode Clipboard",
            Self::HtmlEncode => "HTML Encode Clipboard",
            Self::HtmlDecode => "HTML Decode Clipboard",
            Self::Base64Encode => "Base64 Encode Clipboard",
            Self::Base64Decode => "Base64 Decode Clipboard",
            Self::FormatJson => "Pretty-Print JSON Clipboard",
            Self::PastePlainText => "Paste Plain Text",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateTimeAction {
    InsertDate,
    InsertTime,
    InsertDateTime,
    InsertIsoDate,
    InsertDayOfYear,
    InsertWeekNumber,
    InsertMoonPhase,
    InsertUnixTimestamp,
}

impl DateTimeAction {
    pub fn all() -> &'static [Self] {
        &[
            Self::InsertDate,
            Self::InsertTime,
            Self::InsertDateTime,
            Self::InsertIsoDate,
            Self::InsertDayOfYear,
            Self::InsertWeekNumber,
            Self::InsertMoonPhase,
            Self::InsertUnixTimestamp,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::InsertDate => "Insert Date",
            Self::InsertTime => "Insert Time",
            Self::InsertDateTime => "Insert Date & Time",
            Self::InsertIsoDate => "Insert ISO Date",
            Self::InsertDayOfYear => "Insert Day of Year",
            Self::InsertWeekNumber => "Insert Week Number",
            Self::InsertMoonPhase => "Insert Moon Phase",
            Self::InsertUnixTimestamp => "Insert Unix Timestamp",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "widget", rename_all = "snake_case")]
pub enum WidgetAction {
    StopwatchToggle,
    StopwatchLap,
    StopwatchReset,
    TimerStart {
        seconds: u32,
        #[serde(default)]
        label: String,
    },
    TimerCancel,
    BpmTap,
    Bell {
        #[serde(default)]
        tone: u8,
    },
}

impl WidgetAction {
    pub fn label(&self) -> String {
        match self {
            Self::StopwatchToggle => "Stopwatch: Start / Pause".to_string(),
            Self::StopwatchLap => "Stopwatch: Lap".to_string(),
            Self::StopwatchReset => "Stopwatch: Reset".to_string(),
            Self::TimerStart { seconds, label } => {
                if !label.is_empty() {
                    format!("Timer: {label} ({seconds}s)")
                } else if *seconds >= 60 && *seconds % 60 == 0 {
                    format!("Countdown Timer ({}m)", seconds / 60)
                } else {
                    format!("Countdown Timer ({seconds}s)")
                }
            }
            Self::TimerCancel => "Cancel Active Timer".to_string(),
            Self::BpmTap => "Beats Per Minute (Tap Tempo)".to_string(),
            Self::Bell { .. } => "Ring Bell / Chime".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowsSettingPage {
    Home,
    Display,
    NightLight,
    Sound,
    VolumeMixer,
    Bluetooth,
    Wifi,
    Vpn,
    AirplaneMode,
    Ethernet,
    BatterySaver,
    PowerSleep,
    Colors,
    Background,
    Taskbar,
    Notifications,
    FocusAssist,
    PrivacyMicrophone,
    PrivacyCamera,
    InstalledApps,
    StartupApps,
    DefaultApps,
    WindowsUpdate,
    GameMode,
    Magnifier,
    ColorFilters,
    Clipboard,
    DateTime,
    RegionLanguage,
    Storage,
    About,
    Printers,
    Mouse,
    Typing,
    Multitasking,
    LockScreen,
    Accounts,
    Developers,
    Custom(String),
}

impl WindowsSettingPage {
    pub fn builtins() -> &'static [Self] {
        &[
            Self::Home,
            Self::Display,
            Self::NightLight,
            Self::Sound,
            Self::VolumeMixer,
            Self::Bluetooth,
            Self::Wifi,
            Self::Vpn,
            Self::AirplaneMode,
            Self::Ethernet,
            Self::BatterySaver,
            Self::PowerSleep,
            Self::Colors,
            Self::Background,
            Self::Taskbar,
            Self::Notifications,
            Self::FocusAssist,
            Self::PrivacyMicrophone,
            Self::PrivacyCamera,
            Self::InstalledApps,
            Self::StartupApps,
            Self::DefaultApps,
            Self::WindowsUpdate,
            Self::GameMode,
            Self::Magnifier,
            Self::ColorFilters,
            Self::Clipboard,
            Self::DateTime,
            Self::RegionLanguage,
            Self::Storage,
            Self::About,
            Self::Printers,
            Self::Mouse,
            Self::Typing,
            Self::Multitasking,
            Self::LockScreen,
            Self::Accounts,
            Self::Developers,
        ]
    }

    pub fn uri(&self) -> String {
        match self {
            Self::Home => "ms-settings:".to_string(),
            Self::Display => "ms-settings:display".to_string(),
            Self::NightLight => "ms-settings:nightlight".to_string(),
            Self::Sound => "ms-settings:sound".to_string(),
            Self::VolumeMixer => "ms-settings:apps-volume".to_string(),
            Self::Bluetooth => "ms-settings:bluetooth".to_string(),
            Self::Wifi => "ms-settings:network-wifi".to_string(),
            Self::Vpn => "ms-settings:network-vpn".to_string(),
            Self::AirplaneMode => "ms-settings:network-airplanemode".to_string(),
            Self::Ethernet => "ms-settings:network-ethernet".to_string(),
            Self::BatterySaver => "ms-settings:batterysaver".to_string(),
            Self::PowerSleep => "ms-settings:powersleep".to_string(),
            Self::Colors => "ms-settings:colors".to_string(),
            Self::Background => "ms-settings:personalization-background".to_string(),
            Self::Taskbar => "ms-settings:taskbar".to_string(),
            Self::Notifications => "ms-settings:notifications".to_string(),
            Self::FocusAssist => "ms-settings:quiethours".to_string(),
            Self::PrivacyMicrophone => "ms-settings:privacy-microphone".to_string(),
            Self::PrivacyCamera => "ms-settings:privacy-webcam".to_string(),
            Self::InstalledApps => "ms-settings:appsfeatures".to_string(),
            Self::StartupApps => "ms-settings:startupapps".to_string(),
            Self::DefaultApps => "ms-settings:defaultapps".to_string(),
            Self::WindowsUpdate => "ms-settings:windowsupdate".to_string(),
            Self::GameMode => "ms-settings:gaming-gamemode".to_string(),
            Self::Magnifier => "ms-settings:easeofaccess-magnifier".to_string(),
            Self::ColorFilters => "ms-settings:easeofaccess-colorfilter".to_string(),
            Self::Clipboard => "ms-settings:clipboard".to_string(),
            Self::DateTime => "ms-settings:dateandtime".to_string(),
            Self::RegionLanguage => "ms-settings:regionlanguage".to_string(),
            Self::Storage => "ms-settings:storagesense".to_string(),
            Self::About => "ms-settings:about".to_string(),
            Self::Printers => "ms-settings:printers".to_string(),
            Self::Mouse => "ms-settings:mousetouchpad".to_string(),
            Self::Typing => "ms-settings:typing".to_string(),
            Self::Multitasking => "ms-settings:multitasking".to_string(),
            Self::LockScreen => "ms-settings:lockscreen".to_string(),
            Self::Accounts => "ms-settings:yourinfo".to_string(),
            Self::Developers => "ms-settings:developers".to_string(),
            Self::Custom(uri) => {
                if uri.starts_with("ms-settings:") {
                    uri.clone()
                } else {
                    format!("ms-settings:{uri}")
                }
            }
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Home => "Settings: Home".to_string(),
            Self::Display => "Settings: Display".to_string(),
            Self::NightLight => "Settings: Night Light".to_string(),
            Self::Sound => "Settings: Sound".to_string(),
            Self::VolumeMixer => "Settings: App Volume Mixer".to_string(),
            Self::Bluetooth => "Settings: Bluetooth".to_string(),
            Self::Wifi => "Settings: Wi-Fi".to_string(),
            Self::Vpn => "Settings: VPN".to_string(),
            Self::AirplaneMode => "Settings: Airplane Mode".to_string(),
            Self::Ethernet => "Settings: Ethernet".to_string(),
            Self::BatterySaver => "Settings: Battery Saver".to_string(),
            Self::PowerSleep => "Settings: Power & Sleep".to_string(),
            Self::Colors => "Settings: Colors & Theme".to_string(),
            Self::Background => "Settings: Background".to_string(),
            Self::Taskbar => "Settings: Taskbar".to_string(),
            Self::Notifications => "Settings: Notifications".to_string(),
            Self::FocusAssist => "Settings: Focus Assist".to_string(),
            Self::PrivacyMicrophone => "Settings: Microphone Privacy".to_string(),
            Self::PrivacyCamera => "Settings: Camera Privacy".to_string(),
            Self::InstalledApps => "Settings: Installed Apps".to_string(),
            Self::StartupApps => "Settings: Startup Apps".to_string(),
            Self::DefaultApps => "Settings: Default Apps".to_string(),
            Self::WindowsUpdate => "Settings: Windows Update".to_string(),
            Self::GameMode => "Settings: Windows Game Mode".to_string(),
            Self::Magnifier => "Settings: Magnifier".to_string(),
            Self::ColorFilters => "Settings: Color Filters".to_string(),
            Self::Clipboard => "Settings: Clipboard".to_string(),
            Self::DateTime => "Settings: Date & Time".to_string(),
            Self::RegionLanguage => "Settings: Region & Language".to_string(),
            Self::Storage => "Settings: Storage".to_string(),
            Self::About => "Settings: System About".to_string(),
            Self::Printers => "Settings: Printers & Scanners".to_string(),
            Self::Mouse => "Settings: Mouse & Touchpad".to_string(),
            Self::Typing => "Settings: Typing".to_string(),
            Self::Multitasking => "Settings: Multitasking".to_string(),
            Self::LockScreen => "Settings: Lock Screen".to_string(),
            Self::Accounts => "Settings: Accounts".to_string(),
            Self::Developers => "Settings: For Developers".to_string(),
            Self::Custom(uri) => format!("Settings: {uri}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemControlAction {
    BrightnessUp,
    BrightnessDown,
    BrightnessSet(u8),
    BrightnessReset,
    VolumeSet(u8),
    AppVolumeUp,
    AppVolumeDown,
    AppVolumeMute,
    SwitchAudioOutput,
    ToggleDarkMode,
    PowerPlanBalanced,
    PowerPlanHighPerformance,
    PowerPlanPowerSaver,
    DisplayOff,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    Shutdown,
    EmptyRecycleBin,
    ActivateMenuBar,
    WindowAlwaysOnTop,
    WindowCenter,
    WindowClose,
    MoveWindowNextMonitor,
    MinimizeAllOthers,
    OpenRunDialog,
    OpenWindowsSearch,
    OpenMagnifier,
    OpenQuickSettings,
    OpenWidgets,
    OpenGameBar,
    OpenTaskManager,
    OpenTerminal,
    OpenDesktopFolder,
    SwitchKeyboardLayout,
}

impl SystemControlAction {
    pub fn label(self) -> String {
        match self {
            Self::BrightnessUp => "Screen Brightness Up".to_string(),
            Self::BrightnessDown => "Screen Brightness Down".to_string(),
            Self::BrightnessSet(v) => format!("Set Brightness {v}%"),
            Self::BrightnessReset => "Reset Screen Brightness".to_string(),
            Self::VolumeSet(v) => format!("Set System Volume {v}%"),
            Self::AppVolumeUp => "Active App Volume Up".to_string(),
            Self::AppVolumeDown => "Active App Volume Down".to_string(),
            Self::AppVolumeMute => "Mute Active App".to_string(),
            Self::SwitchAudioOutput => "Switch Audio Output Device".to_string(),
            Self::ToggleDarkMode => "Toggle Dark / Light Mode".to_string(),
            Self::PowerPlanBalanced => "Power Plan: Balanced".to_string(),
            Self::PowerPlanHighPerformance => "Power Plan: High Performance".to_string(),
            Self::PowerPlanPowerSaver => "Power Plan: Power Saver".to_string(),
            Self::DisplayOff => "Turn Display Off".to_string(),
            Self::Sleep => "Sleep PC".to_string(),
            Self::Hibernate => "Hibernate PC".to_string(),
            Self::SignOut => "Sign Out".to_string(),
            Self::Restart => "Restart PC".to_string(),
            Self::Shutdown => "Shut Down PC".to_string(),
            Self::EmptyRecycleBin => "Empty Recycle Bin".to_string(),
            Self::ActivateMenuBar => "Activate Menu Bar".to_string(),
            Self::WindowAlwaysOnTop => "Pin Window Always On Top".to_string(),
            Self::WindowCenter => "Center Active Window".to_string(),
            Self::WindowClose => "Close Active Window".to_string(),
            Self::MoveWindowNextMonitor => "Move Window to Next Monitor".to_string(),
            Self::MinimizeAllOthers => "Minimize Other Windows".to_string(),
            Self::OpenRunDialog => "Windows Run (Win+R)".to_string(),
            Self::OpenWindowsSearch => "Windows Search (Win+S)".to_string(),
            Self::OpenMagnifier => "Magnifier (Win+=)".to_string(),
            Self::OpenQuickSettings => "Quick Settings (Win+A)".to_string(),
            Self::OpenWidgets => "Windows Widgets (Win+W)".to_string(),
            Self::OpenGameBar => "Game Bar (Win+G)".to_string(),
            Self::OpenTaskManager => "Task Manager".to_string(),
            Self::OpenTerminal => "Windows Terminal".to_string(),
            Self::OpenDesktopFolder => "Open Desktop Folder".to_string(),
            Self::SwitchKeyboardLayout => "Switch Keyboard Layout".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    #[default]
    ChatGpt,
    Claude,
    Gemini,
    Grok,
    Perplexity,
    Ollama,
    LmStudio,
    CustomApi,
    CustomWeb,
}

impl AiProvider {
    pub fn all() -> &'static [Self] {
        &[
            Self::ChatGpt,
            Self::Claude,
            Self::Gemini,
            Self::Grok,
            Self::Perplexity,
            Self::Ollama,
            Self::LmStudio,
            Self::CustomApi,
            Self::CustomWeb,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
            Self::Grok => "Grok",
            Self::Perplexity => "Perplexity",
            Self::Ollama => "Ollama (Local)",
            Self::LmStudio => "LM Studio (Local)",
            Self::CustomApi => "Custom API",
            Self::CustomWeb => "Custom Web URL",
        }
    }

    pub fn default_web_url(self) -> &'static str {
        match self {
            Self::ChatGpt => "https://chatgpt.com/",
            Self::Claude => "https://claude.ai/new",
            Self::Gemini => "https://gemini.google.com/app",
            Self::Grok => "https://grok.com/",
            Self::Perplexity => "https://www.perplexity.ai/",
            Self::Ollama | Self::LmStudio | Self::CustomApi | Self::CustomWeb => "",
        }
    }

    /// URL that pre-populates the prompt box directly when the provider supports query params.
    pub fn web_query_url(self, encoded_prompt: &str) -> Option<String> {
        match self {
            Self::ChatGpt => Some(format!("https://chatgpt.com/?q={encoded_prompt}")),
            Self::Claude => Some(format!("https://claude.ai/new?q={encoded_prompt}")),
            Self::Grok => Some(format!("https://grok.com/?q={encoded_prompt}")),
            Self::Perplexity => Some(format!(
                "https://www.perplexity.ai/search?q={encoded_prompt}"
            )),
            _ => None,
        }
    }

    pub fn default_api_url(self) -> &'static str {
        match self {
            Self::ChatGpt => "https://api.openai.com/v1/chat/completions",
            Self::Claude => "https://api.anthropic.com/v1/messages",
            Self::Gemini => {
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            }
            Self::Grok => "https://api.x.ai/v1/chat/completions",
            Self::Perplexity => "https://api.perplexity.ai/chat/completions",
            Self::Ollama => "http://127.0.0.1:11434/v1/chat/completions",
            Self::LmStudio => "http://127.0.0.1:1234/v1/chat/completions",
            Self::CustomApi | Self::CustomWeb => "",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::ChatGpt => "gpt-6-luna",
            Self::Claude => "claude-sonnet-5-6",
            Self::Gemini => "gemini-3.8-flash",
            Self::Grok => "grok-4.3",
            Self::Perplexity => "sonar",
            Self::Ollama => "llama3.2",
            Self::LmStudio => "local-model",
            Self::CustomApi | Self::CustomWeb => "",
        }
    }

    pub fn is_local(self) -> bool {
        matches!(self, Self::Ollama | Self::LmStudio)
    }

    pub fn supports_web_chat(self) -> bool {
        matches!(
            self,
            Self::ChatGpt
                | Self::Claude
                | Self::Gemini
                | Self::Grok
                | Self::Perplexity
                | Self::CustomWeb
        )
    }

    pub fn supports_direct_api(self) -> bool {
        !matches!(self, Self::CustomWeb)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiExecutionMode {
    /// Free web chat: copies selection, captures optional screenshot, opens AI site & auto-pastes.
    #[default]
    WebAutoPaste,
    /// Direct API (cloud API key or local Ollama / LM Studio server) with optional vision image.
    DirectApi,
}

impl AiExecutionMode {
    pub fn all() -> &'static [Self] {
        &[Self::WebAutoPaste, Self::DirectApi]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WebAutoPaste => "Free Web (Auto-Paste)",
            Self::DirectApi => "Direct API / Local Model",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiScreenshotMode {
    #[default]
    None,
    ActiveWindow,
    FullScreen,
    SelectRegion,
    SelectWindow,
}

impl AiScreenshotMode {
    pub fn all() -> &'static [Self] {
        &[
            Self::None,
            Self::ActiveWindow,
            Self::FullScreen,
            Self::SelectRegion,
            Self::SelectWindow,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No Screenshot",
            Self::ActiveWindow => "Active Window",
            Self::FullScreen => "Full Screen",
            Self::SelectRegion => "Select Screen Area",
            Self::SelectWindow => "Select a Window",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiOutputMode {
    #[default]
    Popup,
    PasteDirect,
    ClipboardOnly,
}

impl AiOutputMode {
    pub fn all() -> &'static [Self] {
        &[Self::Popup, Self::PasteDirect, Self::ClipboardOnly]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Popup => "Floating Popup",
            Self::PasteDirect => "Paste Into App",
            Self::ClipboardOnly => "Copy to Clipboard",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "ai_action", rename_all = "snake_case")]
pub enum AiPromptAction {
    OpenAssistant,
    SummarizeClipboard,
    RewriteClipboard,
    FixGrammarClipboard,
    ExplainCodeClipboard,
    TranslateClipboard {
        language: String,
    },
    CustomPrompt {
        prompt: String,
    },
    ScreenshotAsk {
        prompt: String,
        #[serde(default)]
        screenshot: AiScreenshotMode,
    },
    AskWithOptions {
        #[serde(default)]
        title: String,
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<AiProvider>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<AiExecutionMode>,
        #[serde(default)]
        screenshot: AiScreenshotMode,
        #[serde(default = "default_true_flag")]
        include_selection: bool,
        #[serde(default)]
        auto_submit: bool,
    },
}

impl AiPromptAction {
    pub fn label(&self) -> String {
        match self {
            Self::OpenAssistant => "AI Assistant: Open".to_string(),
            Self::SummarizeClipboard => "AI: Summarize Selection".to_string(),
            Self::RewriteClipboard => "AI: Rewrite Selection".to_string(),
            Self::FixGrammarClipboard => "AI: Fix Grammar".to_string(),
            Self::ExplainCodeClipboard => "AI: Explain Code".to_string(),
            Self::TranslateClipboard { language } => format!("AI: Translate to {language}"),
            Self::CustomPrompt { prompt } => {
                let short: String = prompt.chars().take(18).collect();
                format!("AI: {short}")
            }
            Self::ScreenshotAsk { screenshot, .. } => {
                format!("AI: Ask ({})", screenshot.label())
            }
            Self::AskWithOptions {
                title,
                prompt,
                provider,
                screenshot,
                ..
            } => {
                if !title.trim().is_empty() {
                    return title.clone();
                }
                let who = provider.map_or("AI", AiProvider::label);
                if !prompt.trim().is_empty() {
                    let short: String = prompt.chars().take(18).collect();
                    format!("{who}: {short}")
                } else if *screenshot != AiScreenshotMode::None {
                    format!("{who}: {}", screenshot.label())
                } else {
                    format!("{who}: Ask")
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseMoveMode {
    #[default]
    Relative,
    Absolute,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClickCount {
    #[default]
    Single,
    Double,
    Triple,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HttpMethod {
    #[default]
    Post,
    Get,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiToggleState {
    pub label: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_rgb: Option<[u8; 3]>,
    pub action: RemapAction,
}

impl Default for MultiToggleState {
    fn default() -> Self {
        Self {
            label: "State".to_string(),
            icon: String::new(),
            accent_rgb: None,
            action: RemapAction::Passthrough,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomAdjustmentConfig {
    pub id: String,
    pub name: String,
    pub cw_action: Box<RemapAction>,
    pub ccw_action: Box<RemapAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press_action: Option<Box<RemapAction>>,
}

impl Default for CustomAdjustmentConfig {
    fn default() -> Self {
        Self {
            id: "custom-dial".to_string(),
            name: "Custom Adjustment".to_string(),
            cw_action: Box::new(RemapAction::Media {
                action: MediaAction::VolumeUp,
            }),
            ccw_action: Box::new(RemapAction::Media {
                action: MediaAction::VolumeDown,
            }),
            press_action: Some(Box::new(RemapAction::Media {
                action: MediaAction::VolumeMute,
            })),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameModePreset {
    pub name: String,
    pub disabled_keys: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiEndpointConfig {
    /// Selected AI tool or local model server (ChatGPT, Claude, Gemini, Grok, Perplexity, Ollama, LM Studio, Custom).
    pub provider: AiProvider,
    /// Free web auto-paste or direct cloud/local API execution.
    pub mode: AiExecutionMode,
    /// Where direct API responses are delivered (floating popup, paste directly, or clipboard).
    pub output_mode: AiOutputMode,
    /// Automatically press Ctrl+C before running an AI prompt to capture highlighted text.
    pub auto_copy_selection: bool,
    /// Automatically paste prompt (and captured screenshot) after opening a web AI chat.
    pub auto_paste_web: bool,
    /// Automatically press Enter after pasting in web AI chat.
    pub auto_submit_web: bool,
    /// Wait time (ms) for web AI page to focus its input box before pasting.
    pub web_paste_delay_ms: u32,
    /// Default screenshot attachment mode for standard AI prompts.
    pub default_screenshot: AiScreenshotMode,
    /// Custom web URL override (empty uses `provider.default_web_url()`).
    pub chat_url: String,
    /// Custom API URL override (empty uses `provider.default_api_url()`).
    pub api_url: String,
    /// Model identifier override (empty uses `provider.default_model()`).
    pub model: String,
    /// Windows DPAPI-protected API key (base64, machine/user-local, stripped on config export).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key_protected: String,
    /// Optional fallback environment variable holding an API key.
    pub api_key_env: String,
    /// Optional system instruction prepended to direct API prompts.
    pub system_prompt: String,
}

impl Default for AiEndpointConfig {
    fn default() -> Self {
        Self {
            provider: AiProvider::ChatGpt,
            mode: AiExecutionMode::WebAutoPaste,
            output_mode: AiOutputMode::Popup,
            auto_copy_selection: true,
            auto_paste_web: true,
            auto_submit_web: false,
            web_paste_delay_ms: 2200,
            default_screenshot: AiScreenshotMode::None,
            chat_url: String::new(),
            api_url: String::new(),
            model: String::new(),
            api_key_protected: String::new(),
            api_key_env: String::new(),
            system_prompt: "Respond concisely with only the requested result.".to_string(),
        }
    }
}

impl AiEndpointConfig {
    pub fn effective_mode(&self) -> AiExecutionMode {
        if self.provider.is_local() || self.provider == AiProvider::CustomApi {
            AiExecutionMode::DirectApi
        } else if self.provider == AiProvider::CustomWeb {
            AiExecutionMode::WebAutoPaste
        } else {
            self.mode
        }
    }

    pub fn effective_web_url<'a>(&'a self, provider: AiProvider, fallback: &'a str) -> &'a str {
        if provider == self.provider && !self.chat_url.trim().is_empty() {
            self.chat_url.trim()
        } else if !provider.default_web_url().is_empty() {
            provider.default_web_url()
        } else if !self.chat_url.trim().is_empty() {
            self.chat_url.trim()
        } else {
            fallback
        }
    }

    pub fn effective_api_url(&self, provider: AiProvider) -> String {
        let model = self.effective_model(provider);
        let raw = if provider == self.provider && !self.api_url.trim().is_empty() {
            self.api_url.trim()
        } else {
            provider.default_api_url()
        };
        raw.replace("{model}", model)
    }

    pub fn effective_model(&self, provider: AiProvider) -> &str {
        if provider == self.provider && !self.model.trim().is_empty() {
            self.model.trim()
        } else {
            provider.default_model()
        }
    }

    pub fn has_saved_key(&self) -> bool {
        !self.api_key_protected.trim().is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RemapAction {
    #[default]
    Passthrough,
    Disabled,
    KeyChord {
        modifiers: Vec<KeyMod>,
        key: String,
    },
    Media {
        action: MediaAction,
    },
    System {
        action: SysAction,
    },
    Device {
        action: DeviceControlAction,
    },
    OpenActionsRing,
    LaunchCommand {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    MacroSequence {
        name: String,
        steps: Vec<MacroStep>,
    },
    TextMacro {
        text: String,
    },
    Gesture {
        click: Box<RemapAction>,
        up: Box<RemapAction>,
        down: Box<RemapAction>,
        left: Box<RemapAction>,
        right: Box<RemapAction>,
        #[serde(default = "default_gesture_threshold")]
        threshold_px: i32,
    },
    GShiftHold,
    SmartAction {
        id: String,
    },
    DpiCycleUp,
    DpiCycleDown,
    DpiShiftHold,
    OpenUrl {
        url: String,
    },
    SwitchHost {
        /// 0-based, like `HostSwitchState::current_host`.
        host_index: u8,
    },
    ToggleGameMode,
    HapticTest {
        waveform: HapticWaveform,
    },
    Plugin {
        action: PluginAction,
    },
    ToggleMicMute,
    SwitchKeyLayer {
        /// 0 = Base, 1 = Layer 2.
        layer: u8,
    },
    RingDial {
        dial: RingDialKind,
        step: i8,
    },
    Clipboard {
        action: ClipboardAction,
    },
    DateTime {
        action: DateTimeAction,
    },
    Widget {
        action: WidgetAction,
    },
    WindowsSetting {
        page: WindowsSettingPage,
    },
    SystemControl {
        action: SystemControlAction,
    },
    OpenPath {
        path: String,
    },
    PlaySound {
        #[serde(default)]
        path: String,
    },
    MouseClick {
        button: MouseButtonKind,
        #[serde(default)]
        clicks: ClickCount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<i32>,
    },
    MouseScrollAction {
        #[serde(default)]
        dx: i16,
        #[serde(default)]
        dy: i16,
    },
    MouseMove {
        #[serde(default)]
        mode: MouseMoveMode,
        x: i32,
        y: i32,
    },
    PasteUnicode {
        codepoint: u32,
    },
    RunShell {
        command: String,
        /// `"powershell"`, `"cmd"`, or executable path.
        #[serde(default = "default_shell_kind")]
        shell: String,
        #[serde(default = "default_true_flag")]
        hidden: bool,
        #[serde(default)]
        copy_output: bool,
    },
    HttpWebhook {
        #[serde(default)]
        method: HttpMethod,
        url: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        copy_response: bool,
    },
    AiAction {
        action: AiPromptAction,
    },
    MultiAction {
        #[serde(default)]
        name: String,
        steps: Vec<RemapAction>,
        #[serde(default)]
        delay_ms: u32,
    },
    MultiToggle {
        id: String,
        #[serde(default)]
        name: String,
        states: Vec<MultiToggleState>,
    },
    DelayedAction {
        delay_secs: u32,
        action: Box<RemapAction>,
        #[serde(default)]
        repeat: bool,
    },
    CustomAdjustment {
        id: String,
        #[serde(default)]
        step: i8,
    },
    ShowToast {
        title: String,
        message: String,
    },
}

fn default_shell_kind() -> String {
    "powershell".to_string()
}

fn default_true_flag() -> bool {
    true
}

fn default_gesture_threshold() -> i32 {
    38
}

impl RemapAction {
    pub fn short_label(&self) -> String {
        match self {
            Self::Passthrough => "Default (Passthrough)".to_string(),
            Self::Disabled => "Disabled".to_string(),
            Self::KeyChord { modifiers, key } => {
                let mut parts: Vec<&str> = modifiers
                    .iter()
                    .map(|m| match m {
                        KeyMod::Ctrl => "Ctrl",
                        KeyMod::Shift => "Shift",
                        KeyMod::Alt => "Alt",
                        KeyMod::Win => "Win",
                    })
                    .collect();
                parts.push(key.as_str());
                parts.join("+")
            }
            Self::Media { action } => action.label().to_string(),
            Self::System { action } => action.label().to_string(),
            Self::Device { action } => match action {
                DeviceControlAction::CycleDpi => "Cycle DPI Stage".to_string(),
                DeviceControlAction::SetDpi(d) => format!("Set {d} DPI"),
                DeviceControlAction::ToggleSmartShift => "Toggle SmartShift".to_string(),
                DeviceControlAction::SwitchHost(h) => format!("Switch to Host {}", h + 1),
                DeviceControlAction::CycleLightingEffect => "Cycle RGB Effect".to_string(),
                DeviceControlAction::PlayHaptic(w) => format!("Haptic: {}", w.label()),
            },
            Self::OpenActionsRing => "Open Actions Ring".to_string(),
            Self::LaunchCommand { program, .. } => format!("Run {program}"),
            Self::MacroSequence { name, .. } => format!("Macro: {name}"),
            Self::TextMacro { text } => {
                let preview: String = text.chars().take(14).collect();
                format!("Macro \"{preview}\"")
            }
            Self::Gesture { .. } => "4-Way Mouse Gesture".to_string(),
            Self::GShiftHold => "G-Shift (Hold)".to_string(),
            Self::SmartAction { id } => format!("Smart Action: {id}"),
            Self::DpiCycleUp => "DPI Up".to_string(),
            Self::DpiCycleDown => "DPI Down".to_string(),
            Self::DpiShiftHold => "DPI Shift (Hold)".to_string(),
            Self::OpenUrl { url } => format!("Open {url}"),
            Self::SwitchHost { host_index } => {
                format!("Switch to Host {}", u16::from(*host_index) + 1)
            }
            Self::ToggleGameMode => "Toggle Game Mode".to_string(),
            Self::HapticTest { waveform } => format!("Haptic: {}", waveform.label()),
            Self::Plugin { action } => action.label().to_string(),
            Self::ToggleMicMute => "Mute Microphone".to_string(),
            Self::SwitchKeyLayer { layer } => {
                if *layer == 0 {
                    "Key Layer: Base".to_string()
                } else {
                    format!("Key Layer {}", u16::from(*layer) + 1)
                }
            }
            Self::RingDial { dial, .. } => dial.label().to_string(),
            Self::Clipboard { action } => action.label().to_string(),
            Self::DateTime { action } => action.label().to_string(),
            Self::Widget { action } => action.label(),
            Self::WindowsSetting { page } => page.label(),
            Self::SystemControl { action } => action.label(),
            Self::OpenPath { path } => format!("Open {path}"),
            Self::PlaySound { path } => {
                if path.is_empty() {
                    "Play Sound Chime".to_string()
                } else {
                    format!("Play {path}")
                }
            }
            Self::MouseClick { button, clicks, .. } => match clicks {
                ClickCount::Single => button.label().to_string(),
                ClickCount::Double => format!("Double {}", button.label()),
                ClickCount::Triple => format!("Triple {}", button.label()),
            },
            Self::MouseScrollAction { dx, dy } => format!("Mouse Scroll ({dx}, {dy})"),
            Self::MouseMove { mode, x, y } => match mode {
                MouseMoveMode::Absolute => format!("Move Cursor ({x}, {y})"),
                MouseMoveMode::Relative => format!("Move Cursor ({x:+}, {y:+})"),
            },
            Self::PasteUnicode { codepoint } => match char::from_u32(*codepoint) {
                Some(ch) => format!("Unicode {ch} (U+{codepoint:04X})"),
                None => format!("Unicode U+{codepoint:04X}"),
            },
            Self::RunShell { command, .. } => {
                let preview: String = command.chars().take(18).collect();
                format!("Script: {preview}")
            }
            Self::HttpWebhook { method, url, .. } => format!("{} {url}", method.as_str()),
            Self::AiAction { action } => action.label(),
            Self::MultiAction { name, steps, .. } => {
                if !name.is_empty() {
                    format!("Multi-Action: {name}")
                } else {
                    format!("Multi-Action ({} steps)", steps.len())
                }
            }
            Self::MultiToggle { name, states, .. } => {
                if !name.is_empty() {
                    format!("Toggle: {name}")
                } else {
                    format!("Multi-Toggle ({} states)", states.len())
                }
            }
            Self::DelayedAction {
                delay_secs, repeat, ..
            } => {
                if *repeat {
                    format!("Repeat Every {delay_secs}s")
                } else {
                    format!("Delay {delay_secs}s")
                }
            }
            Self::CustomAdjustment { id, .. } => format!("Adjustment: {id}"),
            Self::ShowToast { title, .. } => format!("Notify: {title}"),
        }
    }
}

pub const MAX_RING_ROOT_BUBBLES: usize = 8;
pub const MAX_RING_FOLDER_BUBBLES: usize = 9;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionsRingSlice {
    pub label: String,
    pub subtitle: String,
    /// Icon name; empty selects one from `action`.
    #[serde(default)]
    pub icon: String,
    /// Optional custom accent tint for this bubble.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_rgb: Option<[u8; 3]>,
    /// When set, scrolling the wheel while hovering this bubble adjusts a live dial without closing the ring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial: Option<RingDialKind>,
    /// Optional ID of a `CustomAdjustmentConfig` used when scrolling this bubble.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_adjustment_id: Option<String>,
    /// Ignored while `folder_children` is not empty.
    pub action: RemapAction,
    /// When not empty, the bubble opens a nested ring with up to 9 sub-bubbles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folder_children: Vec<ActionsRingSlice>,
}

impl ActionsRingSlice {
    pub fn is_folder(&self) -> bool {
        !self.folder_children.is_empty()
    }

    pub fn is_dial(&self) -> bool {
        self.dial.is_some() || self.custom_adjustment_id.is_some()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowEdge {
    Left,
    #[default]
    Right,
}

/// Device hand-off and clipboard sharing with one other PC on the local network. Off by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlowConfig {
    pub enabled: bool,
    pub device_name: String,
    /// Screen edge that leads to the peer.
    pub edge: FlowEdge,
    pub peer_host: String,
    pub port: u16,
    /// Secret entered on both PCs to authenticate the link.
    pub pairing_key: String,
    pub sync_clipboard: bool,
    /// 0-based Easy-Switch slot that the peer uses, for moving devices along with the pointer.
    pub linked_host_slot: Option<u8>,
}

impl Default for FlowConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            device_name: String::new(),
            edge: FlowEdge::default(),
            peer_host: String::new(),
            port: 47_820,
            pairing_key: String::new(),
            sync_clipboard: true,
            linked_host_slot: None,
        }
    }
}

impl FlowConfig {
    pub const MIN_PAIRING_KEY_LEN: usize = 12;

    /// Flow must stay off without a real key: the link carries clipboard contents.
    pub fn is_ready(&self) -> bool {
        self.enabled
            && !self.peer_host.trim().is_empty()
            && self.pairing_key.trim().len() >= Self::MIN_PAIRING_KEY_LEN
    }
}

#[derive(Debug, Clone)]
pub enum HardwareCommand {
    /// Replace the worker's settings without sending commands to devices.
    SyncSettings {
        devices: std::collections::BTreeMap<String, crate::config::SavedDeviceSettings>,
        poll_interval_secs: u64,
    },
    RefreshAll,
    PollBatteries,
    SetDpi {
        device_id: String,
        dpi: u16,
    },
    SetDpiPresets {
        device_id: String,
        presets: Vec<u16>,
        active_stage: usize,
    },
    CycleDpiStage {
        device_id: Option<String>,
    },
    SetReportRate {
        device_id: String,
        hz: u16,
    },
    SetSmartShift {
        device_id: String,
        mode: WheelMode,
        auto_disengage: bool,
        threshold: u8,
    },
    ToggleSmartShiftMode {
        device_id: Option<String>,
    },
    SetHiResScroll {
        device_id: String,
        hires_enabled: bool,
        inverted: bool,
    },
    SetThumbwheel {
        device_id: String,
        inverted: bool,
        diverted: bool,
    },
    SetHaptic {
        device_id: String,
        enabled: bool,
        level: u8,
    },
    PlayHapticWaveform {
        device_id: Option<String>,
        waveform: HapticWaveform,
    },
    SetLighting {
        device_id: String,
        effect: RgbEffectKind,
        rgb: [u8; 3],
        brightness: u8,
        speed: u8,
    },
    SetOnboardMode {
        device_id: String,
        mode: OnboardMode,
        slot: u8,
    },
    SetFnInversion {
        device_id: String,
        inverted: bool,
    },
    SetGameMode {
        device_id: String,
        enabled: bool,
    },
    SwitchHost {
        device_id: Option<String>,
        host_index: u8,
    },
    SetControlDivert {
        device_id: String,
        cid: u16,
        diverted: bool,
    },
    SyncDivertCids {
        wanted_cids: Vec<u16>,
    },
    SetDpiProfile {
        device_id: String,
        profile: DpiProfile,
    },
    /// Moves `delta` stages, wrapping at both ends.
    StepDpiStage {
        device_id: Option<String>,
        delta: i8,
    },
    /// Applies `DpiProfile::shift_stage` while held, then restores the active stage. This is
    /// temporary, so it must not change the snapshot or the saved DPI.
    SetDpiShift {
        device_id: Option<String>,
        held: bool,
    },
    SetSensorSettings {
        device_id: String,
        settings: SensorSettings,
    },
    ReadOnboardMemory {
        device_id: String,
    },
    /// Flashes `profile` into its own `slot_index`.
    WriteOnboardSlot {
        device_id: String,
        profile: OnboardSlotProfile,
    },
    SetOnboardSlotEnabled {
        device_id: String,
        slot: u8,
        enabled: bool,
    },
    CopyOnboardSlot {
        device_id: String,
        from_slot: u8,
        to_slot: u8,
    },
    /// Restores the factory profile of `slot`.
    ResetOnboardSlot {
        device_id: String,
        slot: u8,
    },
    SetPerKeyLighting {
        device_id: String,
        colors: PerKeyColors,
        /// Color of every key missing from `colors`.
        base_rgb: [u8; 3],
        brightness: u8,
    },
    /// Applies one effect to every online device with lighting.
    SyncLighting {
        effect: RgbEffectKind,
        rgb: [u8; 3],
        brightness: u8,
        speed: u8,
    },
    /// Replaces the set of keys that Game Mode disables (HID usage IDs).
    SetGameModeDisabledKeys {
        device_id: String,
        keys: Vec<u8>,
    },
    /// Moves several devices to the same 0-based host slot.
    SwitchLinkedHosts {
        device_ids: Vec<String>,
        host_index: u8,
    },
    RefreshReceivers,
    StartPairing {
        receiver_id: String,
        timeout_secs: u8,
    },
    CancelPairing {
        receiver_id: String,
    },
    UnpairSlot {
        receiver_id: String,
        slot: u8,
    },
    SetAudioVisualizer {
        device_id: String,
        config: AudioVisualizerConfig,
        brightness: u8,
    },
    SetCustomAnimation {
        device_id: String,
        animation: RgbAnimation,
        brightness: u8,
    },
    SetPowerMode {
        device_id: String,
        mode: PowerPerformanceMode,
    },
    Shutdown,
}

/// Asynchronous event emitted from HID++ / BLE devices or low-level hooks back to the app controller.
#[derive(Debug, Clone)]
pub enum DeviceEvent {
    SnapshotsUpdated(Vec<DeviceSnapshot>),
    BatteryChanged {
        device_id: String,
        device_name: String,
        battery: BatteryInfo,
    },
    DivertedControlEvent {
        device_id: String,
        pressed_cids: Vec<u16>,
        raw_xy: Option<(i16, i16)>,
    },
    ThumbwheelEvent {
        device_id: String,
        rotation: i16,
    },
    ReceiversUpdated(Vec<ReceiverInfo>),
    PairingStatusChanged {
        receiver_id: String,
        status: PairingStatus,
    },
    /// The user moved a device to another host with its own Easy-Switch key.
    HostSwitched {
        device_id: String,
        host_index: u8,
    },
    StatusBanner(String),
}
