//! Chooses the action of a button, key, gesture direction, ring bubble or step.
//!
//! The list shows the shared catalog together with what the user has made. Typing searches all of
//! it at once. Actions with details are set up in [`super::editor`].

use windows::Win32::UI::Input::KeyboardAndMouse::{
    ToUnicode, VK_BACK, VK_CONTROL, VK_DOWN, VK_END, VK_F4, VK_HOME, VK_MENU, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_SHIFT, VK_UP,
};

use super::assignments::{gesture_parts, Binding, Turn};
use super::editor::{editor_title, has_editor, new_toggle_id, Part};
use super::haptics::WAVEFORMS;
use super::keycontrol::KeyBinding;
use super::*;
use crate::remap::{gesture_preset_action, smart_action_presets};
use crate::types::{
    AiPromptAction, ClickCount, GesturePreset, MouseButtonKind, PluginAction, SmartAction, SystemControlAction,
    WidgetAction, WindowsSettingPage,
};
use crate::ui::plugins_catalog::universal_categories;

/// Every action for a certain program, grouped by [`PluginAction::category`].
const PLUGINS: [PluginAction; 55] = {
    use PluginAction::*;
    [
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

const CONTROLS: [SystemControlAction; 34] = {
    use SystemControlAction::*;
    [
        BrightnessUp,
        BrightnessDown,
        BrightnessReset,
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
    ]
};

const AUTOMATION: &str = "Automation";
const DEVICE: &str = "Device Controls";
const PLUGIN: &str = "App Plugins & Dials";
const MOUSE_KEYBOARD: &str = "Mouse & Keyboard";
const SETTINGS: &str = "Windows Settings";

/// The categories of the shared catalog with their icons. The first line stands for all of them.
const CATEGORIES: [(&str, &str); 13] = [
    ("All actions", icon::APPS),
    (AUTOMATION, icon::LIGHTNING),
    ("Media & Audio", "\u{E767}"),
    ("Open & Launch", "\u{E8A7}"),
    (SETTINGS, icon::SETTINGS),
    ("System & Power", "\u{E7E8}"),
    ("Navigation", "\u{E7C4}"),
    ("Clipboard", "\u{E77F}"),
    ("Date, Time & Widgets", "\u{E823}"),
    (MOUSE_KEYBOARD, icon::KEYBOARD),
    ("AI Tools", "\u{E8BD}"),
    (DEVICE, icon::MOUSE),
    (PLUGIN, "\u{E74C}"),
];

fn category_of(action: &RemapAction) -> &'static str {
    use RemapAction::*;
    match action {
        SmartAction { .. }
        | MacroSequence { .. }
        | MultiAction { .. }
        | MultiToggle { .. }
        | DelayedAction { .. }
        | RunShell { .. }
        | HttpWebhook { .. }
        | CustomAdjustment { .. }
        | ShowToast { .. } => AUTOMATION,
        Media { .. } | ToggleMicMute | PlaySound { .. } => "Media & Audio",
        LaunchCommand { .. } | OpenUrl { .. } | OpenPath { .. } => "Open & Launch",
        WindowsSetting { .. } => SETTINGS,
        Clipboard { .. } => "Clipboard",
        DateTime { .. } | Widget { .. } => "Date, Time & Widgets",
        AiAction { .. } => "AI Tools",
        System { action } => match action {
            SysAction::Copy
            | SysAction::Paste
            | SysAction::Undo
            | SysAction::Redo
            | SysAction::EmojiPicker => MOUSE_KEYBOARD,
            SysAction::ClipboardHistory => "Clipboard",
            SysAction::ScreenshotSnip | SysAction::LockWorkstation => "System & Power",
            _ => "Navigation",
        },
        SystemControl { action } => match action {
            SystemControlAction::VolumeSet(_)
            | SystemControlAction::AppVolumeUp
            | SystemControlAction::AppVolumeDown
            | SystemControlAction::AppVolumeMute
            | SystemControlAction::SwitchAudioOutput => "Media & Audio",
            SystemControlAction::ActivateMenuBar
            | SystemControlAction::WindowAlwaysOnTop
            | SystemControlAction::WindowCenter
            | SystemControlAction::WindowClose
            | SystemControlAction::MoveWindowNextMonitor
            | SystemControlAction::MinimizeAllOthers => "Navigation",
            SystemControlAction::OpenRunDialog
            | SystemControlAction::OpenTaskManager
            | SystemControlAction::OpenTerminal
            | SystemControlAction::OpenDesktopFolder => "Open & Launch",
            SystemControlAction::SwitchKeyboardLayout => MOUSE_KEYBOARD,
            _ => "System & Power",
        },
        KeyChord { .. }
        | TextMacro { .. }
        | PasteUnicode { .. }
        | MouseClick { .. }
        | MouseScrollAction { .. }
        | MouseMove { .. } => MOUSE_KEYBOARD,
        Plugin { .. } | RingDial { .. } => PLUGIN,
        Device { .. }
        | SwitchHost { .. }
        | ToggleGameMode
        | HapticTest { .. }
        | SwitchKeyLayer { .. }
        | Gesture { .. }
        | GShiftHold
        | OpenActionsRing
        | DpiCycleUp
        | DpiCycleDown
        | DpiShiftHold => DEVICE,
        Passthrough | Disabled => CATEGORIES[0].0,
    }
}

/// Actions that have to be filled in before they are of any use.
fn needs_setup(action: &RemapAction) -> bool {
    use RemapAction::*;
    match action {
        MouseClick { .. } | MouseScrollAction { .. } | PasteUnicode { .. } => false,
        Widget { .. } | SystemControl { .. } | Device { .. } => false,
        AiAction { action } => {
            matches!(action, AiPromptAction::TranslateClipboard { .. })
                || assistant::missing(action).is_some()
        }
        action => has_editor(action),
    }
}

/// A line of the list.
#[derive(Clone)]
struct Entry {
    /// What a favorite is stored under.
    id: String,
    category: &'static str,
    label: String,
    sub: String,
    glyph: &'static str,
    action: RemapAction,
    /// Opens the editor instead of being assigned at once.
    setup: bool,
    /// Lowercase text that the search looks through.
    words: String,
}

impl Entry {
    fn new(config: &AppConfig, action: RemapAction, sub: &str) -> Self {
        let slice = ActionsRingSlice {
            action: action.clone(),
            ..Default::default()
        };
        let glyph = slice_glyph(&slice);
        let (label, category) = (action_label(config, &action), category_of(&action));
        Self {
            id: action_id(&action),
            words: search_text(&[&label, sub, category, extra_words(&action)]),
            setup: needs_setup(&action),
            sub: sub.to_owned(),
            category,
            label,
            glyph,
            action,
        }
    }

    /// An action that is always set up before use, under a name of its own.
    fn template(label: &str, sub: &str, action: RemapAction) -> Self {
        let mut entry = Self::new(&AppConfig::default(), action, sub);
        entry.id = format!("new.{}", label.to_lowercase().replace(' ', "_"));
        entry.words = search_text(&[&entry.words, label]);
        entry.label = label.to_owned();
        entry.setup = true;
        entry
    }
}

fn search_text(parts: &[&str]) -> String {
    parts.join(" ").to_lowercase()
}

/// Stable name of an action without details of its own, such as `plugin.action.vscodequickopen`.
fn action_id(action: &RemapAction) -> String {
    let text = format!("{action:?}").to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '-');
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(".")
}

/// Other words that people use for an action.
fn extra_words(action: &RemapAction) -> &'static str {
    use RemapAction::*;
    match action {
        KeyChord { .. } => "hotkey keystroke key combination keyboard shortcut",
        SmartAction { .. } => "macro smart action steps sequence",
        CustomAdjustment { .. } => "dial wheel custom adjustment",
        Device { .. } | DpiCycleUp | DpiCycleDown | DpiShiftHold => "dpi pointer speed sniper",
        HapticTest { .. } => "haptic vibrate waveform",
        SwitchHost { .. } => "easy-switch host computer",
        GShiftHold => "second layer gshift",
        OpenActionsRing => "radial menu overlay",
        RingDial { .. } => "dial scroll",
        AiAction { .. } => "assistant prompt chat selection screenshot chatgpt claude gemini grok \
                            perplexity ollama lm studio",
        SystemControl { action } => match action {
            SystemControlAction::Shutdown => "power off turn off",
            SystemControlAction::Restart => "reboot",
            SystemControlAction::SignOut => "log off logout",
            _ => "",
        },
        _ => "",
    }
}

/// What the shared catalog leaves out: variants of its actions and everything that is only useful
/// on a button or key.
fn more_entries(config: &AppConfig) -> Vec<Entry> {
    use RemapAction::*;
    let device = |action| Device { action };
    let click = |button| MouseClick {
        button,
        clicks: ClickCount::Single,
        x: None,
        y: None,
    };
    let mut entries = vec![
        Entry::template(
            "Keyboard Shortcut",
            "Any keys",
            KeyChord {
                modifiers: Vec::new(),
                key: String::new(),
            },
        ),
        Entry::template(
            "Another Settings Page",
            "ms-settings:",
            WindowsSetting {
                page: WindowsSettingPage::Custom(String::new()),
            },
        ),
        Entry::template(
            "Countdown Timer",
            "Any length",
            Widget {
                action: WidgetAction::TimerStart {
                    seconds: 600,
                    label: String::new(),
                },
            },
        ),
        Entry::template(
            "Set Brightness",
            "Exact level",
            SystemControl {
                action: SystemControlAction::BrightnessSet(50),
            },
        ),
        Entry::template(
            "Set Volume",
            "Exact level",
            SystemControl {
                action: SystemControlAction::VolumeSet(30),
            },
        ),
        Entry::template(
            "Set Pointer Speed",
            "Exact DPI",
            device(DeviceControlAction::SetDpi(1200)),
        ),
    ];
    let mut add = |sub: &str, actions: Vec<RemapAction>| {
        entries.extend(actions.into_iter().map(|a| Entry::new(config, a, sub)));
    };
    let windows = CONTROLS.map(|action| SystemControl { action });
    add("Windows", windows.into_iter().collect());
    let system = system_actions().into_iter();
    add("Windows", system.map(|action| System { action }).collect());
    let mouse = [
        click(MouseButtonKind::Back),
        click(MouseButtonKind::Forward),
        MouseScrollAction { dx: -3, dy: 0 },
        MouseScrollAction { dx: 3, dy: 0 },
    ];
    add("Mouse", mouse.into());
    let bells = [1, 2].map(|tone| WidgetAction::Bell { tone });
    add("Other sound", bells.map(|action| Widget { action }).into());
    let speeds = [400, 800, 1600, 3200].map(DeviceControlAction::SetDpi);
    add("Pointer speed", speeds.map(device).into());
    add("While held", vec![GShiftHold, DpiShiftHold]);
    let gesture = gesture_preset_action(GesturePreset::WindowManagement, 38);
    add("Press and move", gesture.into_iter().collect());
    add("Bubbles around the pointer", vec![OpenActionsRing]);
    add("KEYCONTROL", vec![SwitchKeyLayer { layer: 0 }]);
    let waveforms = WAVEFORMS.into_iter();
    add("Vibration", waveforms.map(|waveform| HapticTest { waveform }).collect());
    for plugin in PLUGINS {
        add(plugin.category(), vec![Plugin { action: plugin }]);
    }
    let dials = RingDialKind::all().iter();
    let steps = |&dial| [-1, 1].map(|step| RingDial { dial, step });
    add("One step of a dial", dials.flat_map(steps).collect());
    entries
}

/// Everything that can be chosen. What the user has made comes first in its category.
fn all_entries(config: &AppConfig) -> Vec<Entry> {
    let smart = |a: &SmartAction| RemapAction::SmartAction { id: a.id.clone() };
    let own = config.smart_actions.iter();
    let mut entries: Vec<_> = own.map(|a| Entry::new(config, smart(a), "Smart action")).collect();
    for adjustment in &config.custom_adjustments {
        let press = adjustment.press_action.is_some().then_some(0);
        for step in [1, -1].into_iter().chain(press) {
            let id = adjustment.id.clone();
            let action = RemapAction::CustomAdjustment { id, step };
            entries.push(Entry::new(config, action, "Adjustment"));
        }
    }
    for item in universal_categories().into_iter().flat_map(|(_, items)| items) {
        // Only a ring bubble can be turned, and an adjustment needs one that exists.
        let is_dial = item.dial.is_some();
        if is_dial || matches!(item.action, RemapAction::CustomAdjustment { .. }) {
            continue;
        }
        let icon = match action_icon_name(&item.action) {
            timer @ "timer" => timer,
            _ => item.icon,
        };
        let glyph = RING_ICONS.iter().find(|(name, _)| *name == icon);
        entries.push(Entry {
            words: search_text(&[
                &item.label,
                &item.subtitle,
                item.category,
                &item.keywords,
                extra_words(&item.action),
            ]),
            // Its prompt is only an example.
            setup: needs_setup(&item.action) || item.id == "ai.custom",
            id: item.id,
            category: item.category,
            label: item.label,
            sub: item.subtitle,
            glyph: glyph.map_or(icon::APPS, |(_, glyph)| glyph),
            action: item.action,
        });
    }
    for entry in more_entries(config) {
        if entry.setup || !entries.iter().any(|e| e.action == entry.action) {
            entries.push(entry);
        }
    }
    let presets = smart_action_presets().into_iter();
    let missing = presets.filter(|a| config.smart_action(&a.id).is_none());
    entries.extend(missing.map(|a| Entry::new(config, smart(&a), "Ready-made")));
    entries
}

/// The entries that contain every word of `query`, those with a matching name first.
fn search<'a>(entries: &[&'a Entry], query: &str) -> Vec<&'a Entry> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let hits = entries.iter().filter(|e| words.iter().all(|w| e.words.contains(w)));
    let mut hits: Vec<&Entry> = hits.copied().collect();
    hits.sort_by_key(|e| {
        let label = e.label.to_lowercase();
        let starts = |text: &str| text.split_whitespace().any(|t| t.starts_with(words[0]));
        if label.starts_with(&query) {
            0
        } else if label.contains(&query) {
            1
        } else if !words.is_empty() && starts(&label) {
            2
        } else {
            3
        }
    });
    hits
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
    /// A step of a smart action.
    Step(StepRef),
    /// One of the actions of a custom adjustment with this ID.
    Adjustment(String, Turn),
    /// An action inside the one that the picker before this one is setting up.
    Part(Part),
}

pub(super) struct Picker {
    target: Target,
    title: String,
    current: RemapAction,
    /// The picker that this one was opened from to choose a part of its action.
    parent: Option<Box<Picker>>,
    entries: Rc<Vec<Entry>>,
    /// Index into [`CATEGORIES`].
    category: usize,
    query: String,
    /// The first result was asked for with the Enter key.
    enter: bool,
    /// The action that is being set up. Nothing is stored until it is assigned.
    pub draft: Option<RemapAction>,
    /// The draft was started from the list, so going back leads there.
    from_list: bool,
}

/// How many pickers may be open on top of each other.
const MAX_DEPTH: usize = 4;

impl Picker {
    pub fn new(target: Target, title: &str, current: &RemapAction) -> Self {
        let category = category_of(current);
        Self {
            target,
            title: title.to_owned(),
            current: current.clone(),
            parent: None,
            entries: Rc::default(),
            category: CATEGORIES.iter().position(|(name, _)| *name == category).unwrap_or(0),
            query: String::new(),
            enter: false,
            draft: has_editor(current).then(|| current.clone()),
            from_list: false,
        }
    }

    #[cfg(test)]
    pub fn is_for(&self, part: Part) -> bool {
        self.target == Target::Part(part)
    }

    fn depth(&self) -> usize {
        1 + self.parent.as_ref().map_or(0, |parent| parent.depth())
    }

    /// The place outside of all pickers that the action is for in the end.
    fn root(&self) -> &Target {
        self.parent.as_ref().map_or(&self.target, |parent| parent.root())
    }

    /// Whether an action makes sense for the target.
    fn offers(&self, action: &RemapAction) -> bool {
        use RemapAction::*;
        let on_control = matches!(self.target, Target::Control(_) | Target::Key(_));
        match action {
            // These work only while a button is held.
            GShiftHold | DpiShiftHold | Passthrough => on_control,
            Gesture { .. } => matches!(self.target, Target::Control(_)),
            OpenActionsRing => !matches!(self.root(), Target::Bubble { .. }),
            // Neither of them may run itself.
            CustomAdjustment { .. } => !matches!(self.root(), Target::Adjustment(..)),
            SmartAction { id } => {
                !matches!(self.root(), Target::Step(step) if step.action == *id)
            }
            MultiAction { .. } | MultiToggle { .. } | DelayedAction { .. } => {
                self.depth() < MAX_DEPTH
            }
            _ => true,
        }
    }

    fn start_draft(&mut self, action: &RemapAction) {
        let mut draft = action.clone();
        if let RemapAction::MultiToggle { id, .. } = &mut draft {
            // Toggles with the same ID would share their state.
            *id = new_toggle_id();
        }
        self.draft = Some(draft);
        self.from_list = true;
    }

    /// Goes one step back. `None` means that the picker is done.
    fn back(mut self) -> Option<Self> {
        if self.from_list && self.draft.take().is_some() {
            self.from_list = false;
            return Some(self);
        }
        if !self.query.is_empty() {
            self.query.clear();
            return Some(self);
        }
        self.parent.map(|parent| *parent)
    }
}

/// The text that a key types with the keyboard layout in use.
fn typed_text(vk: u16, modifiers: &[KeyMod]) -> String {
    let mut state = [0u8; 256];
    for (modifier, key) in [
        (KeyMod::Shift, VK_SHIFT),
        (KeyMod::Ctrl, VK_CONTROL),
        (KeyMod::Alt, VK_MENU),
    ] {
        state[usize::from(key.0)] = u8::from(modifiers.contains(&modifier)) << 7;
    }
    let mut text = [0u16; 8];
    // Bit 2 keeps the call from changing the state of accent keys.
    let len = unsafe { ToUnicode(vk.into(), 0, Some(&state), &mut text, 1 << 2) };
    let text = String::from_utf16_lossy(&text[..usize::try_from(len).unwrap_or(0)]);
    text.chars().filter(|c| !c.is_control()).collect()
}

enum CellPress {
    Choose,
    Edit,
    Star,
}

impl Studio {
    /// Leaves an editor, a search or a picker inside another one, and then the picker itself.
    pub(super) fn picker_back(&mut self) {
        self.capture = None;
        self.scroll = 0.0;
        self.picker = self.picker.take().and_then(Picker::back);
    }

    /// Keys that nothing else waits for go to the search.
    pub(super) fn picker_key(&mut self, vk: u16, modifiers: &[KeyMod]) {
        let held = |m| modifiers.contains(&m);
        let shortcut = held(KeyMod::Win) || held(KeyMod::Ctrl) != held(KeyMod::Alt);
        let page = VIEW.height() * 0.8;
        let scroll = match VIRTUAL_KEY(vk) {
            VK_F4 if held(KeyMod::Alt) => return self.requests.push(Request::Close),
            VK_UP => 46.0,
            VK_DOWN => -46.0,
            VK_PRIOR => page,
            VK_NEXT => -page,
            VK_HOME => f32::MAX,
            VK_END => f32::MIN,
            _ => 0.0,
        };
        if scroll != 0.0 {
            self.scroll_by(scroll);
            return;
        }
        let Some(picker) = self.picker.as_mut().filter(|p| p.draft.is_none()) else {
            return;
        };
        match VIRTUAL_KEY(vk) {
            VK_RETURN => picker.enter = !picker.query.trim().is_empty(),
            VK_BACK if shortcut => picker.query.clear(),
            VK_BACK => drop(picker.query.pop()),
            _ if shortcut => {}
            _ => picker.query += &typed_text(vk, modifiers),
        }
        self.scroll = 0.0;
    }

    pub(super) fn picker_page(&mut self, ui: &mut Ui, at: At) -> f32 {
        // Taken out for the frame and put back unless an action was chosen.
        let mut picker = self.picker.take().unwrap();
        let (x, y, w) = at;
        let page = self.page;
        let back = RectF::xywh(x, y, 34.0, 30.0);
        if ui.icon_button(back, icon::BACK, Style::Normal) {
            self.picker = Some(picker);
            self.picker_back();
            return y;
        }
        let title = RectF::new(x + 46.0, y, x + w - 200.0, y + 30.0);
        let text = format!("Choose an action for {}", picker.title);
        ui.text(title, &text, F::Heading, COLOR_TEXT_PRIMARY, Left);

        let at = (x, y + 30.0 + GAP, w);
        let (bottom, chosen) = if picker.draft.is_some() {
            let other = RectF::xywh(x + w - 186.0, y, 186.0, 30.0);
            if ui.button(other, "Choose another action", Style::Normal) {
                (picker.draft, picker.from_list) = (None, false);
                self.capture = None;
                self.scroll = 0.0;
                self.picker = Some(picker);
                return y;
            }
            let (bottom, chosen, part) = self.draft_card(ui, &mut picker, at);
            if let Some(part) = part {
                self.scroll = 0.0;
                self.capture = None;
                let (title, current) = picker.part(part);
                let mut inner = Picker::new(Target::Part(part), &title, &current);
                inner.parent = Some(Box::new(picker));
                self.picker = Some(inner);
                return bottom;
            }
            (bottom, chosen)
        } else {
            self.action_list(ui, &mut picker, at)
        };
        match chosen {
            Some(action) => {
                self.capture = None;
                self.choose(picker, action);
            }
            None if self.page == page => self.picker = Some(picker),
            None => {}
        }
        bottom
    }

    /// Stores the action, or hands it to the picker that asked for it.
    fn choose(&mut self, picker: Picker, action: RemapAction) {
        match (picker.target, picker.parent) {
            (Target::Part(part), Some(mut parent)) => {
                parent.set_part(part, action);
                self.scroll = 0.0;
                self.picker = Some(*parent);
            }
            (target, _) => self.apply_choice(target, action),
        }
    }

    fn draft_card(
        &mut self,
        ui: &mut Ui,
        picker: &mut Picker,
        (x, y, w): At,
    ) -> (f32, Option<RemapAction>, Option<Part>) {
        let mut draft = picker.draft.take().unwrap();
        let mut card = ui.card(Id("draft", 0), x, y, w, editor_title(&draft));
        let (chosen, part) = self.action_editor(ui, &mut card, &mut draft);
        picker.draft = Some(draft);
        (ui.end_card(card), chosen, part)
    }

    fn action_list(
        &mut self,
        ui: &mut Ui,
        picker: &mut Picker,
        (x, y, w): At,
    ) -> (f32, Option<RemapAction>) {
        const LIST_W: f32 = 190.0;
        if picker.entries.is_empty() {
            picker.entries = Rc::new(all_entries(&self.data.config));
        }
        let mut chosen = None;
        // Next to the title, above the search.
        let line = y - 30.0 - GAP;
        let mut right = x + w;
        for (action, label, width) in [
            (RemapAction::Disabled, "Does nothing", 104.0),
            (RemapAction::Passthrough, "Built-in", 80.0),
        ] {
            if picker.offers(&action) {
                let area = RectF::xywh(right - width, line, width, 30.0);
                right = area.left - 8.0;
                if ui.pill(area, label, picker.current == action) {
                    chosen = Some(action);
                }
            }
        }

        let searching = !picker.query.trim().is_empty();
        search_box(ui, RectF::xywh(x, y, w, 36.0), &mut picker.query);
        let y = y + 36.0 + GAP;

        let mut list = ui.card(Id("picker-list", 0), x, y, LIST_W, "");
        for (i, (name, glyph)) in CATEGORIES.into_iter().enumerate() {
            let row = list.row(34.0);
            let row = RectF::new(row.left - 8.0, row.top, row.right + 8.0, row.bottom - 2.0);
            if ui.clicked(row) {
                picker.category = i;
                picker.query.clear();
                self.scroll = 0.0;
            }
            let active = !searching && picker.category == i;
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

        let entries = picker.entries.clone();
        let offered: Vec<_> = entries.iter().filter(|e| picker.offers(&e.action)).collect();
        let config = self.data.config.clone();
        let left = x + LIST_W + GAP;
        let title = match (searching, CATEGORIES[picker.category].0) {
            (true, _) => "Results",
            (false, name) => name,
        };
        let id = if searching { CATEGORIES.len() } else { picker.category };
        let mut card = ui.card(Id("picker", id), left, y, x + w - left, title);
        if searching {
            let found = search(&offered, &picker.query);
            if std::mem::take(&mut picker.enter) {
                match found.first() {
                    Some(first) if first.setup => picker.start_draft(&first.action),
                    first => chosen = first.map(|e| e.action.clone()),
                }
            }
            if found.is_empty() {
                ui.note(&mut card, "Nothing found. Try a shorter word.");
            }
            chosen = chosen.or(self.entry_grid(ui, &mut card, picker, &found));
        } else if picker.category == 0 {
            let starred = config.favorite_action_ids.iter();
            let starred = starred.filter_map(|id| offered.iter().find(|e| e.id == *id).copied());
            let starred: Vec<_> = starred.collect();
            if starred.is_empty() {
                ui.note(&mut card, "Click a star to keep an action here at the top.");
            } else {
                section(ui, &mut card, "Favorites");
                chosen = chosen.or(self.entry_grid(ui, &mut card, picker, &starred));
            }
            for (name, _) in &CATEGORIES[1..] {
                let members = offered.iter().filter(|e| e.category == *name).copied();
                let members: Vec<_> = members.collect();
                section(ui, &mut card, name);
                chosen = chosen.or(self.entry_grid(ui, &mut card, picker, &members));
            }
        } else {
            let name = CATEGORIES[picker.category].0;
            if name == AUTOMATION {
                chosen = chosen.or(self.new_item_row(ui, &mut card, picker));
            }
            let members = offered.iter().filter(|e| e.category == name).copied();
            let members: Vec<_> = members.collect();
            chosen = chosen.or(self.entry_grid(ui, &mut card, picker, &members));
        }
        (ui.end_card(card).max(list_bottom), chosen)
    }

    /// Buttons that make something new of the user's own.
    fn new_item_row(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        picker: &mut Picker,
    ) -> Option<RemapAction> {
        let row = card.row(40.0);
        let button = |i: f32| RectF::xywh(row.left + i * 154.0, row.top, 148.0, 30.0);
        let mut left = 0.0;
        // A new action is assigned at once and then filled on its own page.
        if picker.parent.is_none() && !matches!(picker.target, Target::Step(_)) {
            for (label, record) in [("Record a macro", true), ("New smart action", false)] {
                if ui.button(button(left), label, Style::Normal) {
                    let name = if record { "Macro" } else { "New action" };
                    let id = self.new_smart_action(name);
                    self.apply_choice(
                        picker.target.clone(),
                        RemapAction::SmartAction { id: id.clone() },
                    );
                    self.open(Page::Smart);
                    if record {
                        self.start_recording(&id, false);
                    }
                    return None;
                }
                left += 1.0;
            }
        }
        if !matches!(picker.root(), Target::Adjustment(..))
            && ui.button(button(left), "New adjustment", Style::Normal)
        {
            let adjustment = self.new_adjustment();
            // The list is otherwise made only once.
            let mut config = (*self.data.config).clone();
            config.custom_adjustments.push(adjustment);
            picker.entries = Rc::new(all_entries(&config));
        }
        None
    }

    /// Two columns of actions. Returns the one that was chosen.
    fn entry_grid(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        picker: &mut Picker,
        entries: &[&Entry],
    ) -> Option<RemapAction> {
        let mut chosen = None;
        let w = (card.w - 8.0) * 0.5;
        for pair in entries.chunks(2) {
            let row = card.row(48.0);
            if row.bottom < VIEW.top || row.top > VIEW.bottom {
                continue;
            }
            for (i, entry) in pair.iter().enumerate() {
                let cell = RectF::xywh(row.left + i as f32 * (w + 8.0), row.top, w, 42.0);
                let starred = self.data.config.favorite_action_ids.contains(&entry.id);
                let active = entry.action == picker.current;
                match entry_cell(ui, cell, entry, active, starred) {
                    Some(CellPress::Choose) if !entry.setup => chosen = Some(entry.action.clone()),
                    Some(CellPress::Choose | CellPress::Edit) => {
                        picker.start_draft(&entry.action);
                        self.scroll = 0.0;
                    }
                    Some(CellPress::Star) => {
                        let id = entry.id.clone();
                        self.edit(move |config| {
                            let favorites = &mut config.favorite_action_ids;
                            match favorites.iter().position(|f| *f == id) {
                                Some(i) => drop(favorites.remove(i)),
                                None => favorites.push(id),
                            }
                        });
                    }
                    None => {}
                }
            }
        }
        chosen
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
            Target::Step(step) => self.set_step_action(step, action),
            Target::Adjustment(id, turn) => self.set_adjustment_action(&id, turn, action),
            Target::Part(_) => {}
        }
    }
}

fn section(ui: &mut Ui, card: &mut Card, title: &str) {
    card.y += 4.0;
    let row = card.row(24.0);
    ui.text(row, title, F::Small, COLOR_ACCENT_TEXT, Left);
}

/// Shows what was typed. The keys arrive through [`Studio::picker_key`], so it is always active.
fn search_box(ui: &mut Ui, area: RectF, query: &mut String) {
    ui.cv.fill_rounded_rect(area, 10.0, COLOR_BG);
    ui.cv.stroke_rounded_rect(area, 10.0, 1.2, COLOR_ACCENT);
    let glyph = RectF::xywh(area.left + 6.0, area.top, 28.0, area.height());
    ui.icon(glyph, "\u{E721}", COLOR_ACCENT_TEXT);
    let clear = RectF::new(area.right - 34.0, area.top + 4.0, area.right - 6.0, area.bottom - 4.0);
    if !query.is_empty() && ui.icon_button(clear, icon::CLOSE, Style::Quiet) {
        query.clear();
    }
    let text = RectF::new(glyph.right + 4.0, area.top, clear.left - 4.0, area.bottom);
    if query.is_empty() {
        let hint = "Type to search every action, setting and widget";
        ui.text(text.inset(4.0, 0.0), hint, F::Body, COLOR_TEXT_TERTIARY, Left);
    } else {
        ui.text(text, query, F::Body, COLOR_TEXT_PRIMARY, Left);
    }
    let x = text.left + ui.text_width(query, F::Body) + 1.0;
    let (_, cy) = area.center();
    ui.cv
        .draw_line(x, cy - 8.0, x, cy + 8.0, 1.2, COLOR_ACCENT_TEXT);
}

fn entry_cell(
    ui: &mut Ui,
    cell: RectF,
    entry: &Entry,
    active: bool,
    starred: bool,
) -> Option<CellPress> {
    let tool = |i: f32| RectF::xywh(cell.right - 30.0 - i * 26.0, cell.top + 8.0, 26.0, 26.0);
    let editable = !entry.setup && has_editor(&entry.action);
    let tools = tool(f32::from(u8::from(editable))).left;
    let body = RectF {
        right: tools,
        ..cell
    };
    let mut press = ui.clicked(body).then_some(CellPress::Choose);
    let fill = if ui.hovered(cell) {
        COLOR_SURFACE_HOVER
    } else {
        COLOR_SURFACE_RAISED
    };
    ui.cv.fill_rounded_rect(cell, 9.0, fill);
    let border = if active { COLOR_ACCENT } else { COLOR_BORDER };
    ui.cv.stroke_rounded_rect(cell, 9.0, 1.2, border);
    let glyph = RectF::xywh(cell.left + 6.0, cell.top, 26.0, cell.height());
    ui.icon(glyph, entry.glyph, COLOR_ACCENT_TEXT);
    let name = RectF::new(cell.left + 38.0, cell.top + 3.0, tools, cell.top + 22.0);
    // The dots say that a click asks for more.
    let label = match (entry.category, entry.setup) {
        (_, true) => format!("{}\u{2026}", entry.label),
        (SETTINGS, _) => entry.label.replacen("Settings: ", "", 1),
        _ => entry.label.clone(),
    };
    ui.text(name, &label, F::Small, COLOR_TEXT_PRIMARY, Left);
    let sub = RectF::new(name.left, cell.top + 21.0, tools, cell.bottom - 3.0);
    ui.text(sub, &entry.sub, F::Small, COLOR_TEXT_TERTIARY, Left);
    let star = tool(0.0);
    if ui.clicked(star) {
        press = Some(CellPress::Star);
    }
    let (glyph, color) = match (starred, ui.hovered(star)) {
        (true, _) => ("\u{E735}", COLOR_WARNING),
        (false, true) => ("\u{E734}", COLOR_TEXT_PRIMARY),
        (false, false) => ("\u{E734}", COLOR_TEXT_TERTIARY),
    };
    ui.icon(star, glyph, color);
    if editable && ui.icon_button(tool(1.0), "\u{E70F}", Style::Quiet) {
        press = Some(CellPress::Edit);
    }
    press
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ClipboardAction, DateTimeAction};
    use crate::ui::plugins_catalog::universal_categories;

    fn picker(target: Target) -> Picker {
        Picker::new(target, "", &RemapAction::Passthrough)
    }

    #[test]
    fn everything_is_offered_once_in_a_known_category() {
        let mut config = AppConfig::default();
        config.custom_adjustments.push(Default::default());
        let entries = all_entries(&config);
        let shown: usize = CATEGORIES[1..]
            .iter()
            .map(|(name, _)| entries.iter().filter(|e| e.category == *name).count())
            .sum();
        assert_eq!(shown, entries.len(), "an entry is in no category");
        assert!(entries.len() > 250, "{}", entries.len());
        for (name, _) in universal_categories() {
            assert!(CATEGORIES.iter().any(|(known, _)| *known == name), "{name}");
        }
        for (i, entry) in entries.iter().enumerate() {
            let (id, label) = (&entry.id, &entry.label);
            assert!(!label.is_empty() && !entry.words.is_empty(), "{id}");
            assert!(entries[..i].iter().all(|e| e.id != *id), "{id} is there twice");
            // Categories may share an action, and so may two apps, such as playing music.
            let is_same = |e: &&Entry| {
                let comparable = entry.category != PLUGIN && !e.setup && !entry.setup;
                comparable && e.category == entry.category && e.action == entry.action
            };
            if let Some(same) = entries[..i].iter().find(is_same) {
                panic!("{label} is also there as {}", same.label);
            }
        }

        let has = |action: RemapAction| entries.iter().any(|e| e.action == action);
        for page in WindowsSettingPage::builtins() {
            assert!(has(RemapAction::WindowsSetting { page: page.clone() }), "{page:?}");
        }
        for action in ClipboardAction::all() {
            assert!(has(RemapAction::Clipboard { action: *action }), "{action:?}");
        }
        for action in DateTimeAction::all() {
            assert!(has(RemapAction::DateTime { action: *action }), "{action:?}");
        }
        for action in PLUGINS {
            assert!(has(RemapAction::Plugin { action }), "{action:?}");
        }
        for action in CONTROLS {
            assert!(has(RemapAction::SystemControl { action }), "{action:?}");
        }
    }

    #[test]
    fn every_action_that_needs_details_has_an_editor() {
        for entry in all_entries(&AppConfig::default()) {
            if entry.setup {
                assert!(has_editor(&entry.action), "{}", entry.label);
                assert_ne!(editor_title(&entry.action), "Action", "{}", entry.label);
            }
        }
    }

    #[test]
    fn the_search_finds_names_first_and_other_words_too() {
        let entries = all_entries(&AppConfig::default());
        let all: Vec<_> = entries.iter().collect();
        let found = |query: &str| {
            let hits = search(&all, query).into_iter();
            hits.map(|e| e.label.to_lowercase()).collect::<Vec<_>>()
        };
        assert!(found("  MUTE ")[0].contains("mute"));
        assert!(found("reboot").iter().any(|l| l.contains("restart")));
        assert!(found("hotkey")[0].contains("keyboard shortcut"));
        // Every word has to match, in any order.
        let hits = found("clipboard json");
        assert_eq!(hits, found("json clipboard"));
        assert!(!hits.is_empty() && hits.len() < found("clipboard").len());
        assert!(found("there is no such action").is_empty());
        assert_eq!(found("").len(), entries.len());
    }

    #[test]
    fn targets_get_only_what_they_can_run() {
        let step = StepRef {
            action: "a".into(),
            on_release: false,
            index: 0,
        };
        let key = picker(Target::Key(KeyBinding {
            device_id: String::new(),
            profile: None,
            layer: KeycontrolLayer::Base,
            usage: 0x04,
        }));
        let gesture = gesture_preset_action(GesturePreset::WindowManagement, 38).unwrap();
        assert!(key.offers(&RemapAction::GShiftHold) && !key.offers(&gesture));
        let bubble = picker(Target::Bubble {
            profile: None,
            slot: 0,
            child: None,
        });
        assert!(!bubble.offers(&RemapAction::OpenActionsRing));
        assert!(!bubble.offers(&RemapAction::GShiftHold));
        // Nothing may start itself, however deep it is.
        let mut inner = picker(Target::Part(Part::Step(0)));
        inner.parent = Some(Box::new(picker(Target::Step(step))));
        let smart = |id: &str| RemapAction::SmartAction { id: id.into() };
        assert!(!inner.offers(&smart("a")) && inner.offers(&smart("b")));
        let turn = picker(Target::Adjustment("x".into(), Turn::Press));
        let adjustment = RemapAction::CustomAdjustment {
            id: "y".into(),
            step: 1,
        };
        assert!(!turn.offers(&adjustment) && inner.offers(&adjustment));

        // Lists of actions do not go deeper than the engine follows them.
        let list = RemapAction::MultiAction {
            name: String::new(),
            steps: Vec::new(),
            delay_ms: 0,
        };
        let mut deep = bubble;
        for _ in 1..MAX_DEPTH {
            assert!(deep.offers(&list));
            let mut next = picker(Target::Part(Part::Step(0)));
            next.parent = Some(Box::new(deep));
            deep = next;
        }
        assert!(!deep.offers(&list) && deep.offers(&RemapAction::ToggleMicMute));
    }

    #[test]
    fn arguments_survive_being_edited_as_text() {
        let args = ["plain", "with space", ""].map(String::from);
        assert_eq!(split_args(&join_args(&args)), args);
        assert_eq!(split_args(r#"  a  "b c"d "#), ["a", "b cd"]);
    }
}
