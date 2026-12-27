//! Chooses the action of a button, key, gesture direction or ring bubble.

use super::assignments::{gesture_parts, Binding};
use super::haptics::WAVEFORMS;
use super::keycontrol::KeyBinding;
use super::*;
use crate::remap::{gesture_preset_action, parse_key_name, smart_action_presets};
use crate::types::{GesturePreset, PluginAction, SmartAction};

/// Every action for a certain program, grouped by [`PluginAction::category`].
const PLUGINS: [PluginAction; 56] = {
    use PluginAction::*;
    [
        ToggleMicMute,
        Dictation,
        Calculator,
        WindowsSettings,
        NewVirtualDesktop,
        CloseVirtualDesktop,
        FileExplorer,
        NotificationCenter,
        BrowserNewTab,
        BrowserReopenTab,
        BrowserIncognito,
        BrowserFind,
        BrowserDevTools,
        BrowserBookmark,
        BrowserReload,
        BrowserZoomReset,
        VscodeCommandPalette,
        VscodeQuickOpen,
        VscodeToggleTerminal,
        VscodeFormatDoc,
        VscodeFindInFiles,
        VscodeToggleSidebar,
        VscodeSplitEditor,
        VscodeCommentLine,
        VscodeGoToDef,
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
        ZoomToggleMute,
        ZoomToggleVideo,
        ZoomShareScreen,
        ZoomRaiseHand,
        TeamsToggleMute,
        TeamsToggleVideo,
        DiscordToggleMute,
        DiscordToggleDeafen,
        ExcelAutoSum,
        ExcelFilterToggle,
        ExcelInsertRow,
        PptStartSlideShow,
        PptNextSlide,
        PptPrevSlide,
        SpotifyLike,
        SpotifyShuffle,
        SpotifyRepeat,
        PromptBuilder,
    ]
};
const DIALS: &str = "Dials";

/// Names of the plugin groups in the order of [`PLUGINS`], with the dials at the end.
fn plugin_groups() -> Vec<&'static str> {
    let mut groups: Vec<_> = PLUGINS.iter().map(|p| p.category()).collect();
    groups.dedup();
    groups.push(DIALS);
    groups
}

fn plugin_group(action: &RemapAction) -> &'static str {
    match action {
        RemapAction::RingDial { .. } => DIALS,
        RemapAction::Plugin { action } => action.category(),
        _ => PLUGINS[0].category(),
    }
}

fn plugin_actions(group: &str) -> Vec<RemapAction> {
    if group == DIALS {
        let dials = RingDialKind::all().iter();
        let steps = |&dial| [-1, 1].map(|step| RemapAction::RingDial { dial, step });
        return dials.flat_map(steps).collect();
    }
    let members = PLUGINS.into_iter().filter(|p| p.category() == group);
    members.map(|action| RemapAction::Plugin { action }).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Target {
    Control(Binding),
    Key(KeyBinding),
    /// One of the five directions of a gesture.
    Gesture(Binding, usize),
    Bubble {
        profile: Option<usize>,
        slot: usize,
        child: Option<usize>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Shortcut,
    Smart,
    Mouse,
    Media,
    System,
    Plugins,
    Launch,
    Device,
    Off,
}

impl Category {
    const ALL: [(Self, &'static str, &'static str); 9] = [
        (Self::Shortcut, "Keyboard shortcut", icon::KEYBOARD),
        (Self::Smart, "Smart actions", icon::LIGHTNING),
        (Self::Mouse, "Pointer and layers", icon::MOUSE),
        (Self::Media, "Media", "\u{E768}"),
        (Self::System, "Windows", "\u{E7C4}"),
        (Self::Plugins, "Plugins", icon::APPS),
        (Self::Launch, "Open or type", "\u{E8A7}"),
        (Self::Device, "Device", icon::SETTINGS),
        (Self::Off, "Default or off", "\u{E711}"),
    ];

    fn of(action: &RemapAction) -> Self {
        use RemapAction::*;
        match action {
            KeyChord { .. } => Self::Shortcut,
            SmartAction { .. } | MacroSequence { .. } => Self::Smart,
            Media { .. } | ToggleMicMute => Self::Media,
            System { .. } => Self::System,
            LaunchCommand { .. } | OpenUrl { .. } | TextMacro { .. } => Self::Launch,
            Gesture { .. } | GShiftHold | OpenActionsRing | DpiCycleUp | DpiCycleDown
            | DpiShiftHold => Self::Mouse,
            Device { action } => match action {
                DeviceControlAction::CycleDpi
                | DeviceControlAction::SetDpi(_)
                | DeviceControlAction::ToggleSmartShift => Self::Mouse,
                _ => Self::Device,
            },
            SwitchHost { .. } | ToggleGameMode | HapticTest { .. } | SwitchKeyLayer { .. } => {
                Self::Device
            }
            Plugin { .. } | RingDial { .. } => Self::Plugins,
            Passthrough => Self::Shortcut,
            Disabled => Self::Off,
        }
    }
}

pub(super) struct Picker {
    target: Target,
    title: String,
    current: RemapAction,
    category: Category,
    /// Open group of the plugins.
    group: &'static str,
    pub chord: (Vec<KeyMod>, String),
    pub program: String,
    args: String,
    url: String,
    text: String,
}

impl Picker {
    pub fn new(target: Target, title: &str, current: &RemapAction) -> Self {
        let mut picker = Self {
            target,
            title: title.to_owned(),
            current: current.clone(),
            category: Category::of(current),
            group: plugin_group(current),
            chord: Default::default(),
            program: String::new(),
            args: String::new(),
            url: String::new(),
            text: String::new(),
        };
        match current {
            RemapAction::KeyChord { modifiers, key } => {
                picker.chord = (modifiers.clone(), key.clone());
            }
            RemapAction::LaunchCommand { program, args } => {
                picker.program = program.clone();
                picker.args = join_args(args);
            }
            RemapAction::OpenUrl { url } => picker.url = url.clone(),
            RemapAction::TextMacro { text } => picker.text = text.clone(),
            _ => {}
        }
        picker
    }
}

/// Quotes arguments with spaces so that [`split_args`] gives them back.
pub(super) fn join_args(args: &[String]) -> String {
    let quote = |arg: &String| {
        if arg.is_empty() || arg.contains(' ') {
            format!("\"{arg}\"")
        } else {
            arg.clone()
        }
    };
    args.iter().map(quote).collect::<Vec<_>>().join(" ")
}

pub(super) fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            ' ' if !quoted => args.extend(current.take()),
            c => current.get_or_insert_default().push(c),
        }
    }
    args.extend(current);
    args
}

pub(super) const MODIFIERS: [(KeyMod, &str); 4] = [
    (KeyMod::Ctrl, "Ctrl"),
    (KeyMod::Shift, "Shift"),
    (KeyMod::Alt, "Alt"),
    (KeyMod::Win, "Win"),
];

pub(super) const MEDIA: [MediaAction; 7] = [
    MediaAction::PlayPause,
    MediaAction::NextTrack,
    MediaAction::PrevTrack,
    MediaAction::Stop,
    MediaAction::VolumeUp,
    MediaAction::VolumeDown,
    MediaAction::VolumeMute,
];

pub(super) fn system_actions() -> Vec<SysAction> {
    let more = [
        SysAction::MaximizeWindow,
        SysAction::MinimizeWindow,
        SysAction::BrowserBack,
        SysAction::BrowserForward,
    ];
    SysAction::all().iter().copied().chain(more).collect()
}

impl Studio {
    pub(super) fn picker_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        const LIST_W: f32 = 190.0;
        // Taken out for the frame and put back unless an action was chosen.
        let mut picker = self.picker.take().unwrap();
        let page = self.page;
        let back = RectF::xywh(x, y, 34.0, 30.0);
        if ui.icon_button(back, icon::BACK, Style::Normal) {
            self.capture = None;
            return y;
        }
        let title = RectF::new(x + 46.0, y, x + w, y + 30.0);
        let text = format!("Choose an action for {}", picker.title);
        ui.text(title, &text, F::Heading, COLOR_TEXT_PRIMARY, Left);
        let y = y + 30.0 + GAP;

        let mut list = ui.card(Id("picker-list", 0), x, y, LIST_W, "");
        for (category, name, glyph) in Category::ALL {
            let row = list.row(36.0);
            let row = RectF::new(row.left - 8.0, row.top, row.right + 8.0, row.bottom - 2.0);
            if ui.clicked(row) {
                picker.category = category;
                self.capture = None;
            }
            let active = picker.category == category;
            if active {
                ui.cv.fill_rounded_rect(row, 9.0, COLOR_ACCENT_SOFT);
            } else if ui.hovered(row) {
                ui.cv.fill_rounded_rect(row, 9.0, COLOR_SURFACE_RAISED);
            }
            let color = if active {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_SECONDARY
            };
            let glyph_area = RectF::xywh(row.left + 4.0, row.top, 26.0, row.height());
            ui.icon(glyph_area, glyph, color);
            let text = RectF {
                left: row.left + 34.0,
                ..row
            };
            ui.text(text, name, F::Small, color, Left);
        }
        let list_bottom = ui.end_card(list);

        let index = Category::ALL
            .iter()
            .position(|(c, ..)| *c == picker.category)
            .unwrap();
        let title = Category::ALL[index].1;
        let left = x + LIST_W + GAP;
        let mut card = ui.card(Id("picker", index), left, y, x + w - left, title);
        let chosen = match picker.category {
            Category::Shortcut => self.shortcut_options(ui, &mut card, &mut picker),
            Category::Smart => self.smart_options(ui, &mut card, &mut picker),
            Category::Launch => self.launch_options(ui, &mut card, &mut picker),
            Category::Plugins => {
                let groups = plugin_groups();
                let options: Vec<_> = groups.iter().map(|g| (*g, *g == picker.group)).collect();
                if let Some(i) = ui.pills(&mut card, &options) {
                    picker.group = groups[i];
                }
                let actions = plugin_actions(picker.group);
                action_grid(ui, &mut card, &self.data.config, &actions, &picker.current)
            }
            category => {
                let actions = plain_actions(category, &picker.target);
                action_grid(ui, &mut card, &self.data.config, &actions, &picker.current)
            }
        };
        let bottom = ui.end_card(card).max(list_bottom);
        match chosen {
            Some(action) => {
                self.capture = None;
                self.apply_choice(picker.target, action);
            }
            None if self.page == page => self.picker = Some(picker),
            None => {}
        }
        bottom
    }

    pub(super) fn apply_choice(&mut self, target: Target, action: RemapAction) {
        match target {
            Target::Control(binding) => {
                self.edit(move |config| binding.store(config, Some(action)));
            }
            Target::Key(binding) => {
                self.edit(move |config| binding.store(config, Some(action)));
            }
            Target::Gesture(binding, direction) => self.edit(move |config| {
                let mut gesture = binding.effective(config);
                if let Some(parts) = gesture_parts(&mut gesture) {
                    *parts.into_iter().nth(direction).unwrap() = action;
                    binding.store(config, Some(gesture));
                }
            }),
            Target::Bubble {
                profile,
                slot,
                child,
            } => self.set_bubble_action(profile, slot, child, action),
        }
    }

    fn shortcut_options(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        picker: &mut Picker,
    ) -> Option<RemapAction> {
        let capturing = self.capture == Some(Capture::Picker);
        let area = card.row(64.0);
        let area = RectF {
            bottom: area.bottom - 8.0,
            ..area
        };
        if ui.clicked(area) {
            self.capture = (!capturing).then_some(Capture::Picker);
        }
        ui.cv.fill_rounded_rect(area, 11.0, COLOR_BG);
        let border = if capturing || ui.hovered(area) {
            COLOR_ACCENT
        } else {
            COLOR_BORDER
        };
        ui.cv.stroke_rounded_rect(area, 11.0, 1.2, border);
        let (text, color) = if capturing {
            ("Press the keys now".to_owned(), COLOR_ACCENT_TEXT)
        } else if picker.chord.1.is_empty() {
            ("Click here, then press a shortcut".to_owned(), COLOR_TEXT_TERTIARY)
        } else {
            (chord_text(&picker.chord.0, &picker.chord.1), COLOR_TEXT_PRIMARY)
        };
        ui.text(area, &text, F::Heading, color, Center);

        let options = MODIFIERS.map(|(m, name)| (name, picker.chord.0.contains(&m)));
        if let Some(i) = ui.pills(card, &options) {
            toggle_modifier(&mut picker.chord.0, MODIFIERS[i].0);
        }
        let key = picker.chord.1.clone();
        let hint = "A, F13, Tab, PageUp";
        if let Some(typed) = ui.field_row(card, Id("picker-key", 0), "Key", &key, hint) {
            match parse_key_name(&typed) {
                Some(key) => picker.chord.1 = key,
                None => self.notice(format!("There is no key called \"{}\"", typed.trim())),
            }
        }
        let note = "Windows handles shortcuts with the Windows key itself, so choose Win above \
                    and type the key instead of pressing them.";
        ui.note(card, note);
        let row = card.row(38.0);
        let assign = RectF::xywh(row.right - 120.0, row.top + 4.0, 120.0, 30.0);
        let ready = !picker.chord.1.is_empty();
        (ready && ui.button(assign, "Assign", Style::Primary)).then(|| RemapAction::KeyChord {
            modifiers: picker.chord.0.clone(),
            key: picker.chord.1.clone(),
        })
    }

    fn smart_options(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        picker: &mut Picker,
    ) -> Option<RemapAction> {
        let config = self.data.config.clone();
        let entry = |a: &SmartAction| RemapAction::SmartAction { id: a.id.clone() };
        let mut chosen = None;
        if !config.smart_actions.is_empty() {
            ui.note(card, "Your smart actions");
            let own: Vec<_> = config.smart_actions.iter().map(entry).collect();
            chosen = action_grid(ui, card, &config, &own, &picker.current);
        }
        ui.note(card, "Ready-made");
        let presets = smart_action_presets();
        let copied = |a: &&SmartAction| config.smart_action(&a.id).is_none();
        let ready: Vec<_> = presets.iter().filter(copied).map(entry).collect();
        chosen = chosen.or(action_grid(ui, card, &config, &ready, &picker.current));
        let row = card.row(40.0);
        let create = RectF::xywh(row.left, row.top + 6.0, 190.0, 30.0);
        if ui.button(create, "Create a smart action", Style::Normal) {
            self.open(Page::Smart);
        }
        chosen
    }

    fn launch_options(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        picker: &mut Picker,
    ) -> Option<RemapAction> {
        let mut chosen = None;
        let program = picker.program.clone();
        let hint = "notepad.exe or a full path";
        let id = Id("picker-program", 0);
        if let Some(typed) = ui.field_row(card, id, "Program", &program, hint) {
            picker.program = typed;
        }
        let args = picker.args.clone();
        let id = Id("picker-args", 0);
        if let Some(typed) = ui.field_row(card, id, "Arguments", &args, "Optional") {
            picker.args = typed;
        }
        let row = card.row(44.0);
        let assign = RectF::xywh(row.right - 120.0, row.top + 4.0, 120.0, 30.0);
        let browse = RectF::xywh(assign.left - 98.0, row.top + 4.0, 90.0, 30.0);
        if ui.button(browse, "Browse", Style::Normal) {
            self.pick_file(FileKind::OpenProgram, "", FilePurpose::PickerProgram);
        }
        let program = picker.program.trim();
        if !program.is_empty() && ui.button(assign, "Assign", Style::Primary) {
            chosen = Some(RemapAction::LaunchCommand {
                program: program.to_owned(),
                args: split_args(&picker.args),
            });
        }
        let url = picker.url.clone();
        let id = Id("picker-url", 0);
        if let Some(typed) = ui.field_row(card, id, "Web address", &url, "https://") {
            picker.url = typed.trim().to_owned();
        }
        if !picker.url.is_empty() && assign_row(ui, card) {
            chosen = Some(RemapAction::OpenUrl {
                url: picker.url.clone(),
            });
        }
        let text = picker.text.clone();
        let id = Id("picker-text", 0);
        if let Some(typed) = ui.field_row(card, id, "Text to type", &text, "") {
            picker.text = typed;
        }
        if !picker.text.is_empty() && assign_row(ui, card) {
            chosen = Some(RemapAction::TextMacro {
                text: picker.text.clone(),
            });
        }
        chosen
    }
}

fn assign_row(ui: &mut Ui, card: &mut Card) -> bool {
    let row = card.row(44.0);
    let assign = RectF::xywh(row.right - 120.0, row.top + 4.0, 120.0, 30.0);
    ui.button(assign, "Assign", Style::Primary)
}

/// Adds or removes a modifier and keeps them in the usual order.
pub(super) fn toggle_modifier(modifiers: &mut Vec<KeyMod>, modifier: KeyMod) {
    let had = modifiers.contains(&modifier);
    let wanted = |m: &KeyMod| if *m == modifier { !had } else { modifiers.contains(m) };
    let next = MODIFIERS.iter().map(|(m, _)| *m).filter(wanted).collect();
    *modifiers = next;
}

pub(super) fn chord_text(modifiers: &[KeyMod], key: &str) -> String {
    let action = RemapAction::KeyChord {
        modifiers: modifiers.to_vec(),
        key: key.to_owned(),
    };
    action.short_label()
}

/// Actions that need no further input.
fn plain_actions(category: Category, target: &Target) -> Vec<RemapAction> {
    use RemapAction::*;
    let device = |action| Device { action };
    let on_control = matches!(target, Target::Control(_) | Target::Key(_));
    match category {
        Category::Mouse => {
            let mut actions = vec![
                DpiCycleUp,
                DpiCycleDown,
                device(DeviceControlAction::CycleDpi),
                device(DeviceControlAction::ToggleSmartShift),
            ];
            actions.extend([400, 800, 1600, 3200].map(|d| device(DeviceControlAction::SetDpi(d))));
            if !matches!(target, Target::Bubble { .. }) {
                actions.push(OpenActionsRing);
            }
            if on_control {
                // These work only while a button is held.
                actions.extend([GShiftHold, DpiShiftHold]);
            }
            if matches!(target, Target::Control(_)) {
                actions.extend(gesture_preset_action(GesturePreset::WindowManagement, 38));
            }
            actions
        }
        Category::Media => {
            let media = MEDIA.map(|action| Media { action });
            media.into_iter().chain([ToggleMicMute]).collect()
        }
        Category::System => system_actions()
            .into_iter()
            .map(|action| System { action })
            .collect(),
        Category::Device => {
            let hosts = (0..3).map(|host_index| SwitchHost { host_index });
            let layers = [0, 1].map(|layer| SwitchKeyLayer { layer });
            let haptics = WAVEFORMS.into_iter();
            hosts
                .chain([
                    ToggleGameMode,
                    device(DeviceControlAction::CycleLightingEffect),
                ])
                .chain(layers)
                .chain(haptics.map(|waveform| HapticTest { waveform }))
                .collect()
        }
        _ if on_control => vec![Passthrough, Disabled],
        _ => vec![Disabled],
    }
}

/// Two columns of actions. Returns the one that was clicked.
fn action_grid(
    ui: &mut Ui,
    card: &mut Card,
    config: &AppConfig,
    actions: &[RemapAction],
    current: &RemapAction,
) -> Option<RemapAction> {
    let mut chosen = None;
    let w = (card.w - 8.0) * 0.5;
    for pair in actions.chunks(2) {
        let row = card.row(40.0);
        for (i, action) in pair.iter().enumerate() {
            let cell = RectF::xywh(row.left + i as f32 * (w + 8.0), row.top, w, 34.0);
            if ui.clicked(cell) {
                chosen = Some(action.clone());
            }
            let active = action == current;
            let fill = if ui.hovered(cell) {
                COLOR_SURFACE_HOVER
            } else {
                COLOR_SURFACE_RAISED
            };
            ui.cv.fill_rounded_rect(cell, 9.0, fill);
            let border = if active { COLOR_ACCENT } else { COLOR_BORDER };
            ui.cv.stroke_rounded_rect(cell, 9.0, 1.2, border);
            let slice = ActionsRingSlice {
                action: action.clone(),
                ..Default::default()
            };
            let glyph = RectF::xywh(cell.left + 6.0, cell.top, 24.0, 34.0);
            ui.icon(glyph, slice_glyph(&slice), COLOR_ACCENT_TEXT);
            let text = RectF::new(cell.left + 34.0, cell.top, cell.right - 6.0, cell.bottom);
            let label = action_label(config, action);
            ui.text(text, &label, F::Small, COLOR_TEXT_PRIMARY, Left);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::plugins_catalog::plugin_categories;

    #[test]
    fn plugins_are_complete_and_grouped() {
        let groups = plugin_groups();
        for (i, group) in groups.iter().enumerate() {
            // A group that is listed twice would mean that PLUGINS is not sorted by group.
            assert!(!groups[..i].contains(group), "{group}");
            for action in plugin_actions(group) {
                assert_eq!(plugin_group(&action), *group);
                assert_eq!(Category::of(&action), Category::Plugins);
            }
        }
        for (i, plugin) in PLUGINS.iter().enumerate() {
            assert!(!PLUGINS[..i].contains(plugin), "{plugin:?}");
        }
        for item in plugin_categories().into_iter().flat_map(|(_, items)| items) {
            if let RemapAction::Plugin { action } = item.action {
                assert!(PLUGINS.contains(&action), "{action:?}");
            }
        }
    }

    #[test]
    fn keys_get_no_gestures() {
        let binding = KeyBinding {
            device_id: String::new(),
            profile: None,
            layer: KeycontrolLayer::Base,
            usage: 0x04,
        };
        let actions = plain_actions(Category::Mouse, &Target::Key(binding));
        assert!(actions.contains(&RemapAction::GShiftHold));
        let is_gesture = |a: &RemapAction| matches!(a, RemapAction::Gesture { .. });
        assert!(!actions.iter().any(is_gesture));
    }
}
