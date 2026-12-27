//! Built-in application plugin actions and curated Actions Ring presets.

use crate::types::{
    ActionsRingSlice, DeviceControlAction, MediaAction, PluginAction, RemapAction, RingDialKind,
    SysAction,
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
                plugin("Mute Mic", "System Mic", "mute", ToggleMicMute, Some([0xEF, 0x44, 0x44])),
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
                    "H-Scroll",
                    "Pan Dial",
                    "switch",
                    RingDialKind::HorizontalScroll,
                    RemapAction::Passthrough,
                ),
            ],
        ),
        (
            "Browser",
            vec![
                plugin("New Tab", "Ctrl+T", "globe", BrowserNewTab, None),
                plugin("Reopen Tab", "Ctrl+Shift+T", "undo", BrowserReopenTab, None),
                sys("Close Tab", "Ctrl+W", "off", SysAction::CloseTab),
                sys("Next Tab", "Ctrl+Tab", "forward", SysAction::NextTab),
                sys("Prev Tab", "Ctrl+Shift+Tab", "back", SysAction::PrevTab),
                plugin("Private", "Incognito", "lock", BrowserIncognito, None),
                plugin("Find", "Ctrl+F", "zoom", BrowserFind, None),
                plugin("DevTools", "F12", "keyboard", BrowserDevTools, None),
                plugin("Bookmark", "Ctrl+D", "save", BrowserBookmark, None),
                plugin("Reload", "Ctrl+R", "switch", BrowserReload, None),
                plugin("Zoom 100%", "Ctrl+0", "zoom", BrowserZoomReset, None),
            ],
        ),
        (
            "VS Code",
            vec![
                plugin("Commands", "Ctrl+Shift+P", "lightning", VscodeCommandPalette, Some([0x00, 0x7A, 0xCC])),
                plugin("Quick Open", "Ctrl+P", "folder", VscodeQuickOpen, None),
                plugin("Terminal", "Ctrl+`", "keyboard", VscodeToggleTerminal, None),
                plugin("Format", "Shift+Alt+F", "text", VscodeFormatDoc, None),
                plugin("Find All", "Ctrl+Shift+F", "zoom", VscodeFindInFiles, None),
                plugin("Sidebar", "Ctrl+B", "windows", VscodeToggleSidebar, None),
                plugin("Split", "Ctrl+\\", "apps", VscodeSplitEditor, None),
                plugin("Comment", "Ctrl+/", "text", VscodeCommentLine, None),
                plugin("Go to Def", "F12", "forward", VscodeGoToDef, None),
            ],
        ),
        (
            "Photoshop",
            vec![
                plugin("Brush +", "]", "zoom", PhotoshopBrushUp, Some([0x31, 0xA8, 0xFF])),
                plugin("Brush -", "[", "zoom", PhotoshopBrushDown, None),
                plugin("New Layer", "Ctrl+Shift+N", "apps", PhotoshopNewLayer, None),
                plugin("Merge All", "Shift+Alt+E", "save", PhotoshopMergeVisible, None),
                plugin("Fit View", "Ctrl+0", "desktop", PhotoshopZoomFit, None),
                plugin("Deselect", "Ctrl+D", "off", PhotoshopDeselect, None),
                plugin("Crop", "C", "snip", PhotoshopCrop, None),
                plugin("Export", "Quick Export", "save", PhotoshopExport, None),
            ],
        ),
        (
            "Premiere",
            vec![
                plugin("Razor Cut", "C", "snip", PremiereRazor, Some([0x99, 0x99, 0xFF])),
                plugin("Ripple Del", "Shift+Del", "off", PremiereRippleDelete, None),
                plugin("Marker", "M", "lightning", PremiereAddMarker, None),
                plugin("Frame -1", "Left", "back", PremiereFrameBack, None),
                plugin("Frame +1", "Right", "forward", PremiereFrameForward, None),
                media("Play/Pause", "Transport", "play", MediaAction::PlayPause),
            ],
        ),
        (
            "Meetings",
            vec![
                plugin("Mute Mic", "Global Mic", "mute", ToggleMicMute, Some([0xEF, 0x44, 0x44])),
                plugin("Zoom Mute", "Alt+A", "mute", ZoomToggleMute, Some([0x2D, 0x8C, 0xFF])),
                plugin("Zoom Cam", "Alt+V", "app", ZoomToggleVideo, None),
                plugin("Share", "Alt+S", "desktop", ZoomShareScreen, None),
                plugin("Raise Hand", "Alt+Y", "emoji", ZoomRaiseHand, None),
                plugin("Teams Mute", "Ctrl+Shift+M", "mute", TeamsToggleMute, Some([0x62, 0x64, 0xA7])),
                plugin("Teams Cam", "Ctrl+Shift+O", "app", TeamsToggleVideo, None),
                plugin("Discord Mic", "Ctrl+Shift+M", "mute", DiscordToggleMute, Some([0x58, 0x65, 0xF2])),
                plugin("Deafen", "Ctrl+Shift+D", "volume", DiscordToggleDeafen, None),
            ],
        ),
        (
            "Office",
            vec![
                plugin("AutoSum", "Alt+=", "lightning", ExcelAutoSum, Some([0x21, 0x73, 0x46])),
                plugin("Filter", "Ctrl+Shift+L", "apps", ExcelFilterToggle, None),
                plugin("Insert Row", "Ctrl+Shift+=", "text", ExcelInsertRow, None),
                plugin("Present", "F5", "play", PptStartSlideShow, Some([0xD2, 0x47, 0x26])),
                plugin("Next Slide", "Right", "forward", PptNextSlide, None),
                plugin("Prev Slide", "Left", "back", PptPrevSlide, None),
            ],
        ),
        (
            "Media & Device",
            vec![
                media("Play/Pause", "Media", "play", MediaAction::PlayPause),
                media("Next Track", "Media", "next", MediaAction::NextTrack),
                media("Prev Track", "Media", "previous", MediaAction::PrevTrack),
                plugin("Like Song", "Spotify", "emoji", SpotifyLike, Some([0x1D, 0xB9, 0x54])),
                plugin("Shuffle", "Spotify", "switch", SpotifyShuffle, None),
                plugin("Prompt", "Quick Web", "globe", PromptBuilder, Some([0x00, 0x47, 0xFF])),
                PluginPresetItem {
                    label: "SmartShift",
                    subtitle: "Toggle Wheel",
                    icon: "mouse",
                    action: RemapAction::Device {
                        action: DeviceControlAction::ToggleSmartShift,
                    },
                    dial: None,
                    accent_rgb: None,
                },
                PluginPresetItem {
                    label: "DPI Stage",
                    subtitle: "Next DPI",
                    icon: "speed",
                    action: RemapAction::DpiCycleUp,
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
                    "Screen Snip",
                    "Win+Shift+S",
                    "snip",
                    RemapAction::System {
                        action: SysAction::ScreenshotSnip,
                    },
                    None,
                    None,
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
                    "Mute Mic",
                    "Global Mic",
                    "mute",
                    RemapAction::Plugin {
                        action: ToggleMicMute,
                    },
                    None,
                    Some([0xEF, 0x44, 0x44]),
                ),
                folder(
                    "Windows",
                    "windows",
                    vec![
                        leaf("Snap Left", "Win+Left", "back", RemapAction::System { action: SysAction::SnapWindowLeft }, None, None),
                        leaf("Snap Right", "Win+Right", "forward", RemapAction::System { action: SysAction::SnapWindowRight }, None, None),
                        leaf("Maximize", "Win+Up", "windows", RemapAction::System { action: SysAction::MaximizeWindow }, None, None),
                        leaf("Task View", "Win+Tab", "desktop", RemapAction::System { action: SysAction::TaskView }, None, None),
                        leaf("Desk Left", "Prev Desk", "back", RemapAction::System { action: SysAction::VirtualDesktopLeft }, None, None),
                        leaf("Desk Right", "Next Desk", "forward", RemapAction::System { action: SysAction::VirtualDesktopRight }, None, None),
                        leaf("Show Desk", "Win+D", "desktop", RemapAction::System { action: SysAction::ShowDesktop }, None, None),
                        leaf("New Desk", "Ctrl+Win+D", "apps", RemapAction::Plugin { action: NewVirtualDesktop }, None, None),
                        leaf("Lock PC", "Win+L", "lock", RemapAction::System { action: SysAction::LockWorkstation }, None, None),
                    ],
                ),
                leaf(
                    "Clipboard",
                    "Win+V",
                    "copy",
                    RemapAction::System {
                        action: SysAction::ClipboardHistory,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Emoji",
                    "Win+.",
                    "emoji",
                    RemapAction::System {
                        action: SysAction::EmojiPicker,
                    },
                    None,
                    None,
                ),
                leaf(
                    "Brightness",
                    "Scroll Dial",
                    "light",
                    RemapAction::RingDial {
                        dial: RingDialKind::Brightness,
                        step: 1,
                    },
                    Some(RingDialKind::Brightness),
                    Some([0x5B, 0x8C, 0xFF]),
                ),
                folder(
                    "Media & Calls",
                    "play",
                    vec![
                        leaf("Play/Pause", "Media", "play", RemapAction::Media { action: MediaAction::PlayPause }, None, None),
                        leaf("Next", "Track", "next", RemapAction::Media { action: MediaAction::NextTrack }, None, None),
                        leaf("Prev", "Track", "previous", RemapAction::Media { action: MediaAction::PrevTrack }, None, None),
                        leaf("Zoom Mute", "Alt+A", "mute", RemapAction::Plugin { action: ZoomToggleMute }, None, None),
                        leaf("Teams Mute", "Ctrl+Shift+M", "mute", RemapAction::Plugin { action: TeamsToggleMute }, None, None),
                        leaf("Discord Mic", "Ctrl+Shift+M", "mute", RemapAction::Plugin { action: DiscordToggleMute }, None, None),
                        leaf("SmartShift", "Wheel Mode", "mouse", RemapAction::Device { action: DeviceControlAction::ToggleSmartShift }, None, None),
                    ],
                ),
            ],
        ),
        (
            "Chrome / Browser",
            &["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"],
            vec![
                leaf("New Tab", "Ctrl+T", "globe", RemapAction::Plugin { action: BrowserNewTab }, None, None),
                leaf("Next Tab", "Ctrl+Tab", "forward", RemapAction::System { action: SysAction::NextTab }, None, None),
                leaf("Close Tab", "Ctrl+W", "off", RemapAction::System { action: SysAction::CloseTab }, None, Some([0xEF, 0x44, 0x44])),
                leaf("Reopen", "Ctrl+Shift+T", "undo", RemapAction::Plugin { action: BrowserReopenTab }, None, None),
                leaf("Zoom", "Scroll Dial", "zoom", RemapAction::Plugin { action: BrowserZoomReset }, Some(RingDialKind::Zoom), Some([0x00, 0x47, 0xFF])),
                leaf("Find", "Ctrl+F", "zoom", RemapAction::Plugin { action: BrowserFind }, None, None),
                leaf("Prev Tab", "Ctrl+Shift+Tab", "back", RemapAction::System { action: SysAction::PrevTab }, None, None),
                leaf("DevTools", "F12", "keyboard", RemapAction::Plugin { action: BrowserDevTools }, None, None),
            ],
        ),
        (
            "VS Code / IDE",
            &["code.exe", "cursor.exe", "windsurf.exe"],
            vec![
                leaf("Commands", "Ctrl+Shift+P", "lightning", RemapAction::Plugin { action: VscodeCommandPalette }, None, Some([0x00, 0x7A, 0xCC])),
                leaf("Quick Open", "Ctrl+P", "folder", RemapAction::Plugin { action: VscodeQuickOpen }, None, None),
                leaf("Terminal", "Ctrl+`", "keyboard", RemapAction::Plugin { action: VscodeToggleTerminal }, None, None),
                leaf("Format", "Shift+Alt+F", "text", RemapAction::Plugin { action: VscodeFormatDoc }, None, None),
                leaf("Find All", "Ctrl+Shift+F", "zoom", RemapAction::Plugin { action: VscodeFindInFiles }, None, None),
                leaf("Comment", "Ctrl+/", "text", RemapAction::Plugin { action: VscodeCommentLine }, None, None),
                leaf("Split", "Ctrl+\\", "apps", RemapAction::Plugin { action: VscodeSplitEditor }, None, None),
                leaf("Go to Def", "F12", "forward", RemapAction::Plugin { action: VscodeGoToDef }, None, None),
            ],
        ),
        (
            "Photoshop",
            &["photoshop.exe"],
            vec![
                leaf("Brush Size", "Scroll Dial", "zoom", RemapAction::Plugin { action: PhotoshopBrushUp }, Some(RingDialKind::BrushSize), Some([0x31, 0xA8, 0xFF])),
                leaf("New Layer", "Ctrl+Shift+N", "apps", RemapAction::Plugin { action: PhotoshopNewLayer }, None, None),
                leaf("Undo", "Ctrl+Z", "undo", RemapAction::System { action: SysAction::Undo }, None, None),
                leaf("Redo", "Ctrl+Shift+Z", "redo", RemapAction::System { action: SysAction::Redo }, None, None),
                leaf("Zoom", "Scroll Dial", "zoom", RemapAction::Plugin { action: PhotoshopZoomFit }, Some(RingDialKind::Zoom), Some([0x00, 0x47, 0xFF])),
                leaf("Deselect", "Ctrl+D", "off", RemapAction::Plugin { action: PhotoshopDeselect }, None, None),
                leaf("Crop", "C", "snip", RemapAction::Plugin { action: PhotoshopCrop }, None, None),
                leaf("Export", "Quick Export", "save", RemapAction::Plugin { action: PhotoshopExport }, None, None),
            ],
        ),
        (
            "Premiere Pro",
            &["adobe premiere pro.exe", "resolve.exe"],
            vec![
                leaf("Razor Cut", "C", "snip", RemapAction::Plugin { action: PremiereRazor }, None, Some([0x99, 0x99, 0xFF])),
                leaf("Timeline", "Scroll Scrub", "play", RemapAction::Media { action: MediaAction::PlayPause }, Some(RingDialKind::TimelineScrub), Some([0x00, 0x47, 0xFF])),
                leaf("Marker", "M", "lightning", RemapAction::Plugin { action: PremiereAddMarker }, None, None),
                leaf("Ripple Del", "Shift+Del", "off", RemapAction::Plugin { action: PremiereRippleDelete }, None, Some([0xEF, 0x44, 0x44])),
                leaf("Zoom", "Scroll Dial", "zoom", RemapAction::Plugin { action: BrowserZoomReset }, Some(RingDialKind::Zoom), None),
                leaf("Undo", "Ctrl+Z", "undo", RemapAction::System { action: SysAction::Undo }, None, None),
                leaf("Frame -1", "Left", "back", RemapAction::Plugin { action: PremiereFrameBack }, None, None),
                leaf("Frame +1", "Right", "forward", RemapAction::Plugin { action: PremiereFrameForward }, None, None),
            ],
        ),
        (
            "Meetings (Zoom / Teams / Discord)",
            &["zoom.exe", "ms-teams.exe", "teams.exe", "discord.exe"],
            vec![
                leaf("Mute Mic", "System Mic", "mute", RemapAction::Plugin { action: ToggleMicMute }, None, Some([0xEF, 0x44, 0x44])),
                leaf("Zoom Mute", "Alt+A", "mute", RemapAction::Plugin { action: ZoomToggleMute }, None, Some([0x2D, 0x8C, 0xFF])),
                leaf("Zoom Cam", "Alt+V", "app", RemapAction::Plugin { action: ZoomToggleVideo }, None, None),
                leaf("Share", "Alt+S", "desktop", RemapAction::Plugin { action: ZoomShareScreen }, None, None),
                leaf("Volume", "Scroll Dial", "volume", RemapAction::Media { action: MediaAction::VolumeMute }, Some(RingDialKind::Volume), Some([0x00, 0x47, 0xFF])),
                leaf("Teams Mute", "Ctrl+Shift+M", "mute", RemapAction::Plugin { action: TeamsToggleMute }, None, Some([0x62, 0x64, 0xA7])),
                leaf("Discord Mic", "Ctrl+Shift+M", "mute", RemapAction::Plugin { action: DiscordToggleMute }, None, Some([0x58, 0x65, 0xF2])),
                leaf("Raise Hand", "Alt+Y", "emoji", RemapAction::Plugin { action: ZoomRaiseHand }, None, None),
            ],
        ),
    ]
}
