use serde::{Deserialize, Serialize};

pub const LOGITECH_VID: u16 = 0x046D;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportType {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Trackball,
    Touchpad,
    Headset,
    Numpad,
    Receiver,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RgbEffectKind {
    Off,
    Static,
    Breathing,
    Cycle,
    Wave,
}

impl RgbEffectKind {
    pub fn all() -> &'static [RgbEffectKind] {
        &[
            Self::Static,
            Self::Breathing,
            Self::Cycle,
            Self::Wave,
            Self::Off,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Static => "Static",
            Self::Breathing => "Breathing",
            Self::Cycle => "Cycle",
            Self::Wave => "Wave",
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RemapAction {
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
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionsRingSlice {
    pub label: String,
    pub subtitle: String,
    pub action: RemapAction,
}

#[derive(Debug, Clone)]
pub enum HardwareCommand {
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
    StatusBanner(String),
}
