//! Contents of the studio window. Nothing in here depends on a window handle except the macro
//! recorder, so every screen can be drawn in tests.

mod assignments;
mod assistant;
mod editor;
mod game_mode;
mod haptics;
mod keycontrol;
mod lighting;
mod onboard;
mod picker;
mod profiles;
mod ring;
mod sensitivity;
mod settings;
mod smart;

pub use ring::bubble_label;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;

use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

use super::canvas::TextAlign::{Center, Left, Right};
use super::system::FileKind;
use super::theme::*;
use super::widgets::{icon, Card, Id, Style, Ui, F, GAP};
use crate::config::{AppConfig, SavedDeviceSettings};
use crate::remap::{key_name, MacroRecorder};
use crate::types::{
    ActionsRingSlice, AiProvider, DeviceControlAction, DeviceSnapshot, HardwareCommand, KeyMod,
    KeycontrolLayer, LogicalTrigger, MediaAction, OnboardSlotProfile, PerKeyColors, ReceiverInfo,
    RemapAction, RingDialKind, SysAction,
};

pub const WIDTH: f32 = 980.0;
pub const HEIGHT: f32 = 680.0;
pub const HEADER_H: f32 = 54.0;
const RAIL_W: f32 = 218.0;
const MARGIN: f32 = 22.0;
const VIEW: RectF = RectF::new(RAIL_W, HEADER_H, WIDTH, HEIGHT);

/// Left edge, top and width of the space for a card or a page.
type At = (f32, f32, f32);

/// Two columns of cards. Each card goes into the shorter one.
struct Columns {
    x: f32,
    w: f32,
    y: [f32; 2],
}

impl Columns {
    fn new((x, y, w): At) -> Self {
        Self {
            x,
            w: (w - GAP) * 0.5,
            y: [y; 2],
        }
    }
    fn place(&mut self, draw: impl FnOnce(At) -> f32) {
        let column = usize::from(self.y[1] < self.y[0]);
        let x = self.x + column as f32 * (self.w + GAP);
        self.y[column] = draw((x, self.y[column], self.w));
    }
    fn bottom(&self) -> f32 {
        self.y[0].max(self.y[1])
    }
}

pub type Edit = Box<dyn FnOnce(&mut AppConfig)>;

/// What the window asks the rest of the program to do.
pub enum DeckEvent {
    /// Runs on the device without being remembered.
    Hardware(HardwareCommand),
    /// Runs on the device and is stored in its saved settings.
    SaveHardware(String, HardwareCommand),
    Edit(Edit),
    Run(RemapAction),
    PreviewRing(Vec<ActionsRingSlice>, String),
    ToggleStartWithWindows,
    OpenConfigFile,
    ReloadConfig,
    ImportConfig(PathBuf),
    ExportConfig(PathBuf),
    Notice(String),
    SaveAiApiKey(String),
    ClearAiApiKey,
    DetectLocalAiModels(AiProvider),
    Refresh,
    Quit,
}

/// What the contents ask their own window to do.
pub enum Request {
    Close,
    Minimize,
    PickFile(FileKind, String, FilePurpose),
}

#[derive(Debug, Clone, PartialEq)]
pub enum FilePurpose {
    ImportConfig,
    ExportConfig,
    ImportSlot,
    ExportSlot,
    /// Adds the program to an app profile, or to a new one.
    ProfileProgram(Option<usize>),
    /// A file, folder or program for the action that is being set up.
    PickerFile,
    StepProgram(StepRef),
    /// The program that starts the smart action with this ID.
    TriggerProgram(String),
}

/// A step of a saved smart action.
#[derive(Debug, Clone, PartialEq)]
pub struct StepRef {
    action: String,
    on_release: bool,
    index: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Capture {
    Picker,
    Step(StepRef),
    /// The shortcut that starts the smart action with this ID.
    Hotkey(String),
    OnboardButton(usize),
}

/// Copies of the application state, replaced after every change.
#[derive(Clone, Default)]
pub struct DeckData {
    pub snapshots: Rc<Vec<DeviceSnapshot>>,
    pub config: Rc<AppConfig>,
    pub receivers: Rc<Vec<ReceiverInfo>>,
    pub startup_registered: bool,
    pub foreground_exe: Option<String>,
    pub active_profile: Option<String>,
    pub banner: Option<String>,
    pub local_ai_models: Rc<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Sensitivity,
    Assignments,
    GameMode,
    Ring,
    Haptics,
    Onboard,
    Lighting,
    Smart,
    Profiles,
    Settings,
}

impl Page {
    /// Whether the page is about the selected device rather than the whole program.
    fn is_for_device(self) -> bool {
        !matches!(self, Self::Smart | Self::Profiles | Self::Settings)
    }
}

const HAPTICS_ICON: &str = "\u{E877}";
const GAME_ICON: &str = "\u{E7FC}";

/// A page with its name and icon.
type NavItem = (Page, &'static str, &'static str);

const GLOBAL_PAGES: [NavItem; 3] = [
    (Page::Smart, "Smart Actions", icon::LIGHTNING),
    (Page::Profiles, "App Profiles", icon::APPS),
    (Page::Settings, "Pairing, Flow & Settings", icon::SETTINGS),
];

/// The pages that make sense for a device, most important first.
fn device_pages(device: &DeviceSnapshot, ring_on_all_mice: bool) -> Vec<NavItem> {
    let onboard = device
        .supports_onboard_memory()
        .then_some((Page::Onboard, "Onboard Memory", icon::SAVE));
    let lighting = device
        .supports_lighting()
        .then_some((Page::Lighting, "LIGHTSYNC RGB", icon::COLOR));
    if device.is_keyboard() {
        let keys = (Page::Assignments, "KEYCONTROL & Keys", icon::KEYBOARD);
        let game = device
            .supports_game_mode()
            .then_some((Page::GameMode, "Game Mode", GAME_ICON));
        let pages = [Some(keys), game, lighting, onboard];
        return pages.into_iter().flatten().collect();
    }
    let (pointer, buttons) = match (device.is_mouse(), device.is_mx_series()) {
        (true, true) => ("Point & Scroll", "Buttons & Gestures"),
        (true, false) => ("Sensitivity (DPI)", "Assignments & G-Shift"),
        // Headsets and devices that do not say what they are.
        (false, _) => ("Device", "Assignments"),
    };
    let buttons = (device.is_mouse() || !device.controls.is_empty())
        .then_some((Page::Assignments, buttons, icon::MOUSE));
    let ring = device
        .supports_actions_ring(ring_on_all_mice)
        .then_some((Page::Ring, "Actions Ring", icon::RING));
    let haptics = device
        .supports_haptics()
        .then_some((Page::Haptics, "Haptics", HAPTICS_ICON));
    let pointer = Some((Page::Sensitivity, pointer, icon::SPEED));
    let pages = if device.is_mx_series() {
        [pointer, buttons, ring, haptics, lighting, onboard]
    } else {
        [pointer, buttons, onboard, lighting, haptics, ring]
    };
    pages.into_iter().flatten().collect()
}

/// Which set of bindings is being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Device,
    Global,
    Profile(usize),
}

pub struct Studio {
    pub data: DeckData,
    pub outbox: Vec<DeckEvent>,
    pub requests: Vec<Request>,
    /// Window that is told when a recording ends by itself.
    pub hwnd: isize,
    page: Page,
    device: Option<String>,
    scroll: f32,
    max_scroll: f32,
    capture: Option<Capture>,
    picker: Option<picker::Picker>,
    /// A menu was open at the end of the last frame.
    menu_open: bool,

    scope: Scope,
    gshift: bool,
    control: Option<LogicalTrigger>,
    /// Layer of the keyboard page, and the key selected there as a HID usage ID.
    layer: KeycontrolLayer,
    key: Option<u8>,
    key_tab: keycontrol::Tab,
    /// The smart action that clicks on keys assign.
    macro_id: Option<String>,
    /// Name for a preset or animation that is about to be saved.
    new_name: String,
    /// API key that was typed but not saved yet.
    ai_key: String,
    /// The local server that was asked for its models.
    models_of: Option<AiProvider>,

    /// Onboard slots with edits that are not written yet, by device and slot.
    drafts: BTreeMap<(String, u8), OnboardSlotProfile>,
    /// `None` follows the active slot.
    onboard_slot: Option<u8>,
    /// Devices whose onboard memory was already requested by this window.
    memory_requested: BTreeSet<String>,
    receivers_requested: bool,

    paint_rgb: [u8; 3],
    /// Keys being painted until the mouse button is released.
    paint_draft: Option<PerKeyColors>,
    /// Hue of the color editor, which gray colors do not carry.
    hue: f32,
    /// `None` follows the effect that the device shows.
    lighting_tab: Option<lighting::Tab>,
    /// Frame of the animation that is being painted.
    frame: usize,
    /// The color editor of the audio visualizer changes the second color.
    second_color: bool,
    smart_id: Option<String>,
    smart_release: bool,
    recorder: Option<(MacroRecorder, String, bool)>,

    ring_scope: Option<usize>,
    ring_slot: usize,
    ring_child: Option<usize>,
    profile: usize,
    /// Running programs as listed when the menu was opened.
    programs: Vec<String>,
}

impl Studio {
    pub fn new(data: DeckData) -> Self {
        let mut studio = Self {
            data,
            outbox: Vec::new(),
            requests: Vec::new(),
            hwnd: 0,
            page: Page::Sensitivity,
            device: None,
            scroll: 0.0,
            max_scroll: 0.0,
            capture: None,
            picker: None,
            menu_open: false,
            scope: Scope::Device,
            gshift: false,
            control: None,
            layer: KeycontrolLayer::Base,
            key: None,
            key_tab: keycontrol::Tab::Keys,
            macro_id: None,
            new_name: String::new(),
            ai_key: String::new(),
            models_of: None,
            drafts: BTreeMap::new(),
            onboard_slot: None,
            memory_requested: BTreeSet::new(),
            receivers_requested: false,
            paint_rgb: [0x00, 0x47, 0xFF],
            paint_draft: None,
            hue: 223.0,
            lighting_tab: None,
            frame: 0,
            second_color: false,
            smart_id: None,
            smart_release: false,
            recorder: None,
            ring_scope: None,
            ring_slot: 0,
            ring_child: None,
            profile: 0,
            programs: Vec::new(),
        };
        studio.leave_hidden_page();
        studio
    }

    // --- Requests ------------------------------------------------------------------------

    fn save(&mut self, device_id: &str, command: HardwareCommand) {
        // Shown until the device confirms, so that controls do not jump back for a moment.
        for device in Rc::make_mut(&mut self.data.snapshots) {
            device.expect(&command);
        }
        self.outbox
            .push(DeckEvent::SaveHardware(device_id.to_owned(), command));
    }

    fn edit(&mut self, change: impl FnOnce(&mut AppConfig) + 'static) {
        self.outbox.push(DeckEvent::Edit(Box::new(change)));
    }

    fn edit_device(
        &mut self,
        device_id: &str,
        change: impl FnOnce(&mut SavedDeviceSettings) + 'static,
    ) {
        let id = device_id.to_owned();
        self.edit(move |config| change(config.devices.entry(id).or_default()));
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.outbox.push(DeckEvent::Notice(text.into()));
    }

    fn pick_file(&mut self, kind: FileKind, suggested: &str, purpose: FilePurpose) {
        self.requests
            .push(Request::PickFile(kind, suggested.to_owned(), purpose));
    }

    pub fn file_picked(&mut self, purpose: FilePurpose, path: PathBuf) {
        let program = || {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        match purpose {
            FilePurpose::ImportConfig => self.outbox.push(DeckEvent::ImportConfig(path)),
            FilePurpose::ExportConfig => self.outbox.push(DeckEvent::ExportConfig(path)),
            FilePurpose::ImportSlot => self.import_slot(&path),
            FilePurpose::ExportSlot => self.export_slot(&path),
            FilePurpose::ProfileProgram(profile) => self.add_profile_program(profile, program()),
            FilePurpose::PickerFile => {
                if let Some(picker) = &mut self.picker {
                    picker.set_file(path);
                }
            }
            FilePurpose::StepProgram(step) => self.set_step_program(step, path),
            FilePurpose::TriggerProgram(id) => self.set_trigger_program(&id, program()),
        }
    }

    // --- State from the program ----------------------------------------------------------

    pub fn set_data(&mut self, data: DeckData) {
        self.data = data;
        let profiles = self.data.config.app_profiles.len();
        if matches!(self.scope, Scope::Profile(i) if i >= profiles) {
            self.scope = Scope::Device;
        }
        self.ring_scope = self.ring_scope.filter(|i| *i < profiles);
        self.profile = self.profile.min(profiles.saturating_sub(1));
        self.leave_hidden_page();
    }

    /// Pages of the selected device, followed by those for the whole program.
    fn visible_pages(&self) -> Vec<NavItem> {
        let ring_on_all_mice = self.data.config.general.actions_ring_all_mice;
        let device = self.data.snapshots.get(self.device_index());
        let mut pages = match device {
            Some(device) => device_pages(device, ring_on_all_mice),
            None => vec![(Page::Sensitivity, "Connect a device", icon::MOUSE)],
        };
        pages.extend(GLOBAL_PAGES);
        pages
    }

    fn shows(&self, page: Page) -> bool {
        self.visible_pages().iter().any(|(p, ..)| *p == page)
    }

    /// Goes to the first page when the open one does not exist for the selected device.
    fn leave_hidden_page(&mut self) {
        if !self.shows(self.page) {
            self.open(self.visible_pages()[0].0);
        }
    }

    fn select_device(&mut self, id: &str) {
        self.device = Some(id.to_owned());
        self.control = None;
        self.key = None;
        self.onboard_slot = None;
        self.lighting_tab = None;
        self.paint_draft = None;
        self.frame = 0;
        let page = if self.page.is_for_device() && self.shows(self.page) {
            self.page
        } else {
            self.visible_pages()[0].0
        };
        self.open(page);
    }

    /// The selected device if it has `page`, or else the first one that does.
    fn device_with(&self, page: Page) -> Option<String> {
        let ring_on_all_mice = self.data.config.general.actions_ring_all_mice;
        let has_page = |device: &&DeviceSnapshot| {
            let pages = device_pages(device, ring_on_all_mice);
            pages.iter().any(|(p, ..)| *p == page)
        };
        let devices = &self.data.snapshots;
        let selected = devices.get(self.device_index()).filter(has_page);
        let device = selected.or_else(|| devices.iter().find(has_page));
        device.map(|d| d.id.clone())
    }

    fn device_index(&self) -> usize {
        let wanted = self.device.as_deref();
        let mut devices = self.data.snapshots.iter();
        devices
            .position(|d| Some(d.id.as_str()) == wanted)
            .unwrap_or(0)
    }

    fn saved(&self, device_id: &str) -> SavedDeviceSettings {
        let saved = self.data.config.devices.get(device_id);
        saved.cloned().unwrap_or_default()
    }

    // --- Input ---------------------------------------------------------------------------

    pub fn scroll_by(&mut self, amount: f32) -> bool {
        let target = (self.scroll - amount).clamp(0.0, self.max_scroll);
        let moved = target != self.scroll;
        self.scroll = target;
        moved
    }

    fn open(&mut self, page: Page) {
        self.page = page;
        self.receivers_requested = false;
        self.picker = None;
        self.capture = None;
        self.new_name.clear();
        self.ai_key.clear();
        self.scroll = 0.0;
        self.stop_recording();
    }

    /// Goes back one step. Returns `false` when there is nothing left to leave.
    pub fn escape(&mut self) -> bool {
        if self.capture.take().is_some() {
            return true;
        }
        let open = self.picker.is_some();
        self.picker_back();
        open
    }

    /// Whether every key press belongs to [`Self::key_pressed`]: for a shortcut, or for the
    /// search among all actions.
    pub fn is_capturing(&self) -> bool {
        self.capture.is_some() || (self.picker.is_some() && !self.menu_open)
    }

    /// Hands a key press to whatever is waiting for it.
    pub fn key_pressed(&mut self, vk: u16, modifiers: Vec<KeyMod>) {
        if self.capture.is_none() {
            return self.picker_key(vk, &modifiers);
        }
        let Some(key) = key_name(VIRTUAL_KEY(vk)) else {
            return;
        };
        if matches!(
            key.as_str(),
            "Ctrl" | "Shift" | "Alt" | "Win" | "RCtrl" | "RShift" | "RAlt" | "RWin"
        ) {
            return;
        }
        match self.capture.take() {
            Some(Capture::Picker) => {
                let draft = self.picker.as_mut().and_then(|p| p.draft.as_mut());
                if let Some(draft @ RemapAction::KeyChord { .. }) = draft {
                    *draft = RemapAction::KeyChord { modifiers, key };
                }
            }
            Some(Capture::Step(step)) => self.set_step_keys(step, modifiers, key),
            Some(Capture::Hotkey(id)) => self.set_hotkey(&id, modifiers, key),
            Some(Capture::OnboardButton(index)) => self.set_onboard_key(index, modifiers, &key),
            None => {}
        }
    }

    // --- Drawing -------------------------------------------------------------------------

    /// Runs one frame. Returns whether it has to run again because the layout changed.
    pub fn frame(&mut self, ui: &mut Ui) -> bool {
        ui.glow = self.data.config.general.cursor_glow_effects;
        ui.begin();
        ui.cv.clear(COLOR_BG);
        self.rail(ui);
        self.header(ui);

        let view = RectF {
            bottom: HEIGHT - if self.data.banner.is_some() { 38.0 } else { 0.0 },
            ..VIEW
        };
        ui.set_clip(view);
        let (x, w) = (RAIL_W + MARGIN, WIDTH - RAIL_W - 2.0 * MARGIN);
        let top = view.top + 10.0 - self.scroll;
        let at = (x, top, w);
        let bottom = if self.picker.is_some() {
            self.picker_page(ui, at)
        } else {
            match self.page {
                Page::Sensitivity => self.sensitivity_page(ui, at),
                Page::Assignments => self.assignments_page(ui, at),
                Page::GameMode => self.game_mode_page(ui, at),
                Page::Ring => self.ring_page(ui, at),
                Page::Haptics => self.haptics_page(ui, at),
                Page::Onboard => self.onboard_page(ui, at),
                Page::Lighting => self.lighting_page(ui, at),
                Page::Smart => self.smart_page(ui, at),
                Page::Profiles => self.profiles_page(ui, at),
                Page::Settings => self.settings_page(ui, at),
            }
        };
        self.menu_open = ui.menu_open();
        ui.enabled = !self.menu_open;
        let content = bottom - top + 14.0;
        self.max_scroll = (content - view.height()).max(0.0);
        let clamped = self.scroll.min(self.max_scroll);
        let moved = clamped != self.scroll;
        self.scroll = clamped;
        if self.max_scroll > 1.0 {
            let thumb = (view.height() * view.height() / content).max(30.0);
            let y = view.top + (view.height() - thumb) * self.scroll / self.max_scroll;
            let bar = RectF::xywh(view.right - 7.0, y, 3.0, thumb);
            ui.cv.fill_rounded_rect(bar, 1.5, COLOR_TEXT_TERTIARY);
        }
        ui.set_clip(ui.window());
        self.banner(ui);
        ui.finish() || moved
    }

    fn header(&mut self, ui: &mut Ui) {
        let title = RectF::new(RAIL_W + MARGIN, 0.0, WIDTH - 130.0, HEADER_H);
        let pages = self.visible_pages();
        let name = pages.iter().find(|(p, ..)| *p == self.page);
        let name = name.map_or("", |(_, name, _)| *name);
        ui.text(title, name, F::Title, COLOR_TEXT_PRIMARY, Left);
        if self.page.is_for_device() {
            if let Some(device) = self.data.snapshots.get(self.device_index()) {
                let left = title.left + ui.text_width(name, F::Title) + 14.0;
                let version = device.firmware_version.as_deref().unwrap_or_default();
                let text = format!("{}   {version}", device.name);
                let area = RectF {
                    left,
                    top: 4.0,
                    ..title
                };
                ui.text(area, &text, F::Small, COLOR_TEXT_TERTIARY, Left);
            }
        }
        let button = |i: f32| RectF::xywh(WIDTH - 14.0 - i * 34.0, 12.0, 30.0, 30.0);
        if ui.icon_button(button(1.0), icon::CLOSE, Style::Quiet) {
            self.requests.push(Request::Close);
        }
        if ui.icon_button(button(2.0), "\u{E921}", Style::Quiet) {
            self.requests.push(Request::Minimize);
        }
        if ui.icon_button(button(3.0), icon::REFRESH, Style::Quiet) {
            self.memory_requested.clear();
            self.receivers_requested = false;
            self.outbox.push(DeckEvent::Refresh);
        }
    }

    fn banner(&mut self, ui: &mut Ui) {
        let Some(text) = self.data.banner.clone() else {
            return;
        };
        let bar = RectF::new(RAIL_W + 1.0, HEIGHT - 38.0, WIDTH, HEIGHT);
        ui.cv.fill_rounded_rect(bar, 0.0, COLOR_SURFACE_RAISED);
        ui.cv
            .fill_circle(bar.left + 24.0, bar.center().1, 3.5, COLOR_WARNING);
        let area = RectF {
            left: bar.left + 38.0,
            right: bar.right - 16.0,
            ..bar
        };
        ui.text(area, &text, F::Small, COLOR_TEXT_PRIMARY, Left);
    }

    fn rail(&mut self, ui: &mut Ui) {
        let rail = RectF::new(0.0, 0.0, RAIL_W, HEIGHT);
        ui.cv.fill_rounded_rect(rail, 0.0, COLOR_SURFACE);
        ui.cv
            .draw_line(RAIL_W, 0.0, RAIL_W, HEIGHT, 1.0, COLOR_BORDER);
        ui.cv.draw_feather_mark(RectF::xywh(18.0, 17.0, 20.0, 20.0));
        let brand = RectF::new(46.0, 0.0, RAIL_W - 10.0, HEADER_H);
        ui.text(brand, "LOGIFEATHER", F::Brand, COLOR_TEXT_PRIMARY, Left);

        let profile = self.data.active_profile.clone();
        let pill = RectF::xywh(14.0, 56.0, RAIL_W - 28.0, 28.0);
        ui.cv.fill_rounded_rect(pill, 10.0, COLOR_BG);
        ui.cv.stroke_rounded_rect(pill, 10.0, 1.0, COLOR_BORDER);
        let dot = if profile.is_some() {
            COLOR_SUCCESS
        } else {
            COLOR_ACCENT
        };
        ui.cv
            .fill_circle(pill.left + 14.0, pill.center().1, 3.5, dot);
        let label = profile.as_deref().unwrap_or("Global profile");
        let area = pill.inset(26.0, 0.0);
        ui.text(area, label, F::Small, COLOR_TEXT_SECONDARY, Left);

        const DEVICES_TOP: f32 = 98.0;
        const DEVICE_H: f32 = 52.0;
        let pages = self.visible_pages();
        let (device_pages, global_pages) = pages.split_at(pages.len() - GLOBAL_PAGES.len());
        // The pages for the whole program stay at the bottom, whatever is above them.
        let global_top = HEIGHT - 32.0 - nav_height(global_pages);
        let devices = self.data.snapshots.clone();
        let selected = self.device_index();
        let room = global_top - 16.0 - nav_height(device_pages) - DEVICES_TOP;
        let count = ((room / DEVICE_H) as usize).clamp(1, devices.len().max(1));
        // Keeps the selected device away from the ends, so that all of them can be reached.
        let first = selected
            .saturating_sub(count / 2)
            .min(devices.len().saturating_sub(count));
        let mut y = DEVICES_TOP;
        if devices.is_empty() {
            let text = "No Logitech device found. Connect one and choose refresh.";
            y += ui.paragraph(18.0, y, RAIL_W - 36.0, text, COLOR_TEXT_TERTIARY) + 10.0;
        }
        for (i, device) in devices.iter().enumerate().skip(first).take(count) {
            let row = RectF::xywh(10.0, y, RAIL_W - 20.0, 48.0);
            if ui.clicked(row) {
                self.select_device(&device.id);
            }
            device_row(ui, row, device, i == selected, self.low_battery());
            y += DEVICE_H;
        }
        self.nav_section(ui, y + 2.0, "DEVICE", device_pages);
        let line = global_top - 6.0;
        ui.cv
            .draw_line(18.0, line, RAIL_W - 18.0, line, 1.0, COLOR_BORDER);
        self.nav_section(ui, global_top, "GLOBAL", global_pages);

        let (private_mb, _) = current_memory_stats_mb();
        let memory = RectF::new(18.0, HEIGHT - 28.0, RAIL_W - 14.0, HEIGHT - 4.0);
        let text = format!("{private_mb:.1} MB");
        ui.text(memory, "Memory", F::Small, COLOR_TEXT_TERTIARY, Left);
        ui.text(memory, &text, F::Mono, COLOR_TEXT_TERTIARY, Right);
    }

    fn nav_section(&mut self, ui: &mut Ui, top: f32, title: &str, pages: &[NavItem]) {
        let heading = RectF::xywh(18.0, top, RAIL_W - 36.0, NAV_HEADING_H);
        ui.text(heading, title, F::Mono, COLOR_TEXT_TERTIARY, Left);
        let mut y = heading.bottom;
        for &(page, title, glyph) in pages {
            let row = RectF::xywh(10.0, y, RAIL_W - 20.0, NAV_ROW_H - 2.0);
            if ui.clicked(row) {
                self.open(page);
            }
            let active = self.page == page;
            if active {
                ui.cv.fill_rounded_rect(row, 9.0, COLOR_ACCENT_SOFT);
                let mark = RectF::xywh(row.left, row.top + 7.0, 3.0, 16.0);
                ui.cv.fill_rounded_rect(mark, 1.5, COLOR_ACCENT_TEXT);
            } else if ui.hovered(row) {
                ui.cv.fill_rounded_rect(row, 9.0, COLOR_SURFACE_RAISED);
            }
            let color = if active {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_SECONDARY
            };
            let glyph_area = RectF::xywh(row.left + 8.0, row.top, 24.0, row.height());
            ui.icon(glyph_area, glyph, color);
            let text = RectF::new(row.left + 38.0, row.top, row.right - 4.0, row.bottom);
            ui.text(text, title, F::Small, color, Left);
            y += NAV_ROW_H;
        }
    }

    fn low_battery(&self) -> u8 {
        self.data.config.general.low_battery_threshold
    }

    /// Explains why the controls of a page cannot be used. Returns where the page continues.
    fn device_notice(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let text = if let Some(conflict) = &device.sharing_conflict {
            conflict.clone()
        } else if !device.online {
            "This device is asleep or out of range. Move it or press a key, then refresh. \
             Until then its settings cannot be changed."
                .to_owned()
        } else {
            return y;
        };
        let mut card = ui.card(Id("notice", 0), x, y, w, "");
        ui.note_colored(&mut card, &text, COLOR_WARNING);
        let next = ui.end_card(card);
        ui.enabled &= device.online;
        next
    }

    fn empty_page(&mut self, ui: &mut Ui, (x, y, w): At, title: &str, text: &str) -> f32 {
        let mut card = ui.card(Id("empty", 0), x, y, w, title);
        ui.note(&mut card, text);
        ui.end_card(card)
    }

    fn no_device(&mut self, ui: &mut Ui, at: At) -> f32 {
        let text = "Connect a LIGHTSPEED, Logi Bolt, Unifying, USB or Bluetooth LE device. \
                    New devices for a receiver are added under Pairing, Flow & Settings.";
        self.empty_page(ui, at, "No device connected", text)
    }
}

const NAV_HEADING_H: f32 = 22.0;
const NAV_ROW_H: f32 = 32.0;

fn nav_height(pages: &[NavItem]) -> f32 {
    NAV_HEADING_H + NAV_ROW_H * pages.len() as f32
}

fn device_row(ui: &mut Ui, row: RectF, device: &DeviceSnapshot, selected: bool, low: u8) {
    if selected {
        ui.cv.fill_rounded_rect(row, 10.0, COLOR_SURFACE_RAISED);
        ui.cv.stroke_rounded_rect(row, 10.0, 1.2, COLOR_ACCENT);
    } else if ui.hovered(row) {
        ui.cv.fill_rounded_rect(row, 10.0, COLOR_SURFACE_RAISED);
    }
    let dot = if device.online {
        COLOR_SUCCESS
    } else {
        COLOR_WARNING
    };
    ui.cv.fill_circle(row.left + 12.0, row.top + 15.0, 3.5, dot);
    let name = RectF::new(row.left + 22.0, row.top + 5.0, row.right - 8.0, row.top + 25.0);
    ui.text(name, &device.name, F::Small, COLOR_TEXT_PRIMARY, Left);
    let line = RectF::new(row.left + 22.0, row.top + 25.0, row.right - 8.0, row.bottom - 5.0);
    let badge = device.transport.badge_label();
    ui.text(line, badge, F::Mono, COLOR_TEXT_TERTIARY, Left);
    let Some(battery) = &device.battery else {
        let text = if device.online {
            "Connected"
        } else {
            "Asleep"
        };
        ui.text(line, text, F::Mono, COLOR_TEXT_TERTIARY, Right);
        return;
    };
    let color = if battery.charging.is_charging() {
        COLOR_ACCENT_TEXT
    } else if battery.percentage <= low {
        COLOR_ERROR
    } else {
        COLOR_SUCCESS
    };
    let text = format!("{}%", battery.percentage);
    ui.text(line, &text, F::Mono, COLOR_TEXT_SECONDARY, Right);
    let (_, cy) = line.center();
    let meter = RectF::xywh(line.right - 62.0, cy - 3.5, 28.0, 7.0);
    ui.cv.fill_rounded_rect(meter, 2.5, COLOR_BORDER);
    let level = RectF {
        right: meter.left + meter.width() * f32::from(battery.percentage.min(100)) / 100.0,
        ..meter
    };
    ui.cv.fill_rounded_rect(level, 2.5, color);
}

/// Icons for ring bubbles: stored name and glyph.
pub(super) const RING_ICONS: &[(&str, &str)] = &[
    ("copy", "\u{E8C8}"),
    ("paste", "\u{E77F}"),
    ("undo", "\u{E7A7}"),
    ("redo", "\u{E7A6}"),
    ("snip", "\u{E7A8}"),
    ("windows", "\u{E7C4}"),
    ("desktop", "\u{E7F4}"),
    ("back", "\u{E72B}"),
    ("forward", "\u{E72A}"),
    ("play", "\u{E768}"),
    ("next", "\u{E893}"),
    ("previous", "\u{E892}"),
    ("volume", "\u{E767}"),
    ("mute", "\u{E74F}"),
    ("keyboard", icon::KEYBOARD),
    ("mouse", icon::MOUSE),
    ("speed", icon::SPEED),
    ("light", icon::COLOR),
    ("lightning", icon::LIGHTNING),
    ("app", "\u{E8A7}"),
    ("globe", "\u{E774}"),
    ("text", "\u{E8D2}"),
    ("lock", "\u{E72E}"),
    ("emoji", "\u{E76E}"),
    ("zoom", "\u{E71E}"),
    ("game", "\u{E7FC}"),
    ("switch", "\u{E8AB}"),
    ("ring", icon::RING),
    ("folder", icon::FOLDER),
    ("off", "\u{E711}"),
    ("apps", icon::APPS),
    ("settings", icon::SETTINGS),
    ("save", icon::SAVE),
    ("edit", "\u{E70F}"),
    ("timer", "\u{E916}"),
];

fn action_icon_name(action: &RemapAction) -> &'static str {
    use RemapAction::*;
    match action {
        Passthrough | GShiftHold | Gesture { .. } => "mouse",
        Disabled => "off",
        KeyChord { .. } => "keyboard",
        TextMacro { .. } => "text",
        Media { action } => match action {
            MediaAction::PlayPause | MediaAction::Stop => "play",
            MediaAction::NextTrack => "next",
            MediaAction::PrevTrack => "previous",
            MediaAction::VolumeMute => "mute",
            MediaAction::VolumeUp | MediaAction::VolumeDown => "volume",
        },
        System { action } => match action {
            SysAction::Copy | SysAction::ClipboardHistory => "copy",
            SysAction::Paste => "paste",
            SysAction::Undo => "undo",
            SysAction::Redo => "redo",
            SysAction::ScreenshotSnip => "snip",
            SysAction::TaskView | SysAction::SnapWindowLeft | SysAction::SnapWindowRight => {
                "windows"
            }
            SysAction::MaximizeWindow | SysAction::MinimizeWindow => "windows",
            SysAction::ShowDesktop => "desktop",
            SysAction::VirtualDesktopLeft | SysAction::BrowserBack | SysAction::PrevTab => "back",
            SysAction::VirtualDesktopRight | SysAction::BrowserForward | SysAction::NextTab => {
                "forward"
            }
            SysAction::CloseTab => "off",
            SysAction::EmojiPicker => "emoji",
            SysAction::LockWorkstation => "lock",
            SysAction::ZoomIn | SysAction::ZoomOut => "zoom",
        },
        Device { action } => match action {
            DeviceControlAction::CycleDpi | DeviceControlAction::SetDpi(_) => "speed",
            DeviceControlAction::ToggleSmartShift | DeviceControlAction::PlayHaptic(_) => "mouse",
            DeviceControlAction::SwitchHost(_) => "switch",
            DeviceControlAction::CycleLightingEffect => "light",
        },
        DpiCycleUp | DpiCycleDown | DpiShiftHold => "speed",
        OpenActionsRing => "ring",
        LaunchCommand { .. } => "app",
        MacroSequence { .. } | SmartAction { .. } => "lightning",
        OpenUrl { .. } => "globe",
        SwitchHost { .. } => "switch",
        ToggleGameMode => "game",
        HapticTest { .. } => "mouse",
        ToggleMicMute => "mute",
        SwitchKeyLayer { .. } => "keyboard",
        RingDial { dial, .. } => match dial {
            RingDialKind::Volume => "volume",
            RingDialKind::Brightness => "light",
            RingDialKind::Zoom => "zoom",
            RingDialKind::TimelineScrub => "play",
            RingDialKind::BrushSize => "edit",
            RingDialKind::HorizontalScroll => "forward",
        },
        Plugin { action } => match action.category() {
            "Windows" => "windows",
            "Browser" | "Quick Tools" => "globe",
            "VS Code" => "text",
            "Photoshop" => "edit",
            "Premiere" | "Spotify" => "play",
            _ => "apps",
        },
        Clipboard { .. } => "copy",
        DateTime { .. } | Widget { .. } | DelayedAction { .. } => "timer",
        WindowsSetting { .. } => "settings",
        SystemControl { .. } => "windows",
        OpenPath { .. } => "folder",
        PlaySound { .. } => "volume",
        MouseClick { .. } | MouseScrollAction { .. } | MouseMove { .. } => "mouse",
        PasteUnicode { .. } => "text",
        RunShell { .. } | MultiAction { .. } | MultiToggle { .. } => "lightning",
        HttpWebhook { .. } | AiAction { .. } => "globe",
        CustomAdjustment { .. } => "speed",
        ShowToast { .. } => "apps",
    }
}

/// Name of one step of a dial, which has a direction unlike the dial itself.
fn dial_step_label(dial: RingDialKind, step: i8) -> &'static str {
    use RingDialKind::*;
    match (dial, step < 0) {
        (Volume, false) => "Volume Up",
        (Volume, true) => "Volume Down",
        (Brightness, false) => "Brightness Up",
        (Brightness, true) => "Brightness Down",
        (Zoom, false) => "Zoom In",
        (Zoom, true) => "Zoom Out",
        (TimelineScrub, false) => "Timeline Forward",
        (TimelineScrub, true) => "Timeline Back",
        (BrushSize, false) => "Larger Brush",
        (BrushSize, true) => "Smaller Brush",
        (HorizontalScroll, false) => "Scroll Right",
        (HorizontalScroll, true) => "Scroll Left",
    }
}

pub fn slice_glyph(slice: &ActionsRingSlice) -> &'static str {
    let name = match slice.icon.as_str() {
        "" if slice.is_folder() => "folder",
        "" => action_icon_name(&slice.action),
        chosen => chosen,
    };
    let known = RING_ICONS.iter().find(|(tag, _)| *tag == name);
    known.map_or(icon::LIGHTNING, |(_, glyph)| glyph)
}

/// Label of an action, with smart actions shown by name.
fn action_label(config: &AppConfig, action: &RemapAction) -> String {
    let id = match action {
        RemapAction::SmartAction { id } => id,
        RemapAction::Passthrough => return "Built-in function".to_owned(),
        RemapAction::Disabled => return "Does nothing".to_owned(),
        RemapAction::RingDial { dial, step } => return dial_step_label(*dial, *step).to_owned(),
        RemapAction::CustomAdjustment { id, step } => {
            let turn = ["counterclockwise", "press", "clockwise"][(step.signum() + 1) as usize];
            return format!("{}: {turn}", adjustment_name(config, id));
        }
        other => return other.short_label(),
    };
    let presets = crate::remap::smart_action_presets();
    let known = config.smart_action(id);
    known
        .or_else(|| presets.iter().find(|a| a.id == *id))
        .map_or_else(|| "Missing smart action".to_owned(), |a| a.name.clone())
}

fn adjustment_name<'a>(config: &'a AppConfig, id: &str) -> &'a str {
    let known = config.custom_adjustments.iter().find(|a| a.id == id);
    known.map_or("Missing adjustment", |a| &a.name)
}

/// Label without the shortcut in brackets.
fn short_title(config: &AppConfig, action: &RemapAction) -> String {
    let label = action_label(config, action);
    match label.split_once(" (") {
        Some((title, _)) => title.to_owned(),
        None => label,
    }
}

#[cfg(test)]
mod tests;
