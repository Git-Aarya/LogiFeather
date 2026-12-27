//! Universal searchable action catalog, built-in app plugins, and curated Actions Ring presets.

use crate::types::{
    ActionsRingSlice, AiPromptAction, AiProvider, AiScreenshotMode, ClickCount, ClipboardAction,
    DateTimeAction, DeviceControlAction, HapticWaveform, HttpMethod, MediaAction, MouseButtonKind,
    MouseMoveMode, MultiToggleState, PluginAction, RemapAction, RingDialKind, SysAction,
    SystemControlAction, WidgetAction, WindowsSettingPage,
};

#[derive(Debug, Clone)]
pub struct PluginPresetItem {
    pub label: &'static str,
    pub subtitle: &'static str,
    pub icon: &'static str,
    pub action: RemapAction,
    pub dial: Option<RingDialKind>,
    pub accent_rgb: Option<[u8; 3]>,
}

/// Rich searchable entry usable across the Actions Ring Studio, Universal Action Picker,
/// Mouse Assignments, Keyboard KEYCONTROL, and Smart Actions.
#[derive(Debug, Clone)]
pub struct UniversalCatalogItem {
    pub id: String,
    pub category: &'static str,
    pub label: String,
    pub subtitle: String,
    pub keywords: String,
    pub icon: &'static str,
    pub action: RemapAction,
    pub dial: Option<RingDialKind>,
    pub accent_rgb: Option<[u8; 3]>,
}

fn item(
    id: &str,
    category: &'static str,
    label: &str,
    subtitle: &str,
    keywords: &str,
    icon: &'static str,
    action: RemapAction,
) -> UniversalCatalogItem {
    UniversalCatalogItem {
        id: id.to_owned(),
        category,
        label: label.to_owned(),
        subtitle: subtitle.to_owned(),
        keywords: keywords.to_owned(),
        icon,
        action,
        dial: None,
        accent_rgb: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn item_accent(
    id: &str,
    category: &'static str,
    label: &str,
    subtitle: &str,
    keywords: &str,
    icon: &'static str,
    action: RemapAction,
    accent: [u8; 3],
) -> UniversalCatalogItem {
    let mut entry = item(id, category, label, subtitle, keywords, icon, action);
    entry.accent_rgb = Some(accent);
    entry
}

#[allow(clippy::too_many_arguments)]
fn item_dial(
    id: &str,
    category: &'static str,
    label: &str,
    subtitle: &str,
    keywords: &str,
    icon: &'static str,
    dial: RingDialKind,
    fallback: RemapAction,
) -> UniversalCatalogItem {
    UniversalCatalogItem {
        id: id.to_owned(),
        category,
        label: label.to_owned(),
        subtitle: subtitle.to_owned(),
        keywords: keywords.to_owned(),
        icon,
        action: fallback,
        dial: Some(dial),
        accent_rgb: Some([0x00, 0x47, 0xFF]),
    }
}

pub fn universal_to_slice(entry: &UniversalCatalogItem) -> ActionsRingSlice {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static TOGGLE_SEQ: AtomicU64 = AtomicU64::new(1);

    let mut action = entry.action.clone();
    if let RemapAction::MultiToggle { id, .. } = &mut action {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() & 0xFFFFF);
        let seq = TOGGLE_SEQ.fetch_add(1, Ordering::Relaxed);
        *id = format!("toggle-{secs:x}-{seq}");
    }
    ActionsRingSlice {
        label: entry.label.clone(),
        subtitle: entry.subtitle.clone(),
        icon: entry.icon.to_owned(),
        accent_rgb: entry.accent_rgb,
        dial: entry.dial,
        custom_adjustment_id: None,
        action,
        folder_children: Vec::new(),
    }
}

/// Exhaustive categorized catalog of 140+ built-in actions, Windows settings, clipboard
/// transforms, date/time inserts, widgets, automation primitives, device controls, and plugins.
pub fn universal_categories() -> Vec<(&'static str, Vec<UniversalCatalogItem>)> {
    use PluginAction::*;
    use SystemControlAction as Sc;

    let automation = vec![
        item_accent(
            "auto.multi_action",
            "Automation",
            "Multi-Action",
            "Stack steps",
            "sequence chain combine stack multiple macro",
            "lightning",
            RemapAction::MultiAction {
                name: "Multi-Action".to_owned(),
                steps: vec![
                    RemapAction::System {
                        action: SysAction::Copy,
                    },
                    RemapAction::Clipboard {
                        action: ClipboardAction::Unformat,
                    },
                ],
                delay_ms: 80,
            },
            [0x00, 0x47, 0xFF],
        ),
        item_accent(
            "auto.multi_toggle",
            "Automation",
            "Multi-Toggle",
            "Cycle states",
            "toggle state machine mode switcher cycle work gaming",
            "switch",
            RemapAction::MultiToggle {
                id: "toggle-1".to_owned(),
                name: "Mode Toggle".to_owned(),
                states: vec![
                    MultiToggleState {
                        label: "State A".to_owned(),
                        icon: "light".to_owned(),
                        accent_rgb: Some([0x00, 0x47, 0xFF]),
                        action: RemapAction::ShowToast {
                            title: "Mode Toggle".to_owned(),
                            message: "Switched to State A".to_owned(),
                        },
                    },
                    MultiToggleState {
                        label: "State B".to_owned(),
                        icon: "game".to_owned(),
                        accent_rgb: Some([0xEF, 0x44, 0x44]),
                        action: RemapAction::ShowToast {
                            title: "Mode Toggle".to_owned(),
                            message: "Switched to State B".to_owned(),
                        },
                    },
                ],
            },
            [0x8B, 0x5C, 0xF6],
        ),
        item(
            "auto.shell_ps",
            "Automation",
            "Run PowerShell",
            "Custom script",
            "powershell script command shell automate terminal ps1",
            "lightning",
            RemapAction::RunShell {
                command: "Get-Date -Format 'yyyy-MM-dd HH:mm'".to_owned(),
                shell: "powershell".to_owned(),
                hidden: true,
                copy_output: true,
            },
        ),
        item(
            "auto.shell_cmd",
            "Automation",
            "Run CMD / Batch",
            "Custom cmd",
            "cmd batch bat command prompt shell exe",
            "lightning",
            RemapAction::RunShell {
                command: "echo Hello from LogiFeather".to_owned(),
                shell: "cmd".to_owned(),
                hidden: true,
                copy_output: false,
            },
        ),
        item(
            "auto.webhook_post",
            "Automation",
            "HTTP Webhook (POST)",
            "API / Smart home",
            "http webhook api post rest json home assistant automation",
            "globe",
            RemapAction::HttpWebhook {
                method: HttpMethod::Post,
                url: "https://example.com/webhook".to_owned(),
                body: "{\"text\":\"{{clipboard}}\"}".to_owned(),
                copy_response: false,
            },
        ),
        item(
            "auto.webhook_get",
            "Automation",
            "HTTP Request (GET)",
            "Fetch URL",
            "http get request fetch api webhook",
            "globe",
            RemapAction::HttpWebhook {
                method: HttpMethod::Get,
                url: "https://example.com/api".to_owned(),
                body: String::new(),
                copy_response: true,
            },
        ),
        item(
            "auto.delayed",
            "Automation",
            "Delayed Action (60s)",
            "Run after delay",
            "delay timer schedule wait later countdown",
            "light",
            RemapAction::DelayedAction {
                delay_secs: 60,
                action: Box::new(RemapAction::Widget {
                    action: WidgetAction::Bell { tone: 0 },
                }),
                repeat: false,
            },
        ),
        item(
            "auto.repeating",
            "Automation",
            "Repeating Timer",
            "Interval toggle",
            "repeat interval recurring timer loop schedule",
            "light",
            RemapAction::DelayedAction {
                delay_secs: 300,
                action: Box::new(RemapAction::ShowToast {
                    title: "Reminder".to_owned(),
                    message: "Interval check-in".to_owned(),
                }),
                repeat: true,
            },
        ),
        item(
            "auto.custom_adj",
            "Automation",
            "Custom Adjustment",
            "Custom dial",
            "custom adjustment encoder scroll dial cw ccw",
            "speed",
            RemapAction::CustomAdjustment {
                id: "custom-dial".to_owned(),
                step: 0,
            },
        ),
        item(
            "auto.toast",
            "Automation",
            "Show Notification",
            "Toast banner",
            "toast notification popup banner message alert",
            "apps",
            RemapAction::ShowToast {
                title: "LogiFeather".to_owned(),
                message: "Action completed".to_owned(),
            },
        ),
    ];

    let media_audio = vec![
        item_dial(
            "media.dial_volume",
            "Media & Audio",
            "Volume Dial",
            "Scroll Dial",
            "media system volume dial scroll wheel audio",
            "volume",
            RingDialKind::Volume,
            RemapAction::Media {
                action: MediaAction::VolumeMute,
            },
        ),
        item(
            "media.vol_up",
            "Media & Audio",
            "Volume Up",
            "System Audio",
            "volume up louder sound audio media",
            "volume",
            RemapAction::Media {
                action: MediaAction::VolumeUp,
            },
        ),
        item(
            "media.vol_down",
            "Media & Audio",
            "Volume Down",
            "System Audio",
            "volume down quieter sound audio media",
            "volume",
            RemapAction::Media {
                action: MediaAction::VolumeDown,
            },
        ),
        item(
            "media.mute",
            "Media & Audio",
            "Toggle Mute",
            "System Audio",
            "mute unmute audio sound volume silence",
            "mute",
            RemapAction::Media {
                action: MediaAction::VolumeMute,
            },
        ),
        item(
            "media.vol_50",
            "Media & Audio",
            "Set Volume 50%",
            "Exact Level",
            "set system volume level 50 percent",
            "volume",
            RemapAction::SystemControl {
                action: Sc::VolumeSet(50),
            },
        ),
        item(
            "media.app_vol_up",
            "Media & Audio",
            "Active App Vol Up",
            "Per-App Mixer",
            "per app active window application volume up mixer",
            "volume",
            RemapAction::SystemControl {
                action: Sc::AppVolumeUp,
            },
        ),
        item(
            "media.app_vol_down",
            "Media & Audio",
            "Active App Vol Down",
            "Per-App Mixer",
            "per app active window application volume down mixer",
            "volume",
            RemapAction::SystemControl {
                action: Sc::AppVolumeDown,
            },
        ),
        item(
            "media.app_mute",
            "Media & Audio",
            "Mute Active App",
            "Per-App Mixer",
            "mute active window app mixer silence",
            "mute",
            RemapAction::SystemControl {
                action: Sc::AppVolumeMute,
            },
        ),
        item(
            "media.switch_output",
            "Media & Audio",
            "Switch Audio Output",
            "Speakers/Headset",
            "switch audio output playback speakers headphones device",
            "switch",
            RemapAction::SystemControl {
                action: Sc::SwitchAudioOutput,
            },
        ),
        item_accent(
            "media.mic_mute",
            "Media & Audio",
            "Toggle Mic Mute",
            "Global Mic",
            "microphone mic mute unmute call meeting",
            "mute",
            RemapAction::ToggleMicMute,
            [0xEF, 0x44, 0x44],
        ),
        item(
            "media.play_pause",
            "Media & Audio",
            "Play / Pause",
            "Media",
            "play pause music video media spotify",
            "play",
            RemapAction::Media {
                action: MediaAction::PlayPause,
            },
        ),
        item(
            "media.next",
            "Media & Audio",
            "Next Track",
            "Media",
            "next track skip song music media",
            "next",
            RemapAction::Media {
                action: MediaAction::NextTrack,
            },
        ),
        item(
            "media.prev",
            "Media & Audio",
            "Previous Track",
            "Media",
            "previous track back song music media",
            "previous",
            RemapAction::Media {
                action: MediaAction::PrevTrack,
            },
        ),
        item(
            "media.stop",
            "Media & Audio",
            "Stop Media",
            "Media",
            "stop media playback",
            "off",
            RemapAction::Media {
                action: MediaAction::Stop,
            },
        ),
        item(
            "media.play_sound",
            "Media & Audio",
            "Play Sound",
            "WAV / Chime",
            "play sound wav chime audio effect alert",
            "volume",
            RemapAction::PlaySound {
                path: String::new(),
            },
        ),
    ];

    let open_launch = vec![
        item(
            "open.app",
            "Open & Launch",
            "Open Application",
            "Run .exe",
            "open application launch program app exe",
            "app",
            RemapAction::LaunchCommand {
                program: "notepad.exe".to_owned(),
                args: Vec::new(),
            },
        ),
        item(
            "open.file",
            "Open & Launch",
            "Open File / Folder",
            "Any path",
            "open file folder document directory path explorer",
            "folder",
            RemapAction::OpenPath {
                path: String::new(),
            },
        ),
        item(
            "open.webpage",
            "Open & Launch",
            "Open Webpage",
            "URL / Browser",
            "open webpage website url link browser",
            "globe",
            RemapAction::OpenUrl {
                url: "https://".to_owned(),
            },
        ),
        item(
            "open.explorer",
            "Open & Launch",
            "Windows Explorer",
            "Win+E",
            "windows explorer files folders open",
            "folder",
            RemapAction::Plugin {
                action: FileExplorer,
            },
        ),
        item(
            "open.settings",
            "Open & Launch",
            "Windows Settings",
            "Win+I",
            "windows settings preferences control panel",
            "settings",
            RemapAction::WindowsSetting {
                page: WindowsSettingPage::Home,
            },
        ),
        item(
            "open.desktop_folder",
            "Open & Launch",
            "Open Desktop Folder",
            "Explorer",
            "windows desktop folder files open",
            "desktop",
            RemapAction::SystemControl {
                action: Sc::OpenDesktopFolder,
            },
        ),
        item(
            "open.run",
            "Open & Launch",
            "Windows Run",
            "Win+R",
            "windows run dialog command execute",
            "lightning",
            RemapAction::SystemControl {
                action: Sc::OpenRunDialog,
            },
        ),
        item(
            "open.task_manager",
            "Open & Launch",
            "Task Manager",
            "Ctrl+Shift+Esc",
            "task manager processes cpu ram performance",
            "speed",
            RemapAction::SystemControl {
                action: Sc::OpenTaskManager,
            },
        ),
        item(
            "open.terminal",
            "Open & Launch",
            "Windows Terminal",
            "PowerShell / WT",
            "terminal powershell console command prompt wt",
            "app",
            RemapAction::SystemControl {
                action: Sc::OpenTerminal,
            },
        ),
        item(
            "open.calc",
            "Open & Launch",
            "Calculator",
            "Utility",
            "calculator math calc app",
            "app",
            RemapAction::Plugin { action: Calculator },
        ),
    ];

    let win_settings: Vec<UniversalCatalogItem> = WindowsSettingPage::builtins()
        .iter()
        .map(|page| {
            let uri = page.uri();
            let label = page.label();
            let short = label.strip_prefix("Settings: ").unwrap_or(&label).to_owned();
            UniversalCatalogItem {
                id: format!("winset.{}", uri.replace(':', "_")),
                category: "Windows Settings",
                label: short.clone(),
                subtitle: uri.clone(),
                keywords: format!("windows settings ms-settings {short} {uri}"),
                icon: "settings",
                action: RemapAction::WindowsSetting { page: page.clone() },
                dial: None,
                accent_rgb: None,
            }
        })
        .collect();

    let system_power = vec![
        item_dial(
            "sys.dial_brightness",
            "System & Power",
            "Brightness Dial",
            "Scroll Dial",
            "screen brightness dial monitor backlight",
            "light",
            RingDialKind::Brightness,
            RemapAction::SystemControl {
                action: Sc::BrightnessReset,
            },
        ),
        item(
            "sys.bright_up",
            "System & Power",
            "Brightness Up",
            "Display",
            "screen brightness up brighter monitor backlight",
            "light",
            RemapAction::SystemControl {
                action: Sc::BrightnessUp,
            },
        ),
        item(
            "sys.bright_down",
            "System & Power",
            "Brightness Down",
            "Display",
            "screen brightness down dimmer monitor backlight",
            "light",
            RemapAction::SystemControl {
                action: Sc::BrightnessDown,
            },
        ),
        item(
            "sys.bright_reset",
            "System & Power",
            "Reset Brightness",
            "Display 50%",
            "reset screen brightness default monitor",
            "light",
            RemapAction::SystemControl {
                action: Sc::BrightnessReset,
            },
        ),
        item(
            "sys.dark_mode",
            "System & Power",
            "Toggle Dark Mode",
            "Windows Theme",
            "dark mode light mode theme appearance toggle",
            "light",
            RemapAction::SystemControl {
                action: Sc::ToggleDarkMode,
            },
        ),
        item(
            "sys.lock",
            "System & Power",
            "Lock Workstation",
            "Win+L",
            "lock workstation pc screen security",
            "lock",
            RemapAction::System {
                action: SysAction::LockWorkstation,
            },
        ),
        item(
            "sys.display_off",
            "System & Power",
            "Turn Display Off",
            "Monitor Sleep",
            "display off screen monitor sleep power",
            "off",
            RemapAction::SystemControl {
                action: Sc::DisplayOff,
            },
        ),
        item(
            "sys.sleep",
            "System & Power",
            "Sleep PC",
            "Suspend",
            "sleep suspend pc standby power",
            "off",
            RemapAction::SystemControl { action: Sc::Sleep },
        ),
        item(
            "sys.hibernate",
            "System & Power",
            "Hibernate PC",
            "Power",
            "hibernate pc power",
            "off",
            RemapAction::SystemControl {
                action: Sc::Hibernate,
            },
        ),
        item(
            "sys.power_balanced",
            "System & Power",
            "Power: Balanced",
            "Power Plan",
            "power plan balanced battery mode",
            "speed",
            RemapAction::SystemControl {
                action: Sc::PowerPlanBalanced,
            },
        ),
        item(
            "sys.power_high",
            "System & Power",
            "Power: High Perf",
            "Power Plan",
            "power plan high performance gaming max speed",
            "speed",
            RemapAction::SystemControl {
                action: Sc::PowerPlanHighPerformance,
            },
        ),
        item(
            "sys.power_saver",
            "System & Power",
            "Power: Saver",
            "Power Plan",
            "power plan saver battery eco endurance",
            "speed",
            RemapAction::SystemControl {
                action: Sc::PowerPlanPowerSaver,
            },
        ),
        item(
            "sys.recycle",
            "System & Power",
            "Empty Recycle Bin",
            "Cleanup",
            "empty recycle bin trash delete clean",
            "off",
            RemapAction::SystemControl {
                action: Sc::EmptyRecycleBin,
            },
        ),
        item(
            "sys.screenshot",
            "System & Power",
            "Windows Screenshot",
            "Win+Shift+S",
            "screenshot snip screen capture utility",
            "snip",
            RemapAction::System {
                action: SysAction::ScreenshotSnip,
            },
        ),
        item(
            "sys.search",
            "System & Power",
            "Windows Search",
            "Win+S",
            "windows search find utility",
            "zoom",
            RemapAction::SystemControl {
                action: Sc::OpenWindowsSearch,
            },
        ),
        item(
            "sys.magnifier",
            "System & Power",
            "Magnifier",
            "Win+=",
            "magnifier zoom accessibility utility",
            "zoom",
            RemapAction::SystemControl {
                action: Sc::OpenMagnifier,
            },
        ),
        item(
            "sys.quick_settings",
            "System & Power",
            "Windows Actions",
            "Win+A Quick",
            "windows actions quick settings action center wifi bluetooth",
            "settings",
            RemapAction::SystemControl {
                action: Sc::OpenQuickSettings,
            },
        ),
        item(
            "sys.notifications",
            "System & Power",
            "Notifications",
            "Win+N",
            "notification center calendar alerts",
            "apps",
            RemapAction::Plugin {
                action: NotificationCenter,
            },
        ),
        item(
            "sys.widgets",
            "System & Power",
            "Windows Widgets",
            "Win+W",
            "windows widgets board weather news",
            "apps",
            RemapAction::SystemControl {
                action: Sc::OpenWidgets,
            },
        ),
        item(
            "sys.game_bar",
            "System & Power",
            "Game Bar",
            "Win+G",
            "xbox game bar overlay record fps",
            "game",
            RemapAction::SystemControl {
                action: Sc::OpenGameBar,
            },
        ),
        item(
            "sys.dictation",
            "System & Power",
            "Voice Dictation",
            "Win+H",
            "voice dictation speech typing microphone",
            "text",
            RemapAction::Plugin { action: Dictation },
        ),
    ];

    let navigation = vec![
        item(
            "nav.menu_bar",
            "Navigation",
            "Activate Menu Bar",
            "F10 / Alt",
            "activate menu bar navigation file edit view",
            "windows",
            RemapAction::SystemControl {
                action: Sc::ActivateMenuBar,
            },
        ),
        item(
            "nav.desktop",
            "Navigation",
            "Show Desktop",
            "Win+D",
            "desktop show minimize all",
            "desktop",
            RemapAction::System {
                action: SysAction::ShowDesktop,
            },
        ),
        item(
            "nav.task_view",
            "Navigation",
            "Task View",
            "Win+Tab",
            "task view windows mission control overview",
            "windows",
            RemapAction::System {
                action: SysAction::TaskView,
            },
        ),
        item(
            "nav.add_desktop",
            "Navigation",
            "Add Desktop",
            "Ctrl+Win+D",
            "add new virtual desktop workspace",
            "desktop",
            RemapAction::Plugin {
                action: NewVirtualDesktop,
            },
        ),
        item(
            "nav.next_desktop",
            "Navigation",
            "Next Desktop",
            "Ctrl+Win+Right",
            "next virtual desktop right workspace",
            "forward",
            RemapAction::System {
                action: SysAction::VirtualDesktopRight,
            },
        ),
        item(
            "nav.prev_desktop",
            "Navigation",
            "Previous Desktop",
            "Ctrl+Win+Left",
            "previous virtual desktop left workspace",
            "back",
            RemapAction::System {
                action: SysAction::VirtualDesktopLeft,
            },
        ),
        item(
            "nav.close_desktop",
            "Navigation",
            "Close Desktop",
            "Ctrl+Win+F4",
            "close virtual desktop remove workspace",
            "off",
            RemapAction::Plugin {
                action: CloseVirtualDesktop,
            },
        ),
        item(
            "nav.snap_left",
            "Navigation",
            "Snap Window Left",
            "Win+Left",
            "snap window left half split",
            "back",
            RemapAction::System {
                action: SysAction::SnapWindowLeft,
            },
        ),
        item(
            "nav.snap_right",
            "Navigation",
            "Snap Window Right",
            "Win+Right",
            "snap window right half split",
            "forward",
            RemapAction::System {
                action: SysAction::SnapWindowRight,
            },
        ),
        item(
            "nav.maximize",
            "Navigation",
            "Maximize Window",
            "Win+Up",
            "maximize window full",
            "windows",
            RemapAction::System {
                action: SysAction::MaximizeWindow,
            },
        ),
        item(
            "nav.minimize",
            "Navigation",
            "Minimize Window",
            "Win+Down",
            "minimize window hide",
            "windows",
            RemapAction::System {
                action: SysAction::MinimizeWindow,
            },
        ),
        item(
            "nav.always_top",
            "Navigation",
            "Always On Top",
            "Pin Window",
            "pin always on top topmost window float",
            "windows",
            RemapAction::SystemControl {
                action: Sc::WindowAlwaysOnTop,
            },
        ),
        item(
            "nav.center_win",
            "Navigation",
            "Center Window",
            "Monitor Center",
            "center active window align monitor",
            "windows",
            RemapAction::SystemControl {
                action: Sc::WindowCenter,
            },
        ),
        item(
            "nav.next_mon",
            "Navigation",
            "Move Next Monitor",
            "Win+Shift+Right",
            "move window next monitor display screen",
            "forward",
            RemapAction::SystemControl {
                action: Sc::MoveWindowNextMonitor,
            },
        ),
        item(
            "nav.min_others",
            "Navigation",
            "Minimize Others",
            "Focus Window",
            "minimize all other windows focus shake",
            "desktop",
            RemapAction::SystemControl {
                action: Sc::MinimizeAllOthers,
            },
        ),
        item(
            "nav.close_win",
            "Navigation",
            "Close Window",
            "Alt+F4",
            "close active window quit",
            "off",
            RemapAction::SystemControl {
                action: Sc::WindowClose,
            },
        ),
    ];

    let mut clipboard: Vec<UniversalCatalogItem> = ClipboardAction::all()
        .iter()
        .map(|&act| {
            let label = act.label();
            item(
                &format!("clip.{act:?}").to_ascii_lowercase(),
                "Clipboard",
                label,
                "Clipboard",
                &format!("clipboard text transform {label}"),
                "copy",
                RemapAction::Clipboard { action: act },
            )
        })
        .collect();
    clipboard.push(item(
        "clip.history",
        "Clipboard",
        "Clipboard History",
        "Win+V",
        "clipboard history paste snippets",
        "paste",
        RemapAction::System {
            action: SysAction::ClipboardHistory,
        },
    ));

    let mut datetime_widgets: Vec<UniversalCatalogItem> = DateTimeAction::all()
        .iter()
        .map(|&act| {
            let label = act.label();
            item(
                &format!("dt.{act:?}").to_ascii_lowercase(),
                "Date, Time & Widgets",
                label,
                "Date & Time",
                &format!("date time calendar stamp moon week year {label}"),
                "light",
                RemapAction::DateTime { action: act },
            )
        })
        .collect();
    datetime_widgets.extend([
        item(
            "wid.stopwatch_toggle",
            "Date, Time & Widgets",
            "Stopwatch Start/Pause",
            "Widget",
            "stopwatch timer elapsed start pause widget",
            "speed",
            RemapAction::Widget {
                action: WidgetAction::StopwatchToggle,
            },
        ),
        item(
            "wid.stopwatch_lap",
            "Date, Time & Widgets",
            "Stopwatch Lap",
            "Widget",
            "stopwatch lap split time widget",
            "speed",
            RemapAction::Widget {
                action: WidgetAction::StopwatchLap,
            },
        ),
        item(
            "wid.stopwatch_reset",
            "Date, Time & Widgets",
            "Stopwatch Reset",
            "Widget",
            "stopwatch reset clear zero widget",
            "off",
            RemapAction::Widget {
                action: WidgetAction::StopwatchReset,
            },
        ),
        item(
            "wid.timer_5m",
            "Date, Time & Widgets",
            "Countdown Timer (5m)",
            "Widget",
            "countdown timer 5 min alarm bell widget",
            "light",
            RemapAction::Widget {
                action: WidgetAction::TimerStart {
                    seconds: 300,
                    label: "5m Break".to_owned(),
                },
            },
        ),
        item(
            "wid.timer_25m",
            "Date, Time & Widgets",
            "Pomodoro Timer (25m)",
            "Widget",
            "pomodoro countdown timer 25 min focus alarm widget",
            "light",
            RemapAction::Widget {
                action: WidgetAction::TimerStart {
                    seconds: 1500,
                    label: "Pomodoro".to_owned(),
                },
            },
        ),
        item(
            "wid.timer_cancel",
            "Date, Time & Widgets",
            "Cancel Active Timer",
            "Widget",
            "cancel stop timer countdown widget",
            "off",
            RemapAction::Widget {
                action: WidgetAction::TimerCancel,
            },
        ),
        item(
            "wid.bpm",
            "Date, Time & Widgets",
            "Beats Per Minute",
            "Tap Tempo",
            "beats per minute bpm tap tempo music rhythm widget",
            "play",
            RemapAction::Widget {
                action: WidgetAction::BpmTap,
            },
        ),
        item(
            "wid.bell",
            "Date, Time & Widgets",
            "Bell / Chime",
            "Sound Widget",
            "bell chime ring sound ding notification widget",
            "volume",
            RemapAction::Widget {
                action: WidgetAction::Bell { tone: 0 },
            },
        ),
    ]);

    let mouse_keyboard = vec![
        item(
            "mk.left_click",
            "Mouse & Keyboard",
            "Left Mouse Click",
            "Mouse",
            "mouse click left button",
            "mouse",
            RemapAction::MouseClick {
                button: MouseButtonKind::Left,
                clicks: ClickCount::Single,
                x: None,
                y: None,
            },
        ),
        item(
            "mk.double_click",
            "Mouse & Keyboard",
            "Double Left Click",
            "Mouse",
            "mouse double click left button",
            "mouse",
            RemapAction::MouseClick {
                button: MouseButtonKind::Left,
                clicks: ClickCount::Double,
                x: None,
                y: None,
            },
        ),
        item(
            "mk.right_click",
            "Mouse & Keyboard",
            "Right Mouse Click",
            "Mouse",
            "mouse right click context menu",
            "mouse",
            RemapAction::MouseClick {
                button: MouseButtonKind::Right,
                clicks: ClickCount::Single,
                x: None,
                y: None,
            },
        ),
        item(
            "mk.middle_click",
            "Mouse & Keyboard",
            "Middle Mouse Click",
            "Mouse",
            "mouse middle click wheel",
            "mouse",
            RemapAction::MouseClick {
                button: MouseButtonKind::Middle,
                clicks: ClickCount::Single,
                x: None,
                y: None,
            },
        ),
        item(
            "mk.scroll_up",
            "Mouse & Keyboard",
            "Mouse Scroll Up",
            "Mouse",
            "mouse scroll wheel up",
            "mouse",
            RemapAction::MouseScrollAction { dx: 0, dy: 3 },
        ),
        item(
            "mk.scroll_down",
            "Mouse & Keyboard",
            "Mouse Scroll Down",
            "Mouse",
            "mouse scroll wheel down",
            "mouse",
            RemapAction::MouseScrollAction { dx: 0, dy: -3 },
        ),
        item(
            "mk.move_cursor",
            "Mouse & Keyboard",
            "Move Mouse Cursor",
            "Cursor (x, y)",
            "move mouse cursor position coordinates pointer",
            "mouse",
            RemapAction::MouseMove {
                mode: MouseMoveMode::Relative,
                x: 0,
                y: 0,
            },
        ),
        item(
            "mk.paste_text",
            "Mouse & Keyboard",
            "Paste Text",
            "Text snippet",
            "paste type text macro snippet keyboard",
            "text",
            RemapAction::TextMacro {
                text: String::new(),
            },
        ),
        item(
            "mk.emoji",
            "Mouse & Keyboard",
            "Emoji Picker",
            "Win+.",
            "emoji picker symbol gif kaomoji keyboard",
            "emoji",
            RemapAction::System {
                action: SysAction::EmojiPicker,
            },
        ),
        item(
            "mk.unicode_emdash",
            "Mouse & Keyboard",
            "Paste Unicode (—)",
            "U+2014",
            "paste unicode character symbol codepoint em dash",
            "text",
            RemapAction::PasteUnicode { codepoint: 0x2014 },
        ),
        item(
            "mk.unicode_check",
            "Mouse & Keyboard",
            "Paste Unicode (✓)",
            "U+2713",
            "paste unicode character checkmark symbol",
            "text",
            RemapAction::PasteUnicode { codepoint: 0x2713 },
        ),
        item(
            "mk.kb_layout",
            "Mouse & Keyboard",
            "Switch Keyboard Layout",
            "Win+Space",
            "keyboard layout input language switch ime",
            "keyboard",
            RemapAction::SystemControl {
                action: Sc::SwitchKeyboardLayout,
            },
        ),
        item(
            "mk.copy",
            "Mouse & Keyboard",
            "Copy",
            "Ctrl+C",
            "copy ctrl+c keyboard",
            "copy",
            RemapAction::System {
                action: SysAction::Copy,
            },
        ),
        item(
            "mk.paste",
            "Mouse & Keyboard",
            "Paste",
            "Ctrl+V",
            "paste ctrl+v keyboard",
            "paste",
            RemapAction::System {
                action: SysAction::Paste,
            },
        ),
        item(
            "mk.undo",
            "Mouse & Keyboard",
            "Undo",
            "Ctrl+Z",
            "undo ctrl+z keyboard",
            "undo",
            RemapAction::System {
                action: SysAction::Undo,
            },
        ),
        item(
            "mk.redo",
            "Mouse & Keyboard",
            "Redo",
            "Ctrl+Y",
            "redo ctrl+y keyboard",
            "redo",
            RemapAction::System {
                action: SysAction::Redo,
            },
        ),
    ];

    let ai_tools = vec![
        item_accent(
            "ai.open",
            "AI Tools",
            "Open AI Assistant",
            "Prompt Launcher",
            "ai assistant chat prompt launcher web",
            "globe",
            RemapAction::AiAction {
                action: AiPromptAction::OpenAssistant,
            },
            [0x8B, 0x5C, 0xF6],
        ),
        item_accent(
            "ai.summarize",
            "AI Tools",
            "AI: Summarize",
            "Clipboard Text",
            "ai summarize clipboard tldr shorten",
            "lightning",
            RemapAction::AiAction {
                action: AiPromptAction::SummarizeClipboard,
            },
            [0x8B, 0x5C, 0xF6],
        ),
        item(
            "ai.rewrite",
            "AI Tools",
            "AI: Rewrite",
            "Polish Text",
            "ai rewrite polish improve tone clipboard",
            "edit",
            RemapAction::AiAction {
                action: AiPromptAction::RewriteClipboard,
            },
        ),
        item(
            "ai.grammar",
            "AI Tools",
            "AI: Fix Grammar",
            "Proofread",
            "ai fix grammar spelling proofread clipboard",
            "edit",
            RemapAction::AiAction {
                action: AiPromptAction::FixGrammarClipboard,
            },
        ),
        item(
            "ai.explain_code",
            "AI Tools",
            "AI: Explain Code",
            "Developer",
            "ai explain code developer snippet clipboard",
            "text",
            RemapAction::AiAction {
                action: AiPromptAction::ExplainCodeClipboard,
            },
        ),
        item(
            "ai.translate",
            "AI Tools",
            "AI: Translate",
            "To English",
            "ai translate language clipboard",
            "globe",
            RemapAction::AiAction {
                action: AiPromptAction::TranslateClipboard {
                    language: "English".to_owned(),
                },
            },
        ),
        item(
            "ai.custom",
            "AI Tools",
            "AI: Custom Prompt",
            "Prompt + Selection",
            "ai custom prompt template selection clipboard chatgpt claude gemini grok ollama",
            "lightning",
            RemapAction::AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "AI: Custom Prompt".to_owned(),
                    prompt: "Turn this into concise bullet points:".to_owned(),
                    provider: None,
                    mode: None,
                    screenshot: AiScreenshotMode::None,
                    include_selection: true,
                    auto_submit: false,
                },
            },
        ),
        item_accent(
            "ai.snip_region",
            "AI Tools",
            "AI: Ask About Area",
            "Select Region Snip",
            "ai screenshot snip region area image vision capture explain chatgpt claude gemini grok",
            "snip",
            RemapAction::AiAction {
                action: AiPromptAction::ScreenshotAsk {
                    prompt: "Explain what is shown in this screenshot and help with any issue:"
                        .to_owned(),
                    screenshot: AiScreenshotMode::SelectRegion,
                },
            },
            [0x8B, 0x5C, 0xF6],
        ),
        item_accent(
            "ai.snip_window",
            "AI Tools",
            "AI: Ask About Window",
            "Pick a Window",
            "ai screenshot window picker capture vision explain",
            "windows",
            RemapAction::AiAction {
                action: AiPromptAction::ScreenshotAsk {
                    prompt: "Look at this window and explain or summarize what is on screen:"
                        .to_owned(),
                    screenshot: AiScreenshotMode::SelectWindow,
                },
            },
            [0x8B, 0x5C, 0xF6],
        ),
        item(
            "ai.active_window",
            "AI Tools",
            "AI: Active Window",
            "Instant Capture",
            "ai screenshot active window current app capture vision",
            "windows",
            RemapAction::AiAction {
                action: AiPromptAction::ScreenshotAsk {
                    prompt: "Analyze this active window screenshot:".to_owned(),
                    screenshot: AiScreenshotMode::ActiveWindow,
                },
            },
        ),
        item(
            "ai.ocr_region",
            "AI Tools",
            "AI: Extract Text (OCR)",
            "Select Area",
            "ai ocr extract text screenshot region image copy",
            "text",
            RemapAction::AiAction {
                action: AiPromptAction::ScreenshotAsk {
                    prompt: "Extract and transcribe all visible text from this screenshot verbatim:"
                        .to_owned(),
                    screenshot: AiScreenshotMode::SelectRegion,
                },
            },
        ),
        item(
            "ai.ask_chatgpt",
            "AI Tools",
            "Ask ChatGPT",
            "Selection -> Web/API",
            "chatgpt openai ask selection prompt",
            "globe",
            RemapAction::AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "Ask ChatGPT".to_owned(),
                    prompt: "Explain and help me with this:".to_owned(),
                    provider: Some(AiProvider::ChatGpt),
                    mode: None,
                    screenshot: AiScreenshotMode::None,
                    include_selection: true,
                    auto_submit: false,
                },
            },
        ),
        item(
            "ai.ask_claude",
            "AI Tools",
            "Ask Claude",
            "Selection -> Web/API",
            "claude anthropic ask selection prompt",
            "globe",
            RemapAction::AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "Ask Claude".to_owned(),
                    prompt: "Explain and help me with this:".to_owned(),
                    provider: Some(AiProvider::Claude),
                    mode: None,
                    screenshot: AiScreenshotMode::None,
                    include_selection: true,
                    auto_submit: false,
                },
            },
        ),
        item(
            "ai.ask_gemini",
            "AI Tools",
            "Ask Gemini",
            "Selection -> Web/API",
            "gemini google ask selection prompt",
            "globe",
            RemapAction::AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "Ask Gemini".to_owned(),
                    prompt: "Explain and help me with this:".to_owned(),
                    provider: Some(AiProvider::Gemini),
                    mode: None,
                    screenshot: AiScreenshotMode::None,
                    include_selection: true,
                    auto_submit: false,
                },
            },
        ),
        item(
            "ai.ask_grok",
            "AI Tools",
            "Ask Grok",
            "Selection -> Web/API",
            "grok xai ask selection prompt",
            "globe",
            RemapAction::AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "Ask Grok".to_owned(),
                    prompt: "Explain and help me with this:".to_owned(),
                    provider: Some(AiProvider::Grok),
                    mode: None,
                    screenshot: AiScreenshotMode::None,
                    include_selection: true,
                    auto_submit: false,
                },
            },
        ),
        item(
            "ai.ask_local",
            "AI Tools",
            "Ask Local Model",
            "Ollama / Offline",
            "ollama local llm offline private model ask selection",
            "lightning",
            RemapAction::AiAction {
                action: AiPromptAction::AskWithOptions {
                    title: "Ask Local Model".to_owned(),
                    prompt: "Summarize or answer this concisely:".to_owned(),
                    provider: Some(AiProvider::Ollama),
                    mode: Some(crate::types::AiExecutionMode::DirectApi),
                    screenshot: AiScreenshotMode::None,
                    include_selection: true,
                    auto_submit: false,
                },
            },
        ),
    ];

    let device_controls = vec![
        item(
            "dev.host_1",
            "Device Controls",
            "Easy-Switch Device 1",
            "Host Slot 1",
            "easy switch device 1 host slot channel",
            "switch",
            RemapAction::SwitchHost { host_index: 0 },
        ),
        item(
            "dev.host_2",
            "Device Controls",
            "Easy-Switch Device 2",
            "Host Slot 2",
            "easy switch device 2 host slot channel",
            "switch",
            RemapAction::SwitchHost { host_index: 1 },
        ),
        item(
            "dev.host_3",
            "Device Controls",
            "Easy-Switch Device 3",
            "Host Slot 3",
            "easy switch device 3 host slot channel",
            "switch",
            RemapAction::SwitchHost { host_index: 2 },
        ),
        item(
            "dev.dpi_cycle",
            "Device Controls",
            "Cycle DPI Stage",
            "Mouse Sensor",
            "dpi cycle stage sensitivity mouse",
            "speed",
            RemapAction::Device {
                action: DeviceControlAction::CycleDpi,
            },
        ),
        item(
            "dev.dpi_up",
            "Device Controls",
            "DPI Up",
            "Next Stage",
            "dpi up faster sensitivity mouse",
            "speed",
            RemapAction::DpiCycleUp,
        ),
        item(
            "dev.dpi_down",
            "Device Controls",
            "DPI Down",
            "Prev Stage",
            "dpi down slower sensitivity mouse",
            "speed",
            RemapAction::DpiCycleDown,
        ),
        item(
            "dev.smartshift",
            "Device Controls",
            "Toggle SmartShift",
            "Ratchet/Free",
            "smartshift ratchet free spin scroll wheel toggle",
            "mouse",
            RemapAction::Device {
                action: DeviceControlAction::ToggleSmartShift,
            },
        ),
        item(
            "dev.game_mode",
            "Device Controls",
            "Toggle Game Mode",
            "Keyboard Lock",
            "game mode toggle disable keys keyboard",
            "game",
            RemapAction::ToggleGameMode,
        ),
        item(
            "dev.layer2",
            "Device Controls",
            "Switch Key Layer 2",
            "KEYCONTROL",
            "keycontrol layer 2 keyboard switch",
            "keyboard",
            RemapAction::SwitchKeyLayer { layer: 1 },
        ),
        item(
            "dev.rgb_cycle",
            "Device Controls",
            "Cycle RGB Effect",
            "LIGHTSYNC",
            "lightsync rgb lighting cycle effect",
            "light",
            RemapAction::Device {
                action: DeviceControlAction::CycleLightingEffect,
            },
        ),
        item(
            "dev.haptic_pulse",
            "Device Controls",
            "Play Haptic Pulse",
            "MX Haptics",
            "haptic feedback vibration pulse test waveform",
            "mouse",
            RemapAction::HapticTest {
                waveform: HapticWaveform::SharpStateChange,
            },
        ),
    ];

    let mut app_plugins = vec![
        item_dial(
            "dial.zoom",
            "App Plugins & Dials",
            "Zoom Dial",
            "Scroll Dial",
            "zoom dial scroll magnify",
            "zoom",
            RingDialKind::Zoom,
            RemapAction::Plugin {
                action: BrowserZoomReset,
            },
        ),
        item_dial(
            "dial.timeline",
            "App Plugins & Dials",
            "Timeline Scrub Dial",
            "Scroll Dial",
            "timeline scrub video premiere resolve dial",
            "play",
            RingDialKind::TimelineScrub,
            RemapAction::Media {
                action: MediaAction::PlayPause,
            },
        ),
        item_dial(
            "dial.brush",
            "App Plugins & Dials",
            "Brush Size Dial",
            "Scroll Dial",
            "brush size photoshop creative dial",
            "edit",
            RingDialKind::BrushSize,
            RemapAction::Plugin {
                action: PhotoshopBrushUp,
            },
        ),
        item_dial(
            "dial.hscroll",
            "App Plugins & Dials",
            "Horizontal Scroll Dial",
            "Scroll Dial",
            "horizontal scroll pan dial",
            "forward",
            RingDialKind::HorizontalScroll,
            RemapAction::System {
                action: SysAction::NextTab,
            },
        ),
    ];
    for &(cat_name, ref items) in &plugin_categories() {
        if cat_name == "Windows" || cat_name == "Live Dials" || cat_name == "Quick Tools" {
            continue;
        }
        for p in items {
            app_plugins.push(UniversalCatalogItem {
                id: format!(
                    "plug.{}.{}",
                    cat_name.to_ascii_lowercase().replace(' ', "_"),
                    p.label.to_ascii_lowercase().replace([' ', ':', '/'], "_")
                ),
                category: "App Plugins & Dials",
                label: format!("{cat_name}: {}", p.label),
                subtitle: p.subtitle.to_owned(),
                keywords: format!("{cat_name} {} {} plugin app", p.label, p.subtitle),
                icon: p.icon,
                action: p.action.clone(),
                dial: p.dial,
                accent_rgb: p.accent_rgb,
            });
        }
    }

    vec![
        ("Automation", automation),
        ("Media & Audio", media_audio),
        ("Open & Launch", open_launch),
        ("Windows Settings", win_settings),
        ("System & Power", system_power),
        ("Navigation", navigation),
        ("Clipboard", clipboard),
        ("Date, Time & Widgets", datetime_widgets),
        ("Mouse & Keyboard", mouse_keyboard),
        ("AI Tools", ai_tools),
        ("Device Controls", device_controls),
        ("App Plugins & Dials", app_plugins),
    ]
}

/// Multi-word case-insensitive search across every category, label, subtitle, and keyword.
pub fn search_catalog(query: &str) -> Vec<UniversalCatalogItem> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let cats = universal_categories();
    if terms.is_empty() {
        return cats.into_iter().flat_map(|(_, items)| items).collect();
    }
    let mut matches = Vec::new();
    for (_, items) in cats {
        for entry in items {
            let haystack = format!(
                "{} {} {} {}",
                entry.label.to_ascii_lowercase(),
                entry.subtitle.to_ascii_lowercase(),
                entry.category.to_ascii_lowercase(),
                entry.keywords.to_ascii_lowercase()
            );
            if terms.iter().all(|t| haystack.contains(t.as_str())) {
                matches.push(entry);
            }
        }
    }
    matches
}

fn plugin(
    label: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    action: PluginAction,
    accent: Option<[u8; 3]>,
) -> PluginPresetItem {
    PluginPresetItem {
        label,
        subtitle,
        icon,
        action: RemapAction::Plugin { action },
        dial: None,
        accent_rgb: accent,
    }
}

fn sys(
    label: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    action: SysAction,
) -> PluginPresetItem {
    PluginPresetItem {
        label,
        subtitle,
        icon,
        action: RemapAction::System { action },
        dial: None,
        accent_rgb: None,
    }
}

fn media(
    label: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    action: MediaAction,
) -> PluginPresetItem {
    PluginPresetItem {
        label,
        subtitle,
        icon,
        action: RemapAction::Media { action },
        dial: None,
        accent_rgb: None,
    }
}

fn dial_item(
    label: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    dial: RingDialKind,
    fallback: RemapAction,
) -> PluginPresetItem {
    PluginPresetItem {
        label,
        subtitle,
        icon,
        action: fallback,
        dial: Some(dial),
        accent_rgb: Some([0x00, 0x47, 0xFF]),
    }
}

pub fn plugin_categories() -> Vec<(&'static str, Vec<PluginPresetItem>)> {
    use PluginAction::*;
    vec![
        (
            "Windows",
            vec![
                sys("Screen Snip", "Win+Shift+S", "snip", SysAction::ScreenshotSnip),
                sys("Emoji", "Win+.", "emoji", SysAction::EmojiPicker),
                sys("Clipboard", "Win+V", "copy", SysAction::ClipboardHistory),
                plugin(
                    "Mute Mic",
                    "System Mic",
                    "mute",
                    ToggleMicMute,
                    Some([0xEF, 0x44, 0x44]),
                ),
                sys("Task View", "Win+Tab", "windows", SysAction::TaskView),
                sys("Desktop", "Show Desktop", "desktop", SysAction::ShowDesktop),
                sys("Snap Left", "Win+Left", "back", SysAction::SnapWindowLeft),
                sys("Snap Right", "Win+Right", "forward", SysAction::SnapWindowRight),
                plugin("Dictation", "Win+H", "text", Dictation, None),
                plugin("Calculator", "Launch Calc", "app", Calculator, None),
                plugin("Explorer", "Win+E", "folder", FileExplorer, None),
                plugin("Settings", "Win+I", "settings", WindowsSettings, None),
                plugin("New Desk", "Ctrl+Win+D", "desktop", NewVirtualDesktop, None),
                sys("Lock PC", "Lock Screen", "lock", SysAction::LockWorkstation),
            ],
        ),
        (
            "Live Dials",
            vec![
                dial_item(
                    "Volume",
                    "Scroll Dial",
                    "volume",
                    RingDialKind::Volume,
                    RemapAction::Media {
                        action: MediaAction::VolumeMute,
                    },
                ),
                dial_item(
                    "Brightness",
                    "Scroll Dial",
                    "light",
                    RingDialKind::Brightness,
                    RemapAction::RingDial {
                        dial: RingDialKind::Brightness,
                        step: 1,
                    },
                ),
                dial_item(
                    "Zoom",
                    "Scroll Dial",
                    "zoom",
                    RingDialKind::Zoom,
                    RemapAction::Plugin {
                        action: BrowserZoomReset,
                    },
                ),
                dial_item(
                    "Timeline",
                    "Scrub Dial",
                    "play",
                    RingDialKind::TimelineScrub,
                    RemapAction::Media {
                        action: MediaAction::PlayPause,
                    },
                ),
                dial_item(
                    "Brush Size",
                    "Scroll Dial",
                    "edit",
                    RingDialKind::BrushSize,
                    RemapAction::Plugin {
                        action: PhotoshopBrushUp,
                    },
                ),
                dial_item(
                    "Horiz Scroll",
                    "Scroll Dial",
                    "forward",
                    RingDialKind::HorizontalScroll,
                    RemapAction::System {
                        action: SysAction::NextTab,
                    },
                ),
            ],
        ),
        (
            "Browser",
            vec![
                plugin("New Tab", "Ctrl+T", "apps", BrowserNewTab, None),
                plugin("Reopen Tab", "Ctrl+Shift+T", "undo", BrowserReopenTab, None),
                plugin("Private", "Incognito", "lock", BrowserIncognito, None),
                plugin("Find", "Ctrl+F", "zoom", BrowserFind, None),
                plugin("DevTools", "F12", "settings", BrowserDevTools, None),
                plugin("Bookmark", "Ctrl+D", "save", BrowserBookmark, None),
                plugin("Reload", "Ctrl+R", "forward", BrowserReload, None),
                plugin("Reset Zoom", "Ctrl+0", "zoom", BrowserZoomReset, None),
                sys("Close Tab", "Ctrl+W", "off", SysAction::CloseTab),
            ],
        ),
        (
            "VS Code",
            vec![
                plugin(
                    "Commands",
                    "Ctrl+Shift+P",
                    "lightning",
                    VscodeCommandPalette,
                    Some([0x00, 0x7A, 0xCC]),
                ),
                plugin("Quick Open", "Ctrl+P", "folder", VscodeQuickOpen, None),
                plugin("Terminal", "Ctrl+`", "app", VscodeToggleTerminal, None),
                plugin("Format Doc", "Shift+Alt+F", "edit", VscodeFormatDoc, None),
                plugin("Find Files", "Ctrl+Shift+F", "zoom", VscodeFindInFiles, None),
                plugin("Sidebar", "Ctrl+B", "windows", VscodeToggleSidebar, None),
                plugin("Split View", "Ctrl+\\", "windows", VscodeSplitEditor, None),
                plugin("Comment", "Ctrl+/", "text", VscodeCommentLine, None),
                plugin("Definition", "F12", "forward", VscodeGoToDef, None),
            ],
        ),
        (
            "Photoshop",
            vec![
                plugin(
                    "Brush +",
                    "] Key",
                    "edit",
                    PhotoshopBrushUp,
                    Some([0x31, 0xA8, 0xFF]),
                ),
                plugin(
                    "Brush -",
                    "[ Key",
                    "edit",
                    PhotoshopBrushDown,
                    Some([0x31, 0xA8, 0xFF]),
                ),
                plugin("New Layer", "Ctrl+Shift+N", "apps", PhotoshopNewLayer, None),
                plugin("Merge Vis", "Ctrl+Alt+Shift+E", "save", PhotoshopMergeVisible, None),
                plugin("Fit Screen", "Ctrl+0", "zoom", PhotoshopZoomFit, None),
                plugin("Deselect", "Ctrl+D", "off", PhotoshopDeselect, None),
                plugin("Crop Tool", "C Key", "snip", PhotoshopCrop, None),
                plugin("Export", "Quick Export", "save", PhotoshopExport, None),
            ],
        ),
        (
            "Premiere",
            vec![
                plugin(
                    "Razor Cut",
                    "C Tool",
                    "snip",
                    PremiereRazor,
                    Some([0x99, 0x99, 0xFF]),
                ),
                plugin("Ripple Del", "Shift+Del", "off", PremiereRippleDelete, None),
                plugin("Add Marker", "M Key", "save", PremiereAddMarker, None),
                plugin("Frame -1", "Left", "previous", PremiereFrameBack, None),
                plugin("Frame +1", "Right", "next", PremiereFrameForward, None),
                media("Play/Pause", "Media", "play", MediaAction::PlayPause),
            ],
        ),
        (
            "Meetings",
            vec![
                plugin(
                    "Zoom Mute",
                    "Alt+A",
                    "mute",
                    ZoomToggleMute,
                    Some([0x2D, 0x8C, 0xFF]),
                ),
                plugin("Zoom Cam", "Alt+V", "windows", ZoomToggleVideo, None),
                plugin("Zoom Share", "Alt+S", "desktop", ZoomShareScreen, None),
                plugin("Raise Hand", "Alt+Y", "emoji", ZoomRaiseHand, None),
                plugin(
                    "Teams Mute",
                    "Ctrl+Shift+M",
                    "mute",
                    TeamsToggleMute,
                    Some([0x62, 0x64, 0xA7]),
                ),
                plugin("Teams Cam", "Ctrl+Shift+O", "windows", TeamsToggleVideo, None),
                plugin(
                    "Discord Mute",
                    "Ctrl+Shift+M",
                    "mute",
                    DiscordToggleMute,
                    Some([0x58, 0x65, 0xF2]),
                ),
                plugin("Deafen", "Ctrl+Shift+D", "mute", DiscordToggleDeafen, None),
            ],
        ),
        (
            "Office",
            vec![
                plugin(
                    "AutoSum",
                    "Excel Alt+=",
                    "apps",
                    ExcelAutoSum,
                    Some([0x10, 0x7C, 0x41]),
                ),
                plugin("Filter", "Excel Filter", "settings", ExcelFilterToggle, None),
                plugin("Insert Row", "Excel Row", "edit", ExcelInsertRow, None),
                plugin(
                    "Present",
                    "Slides F5",
                    "play",
                    PptStartSlideShow,
                    Some([0xD2, 0x47, 0x26]),
                ),
                plugin("Next Slide", "Right", "next", PptNextSlide, None),
                plugin("Prev Slide", "Left", "previous", PptPrevSlide, None),
            ],
        ),
        (
            "Spotify",
            vec![
                media("Play/Pause", "Media", "play", MediaAction::PlayPause),
                media("Next Track", "Media", "next", MediaAction::NextTrack),
                media("Prev Track", "Media", "previous", MediaAction::PrevTrack),
                plugin(
                    "Like Song",
                    "Alt+Shift+B",
                    "emoji",
                    SpotifyLike,
                    Some([0x1D, 0xB9, 0x54]),
                ),
                plugin("Shuffle", "Ctrl+S", "switch", SpotifyShuffle, None),
                plugin("Repeat", "Ctrl+R", "undo", SpotifyRepeat, None),
            ],
        ),
        (
            "Quick Tools",
            vec![
                plugin(
                    "Prompt",
                    "Prompt Builder",
                    "globe",
                    PromptBuilder,
                    Some([0x8B, 0x5C, 0xF6]),
                ),
                PluginPresetItem {
                    label: "Cycle DPI",
                    subtitle: "Next Stage",
                    icon: "speed",
                    action: RemapAction::Device {
                        action: DeviceControlAction::CycleDpi,
                    },
                    dial: None,
                    accent_rgb: None,
                },
                PluginPresetItem {
                    label: "SmartShift",
                    subtitle: "Ratchet/Free",
                    icon: "mouse",
                    action: RemapAction::Device {
                        action: DeviceControlAction::ToggleSmartShift,
                    },
                    dial: None,
                    accent_rgb: None,
                },
                PluginPresetItem {
                    label: "Host 1",
                    subtitle: "Easy-Switch",
                    icon: "switch",
                    action: RemapAction::SwitchHost { host_index: 0 },
                    dial: None,
                    accent_rgb: None,
                },
                PluginPresetItem {
                    label: "Host 2",
                    subtitle: "Easy-Switch",
                    icon: "switch",
                    action: RemapAction::SwitchHost { host_index: 1 },
                    dial: None,
                    accent_rgb: None,
                },
            ],
        ),
    ]
}

fn slice_from_item(item: &PluginPresetItem) -> ActionsRingSlice {
    ActionsRingSlice {
        label: item.label.to_owned(),
        subtitle: item.subtitle.to_owned(),
        icon: item.icon.to_owned(),
        accent_rgb: item.accent_rgb,
        dial: item.dial,
        custom_adjustment_id: None,
        action: item.action.clone(),
        folder_children: Vec::new(),
    }
}

fn leaf(
    label: &str,
    subtitle: &str,
    icon: &str,
    action: RemapAction,
    dial: Option<RingDialKind>,
    accent_rgb: Option<[u8; 3]>,
) -> ActionsRingSlice {
    ActionsRingSlice {
        label: label.to_owned(),
        subtitle: subtitle.to_owned(),
        icon: icon.to_owned(),
        accent_rgb,
        dial,
        custom_adjustment_id: None,
        action,
        folder_children: Vec::new(),
    }
}

fn folder(label: &str, icon: &str, children: Vec<ActionsRingSlice>) -> ActionsRingSlice {
    ActionsRingSlice {
        label: label.to_owned(),
        subtitle: format!("{} items", children.len()),
        icon: icon.to_owned(),
        accent_rgb: None,
        dial: None,
        custom_adjustment_id: None,
        action: RemapAction::Passthrough,
        folder_children: children,
    }
}

pub fn preset_to_slice(item: &PluginPresetItem) -> ActionsRingSlice {
    slice_from_item(item)
}

/// Curated 8-bubble Logi Options+ style Actions Ring presets (with nested folders & live dials).
pub fn app_ring_presets() -> Vec<(&'static str, &'static [&'static str], Vec<ActionsRingSlice>)> {
    use PluginAction::*;
    vec![
        (
            "Productivity (Global)",
            &[],
            vec![
                leaf(
                    "Volume",
                    "Scroll Dial",
                    "volume",
                    RemapAction::Media {
                        action: MediaAction::VolumeMute,
                    },
                    Some(RingDialKind::Volume),
                    Some([0x00, 0x47, 0xFF]),
                ),
                leaf(
                    "Screen Snip",
                    "Win+Shift+S",
                    "snip",
                    RemapAction::System {
                        action: SysAction::ScreenshotSnip,
                    },
                    None,
                    None,
                ),
                folder(
                    "Clipboard",
                    "copy",
                    vec![
                        leaf(
                            "Paste Plain",
                            "Unformatted",
                            "paste",
                            RemapAction::Clipboard {
                                action: ClipboardAction::PastePlainText,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Lowercase",
                            "Clipboard",
                            "text",
                            RemapAction::Clipboard {
                                action: ClipboardAction::Lowercase,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "UPPERCASE",
                            "Clipboard",
                            "text",
                            RemapAction::Clipboard {
                                action: ClipboardAction::Uppercase,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Toggle Case",
                            "Clipboard",
                            "text",
                            RemapAction::Clipboard {
                                action: ClipboardAction::ToggleCase,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "URL Encode",
                            "Clipboard",
                            "globe",
                            RemapAction::Clipboard {
                                action: ClipboardAction::UrlEncode,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "URL Decode",
                            "Clipboard",
                            "globe",
                            RemapAction::Clipboard {
                                action: ClipboardAction::UrlDecode,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Pretty JSON",
                            "Clipboard",
                            "edit",
                            RemapAction::Clipboard {
                                action: ClipboardAction::FormatJson,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Clear Clip",
                            "Clipboard",
                            "off",
                            RemapAction::Clipboard {
                                action: ClipboardAction::Clear,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "History",
                            "Win+V",
                            "copy",
                            RemapAction::System {
                                action: SysAction::ClipboardHistory,
                            },
                            None,
                            None,
                        ),
                    ],
                ),
                leaf(
                    "AI Assist",
                    "Prompt",
                    "globe",
                    RemapAction::AiAction {
                        action: AiPromptAction::OpenAssistant,
                    },
                    None,
                    Some([0x8B, 0x5C, 0xF6]),
                ),
                leaf(
                    "Mute Mic",
                    "Global Mic",
                    "mute",
                    RemapAction::ToggleMicMute,
                    None,
                    Some([0xEF, 0x44, 0x44]),
                ),
                folder(
                    "Widgets",
                    "speed",
                    vec![
                        leaf(
                            "Stopwatch",
                            "Start/Pause",
                            "speed",
                            RemapAction::Widget {
                                action: WidgetAction::StopwatchToggle,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Pomodoro",
                            "25m Timer",
                            "light",
                            RemapAction::Widget {
                                action: WidgetAction::TimerStart {
                                    seconds: 1500,
                                    label: "Pomodoro".to_owned(),
                                },
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Tap BPM",
                            "Tempo",
                            "play",
                            RemapAction::Widget {
                                action: WidgetAction::BpmTap,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Bell",
                            "Chime",
                            "volume",
                            RemapAction::Widget {
                                action: WidgetAction::Bell { tone: 0 },
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Insert Date",
                            "YYYY-MM-DD",
                            "light",
                            RemapAction::DateTime {
                                action: DateTimeAction::InsertDate,
                            },
                            None,
                            None,
                        ),
                        leaf(
                            "Moon Phase",
                            "Insert",
                            "light",
                            RemapAction::DateTime {
                                action: DateTimeAction::InsertMoonPhase,
                            },
                            None,
                            None,
                        ),
                    ],
                ),
                leaf(
                    "Dark Mode",
                    "Toggle Theme",
                    "light",
                    RemapAction::SystemControl {
                        action: SystemControlAction::ToggleDarkMode,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Play/Pause",
                    "Media",
                    "play",
                    RemapAction::Media {
                        action: MediaAction::PlayPause,
                    },
                    None,
                    None,
                ),
            ],
        ),
        (
            "Code Editors (VS Code / Cursor)",
            &["Code.exe", "Cursor.exe"],
            vec![
                leaf(
                    "Commands",
                    "Ctrl+Shift+P",
                    "lightning",
                    RemapAction::Plugin {
                        action: VscodeCommandPalette,
                    },
                    None,
                    Some([0x00, 0x7A, 0xCC]),
                ),
                leaf(
                    "Quick Open",
                    "Ctrl+P",
                    "folder",
                    RemapAction::Plugin {
                        action: VscodeQuickOpen,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Terminal",
                    "Ctrl+`",
                    "app",
                    RemapAction::Plugin {
                        action: VscodeToggleTerminal,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Format",
                    "Shift+Alt+F",
                    "edit",
                    RemapAction::Plugin {
                        action: VscodeFormatDoc,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Search All",
                    "Ctrl+Shift+F",
                    "zoom",
                    RemapAction::Plugin {
                        action: VscodeFindInFiles,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Comment",
                    "Ctrl+/",
                    "text",
                    RemapAction::Plugin {
                        action: VscodeCommentLine,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Sidebar",
                    "Ctrl+B",
                    "windows",
                    RemapAction::Plugin {
                        action: VscodeToggleSidebar,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Zoom Dial",
                    "Scroll Dial",
                    "zoom",
                    RemapAction::Plugin {
                        action: BrowserZoomReset,
                    },
                    Some(RingDialKind::Zoom),
                    Some([0x00, 0x47, 0xFF]),
                ),
            ],
        ),
        (
            "Web Browsers",
            &["msedge.exe", "chrome.exe", "firefox.exe", "brave.exe"],
            vec![
                leaf(
                    "New Tab",
                    "Ctrl+T",
                    "apps",
                    RemapAction::Plugin {
                        action: BrowserNewTab,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Reopen Tab",
                    "Ctrl+Shift+T",
                    "undo",
                    RemapAction::Plugin {
                        action: BrowserReopenTab,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Find",
                    "Ctrl+F",
                    "zoom",
                    RemapAction::Plugin {
                        action: BrowserFind,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Zoom Dial",
                    "Scroll Dial",
                    "zoom",
                    RemapAction::Plugin {
                        action: BrowserZoomReset,
                    },
                    Some(RingDialKind::Zoom),
                    Some([0x00, 0x47, 0xFF]),
                ),
                leaf(
                    "Close Tab",
                    "Ctrl+W",
                    "off",
                    RemapAction::System {
                        action: SysAction::CloseTab,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Bookmark",
                    "Ctrl+D",
                    "save",
                    RemapAction::Plugin {
                        action: BrowserBookmark,
                    },
                    None,
                    None,
                ),
                leaf(
                    "DevTools",
                    "F12",
                    "settings",
                    RemapAction::Plugin {
                        action: BrowserDevTools,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Private",
                    "Incognito",
                    "lock",
                    RemapAction::Plugin {
                        action: BrowserIncognito,
                    },
                    None,
                    None,
                ),
            ],
        ),
        (
            "Photoshop & Creative",
            &["Photoshop.exe", "Illustrator.exe"],
            vec![
                leaf(
                    "Brush Dial",
                    "Scroll Dial",
                    "edit",
                    RemapAction::Plugin {
                        action: PhotoshopBrushUp,
                    },
                    Some(RingDialKind::BrushSize),
                    Some([0x31, 0xA8, 0xFF]),
                ),
                leaf(
                    "Zoom Dial",
                    "Scroll Dial",
                    "zoom",
                    RemapAction::Plugin {
                        action: PhotoshopZoomFit,
                    },
                    Some(RingDialKind::Zoom),
                    Some([0x00, 0x47, 0xFF]),
                ),
                leaf(
                    "New Layer",
                    "Ctrl+Shift+N",
                    "apps",
                    RemapAction::Plugin {
                        action: PhotoshopNewLayer,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Crop",
                    "C Tool",
                    "snip",
                    RemapAction::Plugin {
                        action: PhotoshopCrop,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Undo",
                    "Ctrl+Z",
                    "undo",
                    RemapAction::System {
                        action: SysAction::Undo,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Redo",
                    "Ctrl+Y",
                    "redo",
                    RemapAction::System {
                        action: SysAction::Redo,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Deselect",
                    "Ctrl+D",
                    "off",
                    RemapAction::Plugin {
                        action: PhotoshopDeselect,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Export",
                    "Quick Export",
                    "save",
                    RemapAction::Plugin {
                        action: PhotoshopExport,
                    },
                    None,
                    None,
                ),
            ],
        ),
        (
            "Video Editing (Premiere / Resolve)",
            &["Adobe Premiere Pro.exe", "Resolve.exe"],
            vec![
                leaf(
                    "Timeline",
                    "Scrub Dial",
                    "play",
                    RemapAction::Media {
                        action: MediaAction::PlayPause,
                    },
                    Some(RingDialKind::TimelineScrub),
                    Some([0x99, 0x99, 0xFF]),
                ),
                leaf(
                    "Razor Cut",
                    "C Tool",
                    "snip",
                    RemapAction::Plugin {
                        action: PremiereRazor,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Ripple Del",
                    "Shift+Del",
                    "off",
                    RemapAction::Plugin {
                        action: PremiereRippleDelete,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Marker",
                    "M Key",
                    "save",
                    RemapAction::Plugin {
                        action: PremiereAddMarker,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Undo",
                    "Ctrl+Z",
                    "undo",
                    RemapAction::System {
                        action: SysAction::Undo,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Zoom Dial",
                    "Scroll Dial",
                    "zoom",
                    RemapAction::Plugin {
                        action: BrowserZoomReset,
                    },
                    Some(RingDialKind::Zoom),
                    Some([0x00, 0x47, 0xFF]),
                ),
                leaf(
                    "Volume",
                    "Scroll Dial",
                    "volume",
                    RemapAction::Media {
                        action: MediaAction::VolumeMute,
                    },
                    Some(RingDialKind::Volume),
                    None,
                ),
                leaf(
                    "Play/Pause",
                    "Media",
                    "play",
                    RemapAction::Media {
                        action: MediaAction::PlayPause,
                    },
                    None,
                    None,
                ),
            ],
        ),
        (
            "Meetings (Zoom / Teams / Discord)",
            &["Zoom.exe", "ms-teams.exe", "Discord.exe"],
            vec![
                leaf(
                    "Mute Mic",
                    "Global Mic",
                    "mute",
                    RemapAction::ToggleMicMute,
                    None,
                    Some([0xEF, 0x44, 0x44]),
                ),
                leaf(
                    "Zoom Cam",
                    "Alt+V",
                    "windows",
                    RemapAction::Plugin {
                        action: ZoomToggleVideo,
                    },
                    None,
                    Some([0x2D, 0x8C, 0xFF]),
                ),
                leaf(
                    "Share",
                    "Alt+S",
                    "desktop",
                    RemapAction::Plugin {
                        action: ZoomShareScreen,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Raise Hand",
                    "Alt+Y",
                    "emoji",
                    RemapAction::Plugin {
                        action: ZoomRaiseHand,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Teams Mute",
                    "Ctrl+Shift+M",
                    "mute",
                    RemapAction::Plugin {
                        action: TeamsToggleMute,
                    },
                    None,
                    Some([0x62, 0x64, 0xA7]),
                ),
                leaf(
                    "Deafen",
                    "Discord",
                    "mute",
                    RemapAction::Plugin {
                        action: DiscordToggleDeafen,
                    },
                    None,
                    Some([0x58, 0x65, 0xF2]),
                ),
                leaf(
                    "Volume",
                    "Scroll Dial",
                    "volume",
                    RemapAction::Media {
                        action: MediaAction::VolumeMute,
                    },
                    Some(RingDialKind::Volume),
                    Some([0x00, 0x47, 0xFF]),
                ),
                leaf(
                    "Screen Snip",
                    "Win+Shift+S",
                    "snip",
                    RemapAction::System {
                        action: SysAction::ScreenshotSnip,
                    },
                    None,
                    None,
                ),
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_catalog_is_exhaustive_and_searchable() {
        let cats = universal_categories();
        assert!(cats.len() >= 12);
        let total: usize = cats.iter().map(|(_, items)| items.len()).sum();
        assert!(total >= 140, "expected >= 140 universal actions, got {total}");

        assert!(!search_catalog("moon phase").is_empty());
        assert!(!search_catalog("url encode").is_empty());
        assert!(!search_catalog("night light").is_empty());
        assert!(!search_catalog("powershell").is_empty());
        assert!(!search_catalog("bpm").is_empty());
        assert!(!search_catalog("multi-toggle").is_empty());
        assert!(!search_catalog("easy-switch device 3").is_empty());
    }
}
