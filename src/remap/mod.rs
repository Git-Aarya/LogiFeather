mod actions_v4;
mod audio;
mod brightness;
mod clipboard;
mod datetime;
mod executor;
mod foreground;
pub(crate) use foreground::fullscreen;
mod hook;
mod presets;
mod recorder;
mod smart;
pub mod web;
mod widgets;

pub(crate) use executor::{key_name, parse_key_name};
pub use presets::{gesture_preset_action, smart_action_presets};
pub use recorder::MacroRecorder;

pub(crate) fn copy_text(text: &str) -> bool {
    clipboard::write(text).is_some()
}
pub(crate) fn press_paste() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_V};
    executor::send(&executor::chord_inputs(&[VK_CONTROL, VK_V]));
}

use crate::{
    catalog::cid_to_logical_trigger,
    config::{trigger_to_key, AppConfig, AppProfileRule},
    types::{
        DeviceKind, DeviceSnapshot, HapticEvent, HardwareCommand, KeyMod, KeycontrolLayer,
        LightingState, LogicalTrigger, RemapAction, SmartAction, SmartActionTrigger,
        ThumbwheelMode, ThumbwheelState,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::Duration,
};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

pub const SYNTHETIC_EXTRA_INFO: usize = 0x4C46_5448;

const WHEEL_NOTCH: i32 = 120;
const MAX_WHEEL_STEPS: i32 = 10;

#[derive(Debug, Clone)]
pub enum RemapUiEvent {
    StatusBanner(String),
    Toast {
        title: String,
        message: String,
    },
    AiResult {
        title: String,
        provider: String,
        text: String,
    },
    LocalAiModelsDetected(Vec<String>),
    ForegroundAppChanged {
        exe_name: String,
        profile_name: Option<String>,
        dpi_override: Option<u16>,
    },
    OpenActionsRing {
        center_x: i32,
        center_y: i32,
        foreground_exe: Option<String>,
    },
    ReleaseActionsRingTrigger,
    HardwareAction(HardwareCommand),
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// A control on one device. The mouse hook cannot tell devices apart and leaves the ID empty.
type Source = (String, LogicalTrigger);

/// What the user did with a control, together with the action it had when it was pressed.
#[derive(Debug)]
enum Step {
    Press(Source, RemapAction),
    Release(Source, RemapAction),
    /// The chosen direction of a gesture.
    Tap(RemapAction),
    Vertical(i32),
}

struct Held {
    source: Source,
    action: RemapAction,
    start: (i32, i32),
    delta: (i32, i32),
}

impl Held {
    /// Gestures wait for the release, so they return no step yet.
    fn press(source: Source, action: RemapAction) -> (Self, Option<Step>) {
        let gesture = matches!(action, RemapAction::Gesture { .. });
        let step = (!gesture).then(|| Step::Press(source.clone(), action.clone()));
        (
            Self {
                source,
                action,
                start: if gesture { cursor() } else { (0, 0) },
                delta: (0, 0),
            },
            step,
        )
    }
    fn release(self) -> Step {
        let RemapAction::Gesture {
            click,
            up,
            down,
            left,
            right,
            threshold_px,
        } = self.action
        else {
            return Step::Release(self.source, self.action);
        };
        let (dx, dy) = if self.delta == (0, 0) {
            let (x, y) = cursor();
            (
                x.saturating_sub(self.start.0),
                y.saturating_sub(self.start.1),
            )
        } else {
            self.delta
        };
        Step::Tap(*match direction(dx, dy, threshold_px) {
            Direction::Click => click,
            Direction::Left => left,
            Direction::Right => right,
            Direction::Up => up,
            Direction::Down => down,
        })
    }
    /// Ends the hold without choosing a gesture direction.
    fn abandon(self) -> Option<Step> {
        (!matches!(self.action, RemapAction::Gesture { .. })).then(|| self.release())
    }
}

#[derive(Debug, PartialEq)]
enum Direction {
    Click,
    Left,
    Right,
    Up,
    Down,
}
fn direction(dx: i32, dy: i32, threshold: i32) -> Direction {
    use Direction::*;
    let (x, y) = (dx.unsigned_abs(), dy.unsigned_abs());
    if x.max(y) < threshold.max(16) as u32 {
        Click
    } else if x >= y {
        if dx < 0 {
            Left
        } else {
            Right
        }
    } else if dy < 0 {
        Up
    } else {
        Down
    }
}

/// Devices that actions without an explicit target apply to.
#[derive(Default)]
struct Targets {
    dpi: Option<String>,
    lighting: Option<(String, LightingState)>,
    haptic: Option<String>,
    haptic_battery: Option<u8>,
    gaming: BTreeMap<String, bool>,
    game_mode: Option<(String, bool)>,
    /// The mouse that clicks seen by the mouse hook come from, if only one is connected.
    only_mouse: Option<String>,
    keyboards: Vec<String>,
    /// Devices that can change host.
    hosts: Vec<String>,
    wheels: BTreeMap<String, WheelScale>,
}

/// How far one turn of a thumbwheel goes.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WheelScale {
    /// Scroll notches while the wheel works by itself.
    notches: i32,
    /// Units reported while it is diverted.
    units: i32,
}

impl Default for WheelScale {
    fn default() -> Self {
        Self {
            notches: 18,
            units: 120,
        }
    }
}

impl WheelScale {
    fn new(wheel: &ThumbwheelState) -> Self {
        if wheel.native_resolution == 0 || wheel.diverted_resolution == 0 {
            return Self::default();
        }
        Self {
            notches: wheel.native_resolution.into(),
            units: wheel.diverted_resolution.into(),
        }
    }
    /// Diverted units that add up to one notch.
    fn units_per_step(self) -> i32 {
        ((self.units + self.notches / 2) / self.notches).max(1)
    }
    fn scroll(self, rotation: i32) -> i32 {
        rotation * self.notches * WHEEL_NOTCH / self.units
    }
}

impl Targets {
    fn new(snapshots: &[DeviceSnapshot]) -> Self {
        let online = || snapshots.iter().filter(|s| s.online);
        let id = |s: &DeviceSnapshot| s.id.clone();
        let mut mice =
            online().filter(|s| matches!(s.kind, DeviceKind::Mouse | DeviceKind::Trackball));
        Self {
            dpi: online().find(|s| s.dpi.is_some()).map(id),
            lighting: online().find_map(|s| Some((id(s), s.lighting.clone()?))),
            haptic_battery: online()
                .find(|s| s.haptic.as_ref().is_some_and(|h| h.supported))
                .and_then(|s| s.battery.as_ref())
                .map(|b| b.percentage),
            gaming: online()
                .filter_map(|s| Some((id(s), s.keyboard_features.as_ref()?.game_mode_enabled?)))
                .collect(),
            haptic: online()
                .find(|s| s.haptic.as_ref().is_some_and(|h| h.supported))
                .map(id),
            game_mode: online().find_map(|s| {
                let enabled = s.keyboard_features.as_ref()?.game_mode_enabled?;
                Some((id(s), enabled))
            }),
            keyboards: online().filter(|s| s.is_keyboard()).map(id).collect(),
            only_mouse: mice.next().filter(|_| mice.next().is_none()).map(id),
            hosts: online()
                .filter(|s| s.host_switch.is_some())
                .map(id)
                .collect(),
            wheels: online()
                .filter_map(|s| Some((id(s), WheelScale::new(s.thumbwheel.as_ref()?))))
                .collect(),
        }
    }
}

#[derive(Default)]
struct State {
    config: AppConfig,
    layer2: bool,
    exe: Option<String>,
    /// Profile chosen by a smart action. It applies until another program comes to the front.
    forced_profile: Option<String>,
    hid: BTreeMap<(String, u16), Held>,
    /// Controls currently holding each temporary layer; it ends when the last one is released.
    gshift: BTreeSet<Source>,
    dpi_shift: BTreeSet<Source>,
    /// Thumbwheel rotation that does not add up to a whole step yet.
    wheel_units: i32,
    targets: Targets,
}

#[derive(Debug, PartialEq)]
enum Output {
    ReleaseRing,
    Action(RemapAction),
    Mouse(LogicalTrigger, bool),
    SmartDown(Source, String),
    SmartUp(Source),
    DpiShift(bool),
    /// Horizontal scrolling in wheel units.
    Scroll(i32),
    Vertical(i32),
    Wheel(ThumbwheelMode, i32),
    Repeat(RemapAction, u32),
}

impl State {
    fn profile(&self) -> Option<&AppProfileRule> {
        self.forced_profile
            .as_deref()
            .and_then(|name| self.config.active_profiles().find(|p| p.name == name))
            .or_else(|| self.config.matching_app_profile(self.exe.as_deref()?))
    }

    fn scroll_multiplier(&self) -> i32 {
        if !self.config.general.enable_remapping {
            return 1;
        }
        self.targets
            .only_mouse
            .as_ref()
            .and_then(|id| self.config.devices.get(id))
            .and_then(|s| s.scroll_speed_multiplier)
            .unwrap_or(1)
            .clamp(1, 10)
            .into()
    }
    fn watches_focus(&self) -> bool {
        if !self.config.general.enable_remapping {
            return self.config.general.enable_per_app_profiles;
        }
        self.config.general.enable_per_app_profiles
            || self
                .targets
                .haptic
                .as_ref()
                .and_then(|id| self.config.devices.get(id))
                .is_some_and(|s| {
                    s.haptic_triggers
                        .waveform_for(HapticEvent::AppSwitch)
                        .is_some()
                })
            || self
                .config
                .smart_actions
                .iter()
                .any(|a| matches!(a.trigger, SmartActionTrigger::OnAppFocus { .. }))
    }
    fn focus_actions(&self, exe: &str) -> Vec<SmartAction> {
        if !self.config.general.enable_remapping
            || exe.is_empty()
            || self
                .exe
                .as_ref()
                .is_some_and(|old| old.eq_ignore_ascii_case(exe))
        {
            return Vec::new();
        }
        self.config
            .smart_actions
            .iter()
            .filter(|a| {
                let SmartActionTrigger::OnAppFocus { exe: name } = &a.trigger else {
                    return false;
                };
                name.eq_ignore_ascii_case(exe)
            })
            .cloned()
            .collect()
    }
    // A low-level hook has no device identifier. Prefer the active profile, then
    // use connected keyboards in snapshot order for each applicable layer.
    fn entries(&self) -> impl Iterator<Item = &crate::types::KeycontrolEntry> {
        self.profile()
            .into_iter()
            .flat_map(|p| &p.keycontrol)
            .chain(
                self.targets
                    .keyboards
                    .iter()
                    .filter_map(|id| self.config.devices.get(id))
                    .flat_map(|d| &d.keycontrol),
            )
    }
    fn keyboard_control(&self, key: Option<u8>) -> Option<RemapAction> {
        for id in &self.targets.keyboards {
            let Some(settings) = self.config.devices.get(id) else {
                continue;
            };
            if settings.gshift_trigger_key.is_some()
                && (key.is_none() || settings.gshift_trigger_key == key)
            {
                return Some(RemapAction::GShiftHold);
            }
            let Some(keys) = &settings.game_mode_disabled_keys else {
                continue;
            };
            if keys.is_empty() || key.is_some_and(|k| !keys.contains(&k)) {
                continue;
            }
            let active = self
                .profile()
                .and_then(|p| p.game_mode_override)
                .unwrap_or_else(|| {
                    self.targets.gaming.get(id).copied().or(settings.game_mode) == Some(true)
                        || settings.game_mode_auto_fullscreen
                            && (key.is_none() || foreground::fullscreen())
                });
            if active {
                return Some(RemapAction::Disabled);
            }
        }
        None
    }
    fn needs_keyboard(&self) -> bool {
        if !self.config.general.enable_remapping {
            return false;
        }
        self.keyboard_control(None).is_some()
            || self.entries().next().is_some()
            || self
                .config
                .smart_actions
                .iter()
                .any(|a| matches!(a.trigger, SmartActionTrigger::Hotkey { .. }))
    }
    fn key_binding(&self, usage: u8, vk: u16, mods: &[KeyMod]) -> Option<RemapAction> {
        if !self.config.general.enable_remapping {
            return None;
        }
        if let Some(action) = self.keyboard_control(Some(usage)) {
            return Some(action);
        }
        for action in &self.config.smart_actions {
            let SmartActionTrigger::Hotkey { modifiers, key } = &action.trigger else {
                continue;
            };
            if modifiers.len() == mods.len()
                && mods.iter().all(|m| modifiers.contains(m))
                && executor::parse_key(key).is_some_and(|k| k.0 == vk)
            {
                return Some(RemapAction::SmartAction {
                    id: action.id.clone(),
                });
            }
        }
        use KeycontrolLayer::*;
        [
            (!self.gshift.is_empty(), GShift),
            (mods.contains(&KeyMod::Ctrl), CtrlMod),
            (mods.contains(&KeyMod::Alt), AltMod),
            (mods.contains(&KeyMod::Shift), ShiftMod),
            (self.layer2, Layer2),
            (true, Base),
        ]
        .into_iter()
        .filter(|(active, _)| *active)
        .find_map(|(_, layer)| {
            self.entries()
                .find(|e| e.usage == usage && e.layer == layer)
                .map(|e| e.action.clone())
        })
    }
    fn binding(&self, device: &str, trigger: LogicalTrigger) -> Option<RemapAction> {
        let device = match device {
            "" => self.targets.only_mouse.as_deref(),
            id => Some(id),
        };
        let profile = self.profile();
        let gshift = !self.gshift.is_empty();
        let action = self
            .config
            .resolve_binding_in(profile, device, trigger, gshift)?;
        if let RemapAction::Gesture { threshold_px, .. } = action {
            let preset = self.config.gesture_preset_in(profile, device);
            if let Some(expanded) = gesture_preset_action(preset, *threshold_px) {
                return Some(expanded);
            }
        }
        Some(action.clone())
    }

    fn apply(&mut self, step: Step) -> Option<Output> {
        match step {
            Step::Vertical(amount) => Some(Output::Vertical(amount)),
            Step::Tap(action) => Some(Output::Action(action)),
            Step::Press(source, action) => match action {
                RemapAction::Passthrough => Some(Output::Mouse(source.1, true)),
                RemapAction::GShiftHold => {
                    self.gshift.insert(source);
                    None
                }
                RemapAction::DpiShiftHold => {
                    let first = self.dpi_shift.is_empty();
                    self.dpi_shift.insert(source);
                    first.then_some(Output::DpiShift(true))
                }
                RemapAction::SmartAction { id } => Some(Output::SmartDown(source, id)),
                action => Some(Output::Action(action)),
            },
            Step::Release(source, action) => match action {
                RemapAction::Passthrough => Some(Output::Mouse(source.1, false)),
                RemapAction::GShiftHold => {
                    self.gshift.remove(&source);
                    None
                }
                RemapAction::DpiShiftHold => (self.dpi_shift.remove(&source)
                    && self.dpi_shift.is_empty())
                .then_some(Output::DpiShift(false)),
                RemapAction::OpenActionsRing => Some(Output::ReleaseRing),
                RemapAction::SmartAction { .. } => Some(Output::SmartUp(source)),
                _ => None,
            },
        }
    }

    fn abandon(&mut self, keys: Vec<(String, u16)>) -> Vec<Output> {
        keys.into_iter()
            .filter_map(|key| {
                let step = self.hid.remove(&key)?.abandon()?;
                self.apply(step)
            })
            .collect()
    }

    /// Lets go of everything, for when bindings change or the engine stops.
    fn reset(&mut self) -> Vec<Output> {
        let mut outputs = self.abandon(self.hid.keys().cloned().collect());
        // Controls seen by the mouse hook are tracked on its own thread.
        self.layer2 = false;
        self.gshift.clear();
        if !std::mem::take(&mut self.dpi_shift).is_empty() {
            outputs.push(Output::DpiShift(false));
        }
        self.wheel_units = 0;
        outputs
    }

    /// A device that goes away while a button is down never reports the release.
    fn set_devices(&mut self, snapshots: &[DeviceSnapshot]) -> Vec<Output> {
        self.targets = Targets::new(snapshots);
        let connected = |id: &str| snapshots.iter().any(|s| s.online && s.id == id);
        let lost = self.hid.keys().filter(|(device, _)| !connected(device));
        self.abandon(lost.cloned().collect())
    }

    fn linked_hosts(&self) -> Vec<String> {
        let linked = |id: &&String| {
            let saved = self.config.devices.get(*id);
            saved.is_some_and(|d| d.linked_easy_switch)
        };
        self.targets.hosts.iter().filter(linked).cloned().collect()
    }

    fn hid_event(&mut self, dev_id: &str, cids: &[u16], raw: Option<(i16, i16)>) -> Vec<Output> {
        let mut outputs = Vec::new();
        if !self.config.general.enable_remapping {
            return outputs;
        }
        // HID++ reports motion separately, with no button list.
        if raw.is_none() || !cids.is_empty() {
            let released: Vec<_> = self
                .hid
                .keys()
                .filter(|(d, id)| d == dev_id && !cids.contains(id))
                .cloned()
                .collect();
            for key in released {
                let step = self.hid.remove(&key).unwrap().release();
                outputs.extend(self.apply(step));
            }
            for &id in cids {
                let key = (dev_id.to_owned(), id);
                if self.hid.contains_key(&key) {
                    continue;
                }
                let Some(t) = cid_to_logical_trigger(id) else {
                    continue;
                };
                let action = self.binding(dev_id, t).unwrap_or(RemapAction::Passthrough);
                let (held, step) = Held::press((dev_id.to_owned(), t), action);
                self.hid.insert(key, held);
                outputs.extend(step.and_then(|step| self.apply(step)));
            }
        }
        if let Some((x, y)) = raw {
            for ((d, _), held) in &mut self.hid {
                if d == dev_id {
                    held.delta.0 = held.delta.0.saturating_add(x.into());
                    held.delta.1 = held.delta.1.saturating_add(y.into());
                }
            }
        }
        outputs
    }

    /// Only a diverted wheel reports here, so plain scrolling has to be produced as well.
    fn wheel_event(&mut self, device: &str, rotation: i16) -> Option<Output> {
        let rotation = i32::from(rotation);
        if rotation == 0 {
            return None;
        }
        let scale = self.targets.wheels.get(device).copied().unwrap_or_default();
        let mode = self
            .config
            .thumbwheel_mode_in(self.profile(), Some(device))
            // Older configurations bind the wheel without choosing a mode.
            .unwrap_or(ThumbwheelMode::Custom);
        let saved = self.config.devices.get(device);
        let custom = match mode {
            ThumbwheelMode::CustomAdjustment => {
                let id = self
                    .profile()
                    .and_then(|p| p.thumbwheel_adjustment_id.as_ref())
                    .or_else(|| saved?.thumbwheel_adjustment_id.as_ref())?;
                Some(RemapAction::CustomAdjustment {
                    id: id.clone(),
                    step: rotation.signum() as i8,
                })
            }
            ThumbwheelMode::Custom => {
                let trigger = if rotation < 0 {
                    LogicalTrigger::ThumbwheelLeft
                } else {
                    LogicalTrigger::ThumbwheelRight
                };
                self.binding(device, trigger)
                    .filter(|a| *a != RemapAction::Passthrough)
            }
            _ => None,
        };
        let scrolls = matches!(
            mode,
            ThumbwheelMode::HorizontalScroll | ThumbwheelMode::Custom
        );
        if !self.config.general.enable_remapping || scrolls && custom.is_none() {
            return Some(Output::Scroll(scale.scroll(rotation)));
        }
        if self.wheel_units.signum() == -rotation.signum() {
            self.wheel_units = 0;
        }
        self.wheel_units += rotation
            * saved
                .and_then(|s| s.thumbwheel_sensitivity)
                .unwrap_or(1)
                .clamp(1, 10) as i32;
        let steps = self.wheel_units / scale.units_per_step();
        self.wheel_units %= scale.units_per_step();
        let steps = steps.clamp(-MAX_WHEEL_STEPS, MAX_WHEEL_STEPS);
        (steps != 0).then(|| match custom {
            Some(action) => Output::Repeat(action, steps.unsigned_abs()),
            None => Output::Wheel(mode, steps),
        })
    }
}

struct Shared {
    widgets: Mutex<widgets::Widgets>,
    stopping: Mutex<bool>,
    stop_signal: std::sync::Condvar,
    hook_thread: std::sync::OnceLock<u32>,
    state: Mutex<State>,
    runs: smart::Runs,
    callback: Box<dyn Fn(RemapUiEvent) + Send + Sync>,
}

impl Shared {
    fn banner(&self, msg: String) {
        (self.callback)(RemapUiEvent::StatusBanner(msg))
    }
    fn toast(&self, title: String, message: String) {
        (self.callback)(RemapUiEvent::Toast { title, message })
    }
    fn command(&self, command: HardwareCommand) {
        (self.callback)(RemapUiEvent::HardwareAction(command))
    }
    fn smart_action(&self, id: &str) -> Option<SmartAction> {
        let saved = self.state.lock().unwrap().config.smart_action(id).cloned();
        saved.or_else(|| smart_action_presets().into_iter().find(|a| a.id == id))
    }
}

/// Must be called without holding the state lock.
fn dispatch(shared: &Arc<Shared>, output: Output) {
    match output {
        Output::ReleaseRing => (shared.callback)(RemapUiEvent::ReleaseActionsRingTrigger),
        Output::Action(action) => executor::execute(shared, &action),
        Output::Repeat(action, times) => {
            for _ in 0..times {
                executor::execute(shared, &action);
            }
        }
        Output::Mouse(trigger, down) => executor::passthrough(shared, trigger, down),
        Output::SmartDown(source, id) => {
            if let Some(action) = shared.smart_action(&id) {
                smart::start(shared, Some(source), action)
            }
        }
        Output::SmartUp(source) => smart::release(shared, source),
        Output::DpiShift(held) => {
            shared.command(HardwareCommand::SetDpiShift {
                device_id: None,
                held,
            });
            executor::haptic(shared, HapticEvent::DpiChange);
        }
        Output::Vertical(amount) => executor::send(&executor::scroll_inputs(0, amount)),
        Output::Scroll(amount) => executor::send(&executor::scroll_inputs(amount, 0)),
        Output::Wheel(mode, steps) => executor::thumbwheel(mode, steps),
    }
}

pub struct RemapEngine {
    shared: Arc<Shared>,
    worker: Option<hook::Worker>,
}

impl RemapEngine {
    pub fn start<F>(initial_config: AppConfig, callback: F) -> Self
    where
        F: Fn(RemapUiEvent) + Send + Sync + 'static,
    {
        let shared = Arc::new(Shared {
            widgets: Default::default(),
            stopping: Default::default(),
            stop_signal: Default::default(),
            hook_thread: Default::default(),
            state: Mutex::new(State {
                config: initial_config,
                ..Default::default()
            }),
            runs: Default::default(),
            callback: Box::new(callback),
        });
        widgets::intervals(&shared);
        let worker = hook::Worker::start(shared.clone());
        Self {
            shared,
            worker: Some(worker),
        }
    }
    /// Runs `change` on the state, then acts on the result once the lock is free again.
    fn update<I: IntoIterator<Item = Output>>(&self, change: impl FnOnce(&mut State) -> I) {
        let outputs = change(&mut self.shared.state.lock().unwrap());
        for output in outputs {
            dispatch(&self.shared, output);
        }
    }
    pub fn update_config(&self, config: AppConfig) {
        self.update(|state| {
            state.config = config;
            state.reset()
        });
        widgets::intervals(&self.shared);
        self.shared.runs.cancel_all();
        if let Some(w) = &self.worker {
            w.refresh()
        }
    }
    pub fn current_foreground_exe(&self) -> Option<String> {
        self.shared.state.lock().unwrap().exe.clone()
    }
    pub fn update_snapshots(&self, snapshots: &[DeviceSnapshot]) {
        let changed = self
            .shared
            .state
            .lock()
            .unwrap()
            .targets
            .keyboards
            .iter()
            .map(String::as_str)
            .ne(snapshots
                .iter()
                .filter(|s| s.online && s.is_keyboard())
                .map(|s| s.id.as_str()));
        let mut changed = changed;
        self.update(|state| {
            let needed = state.needs_keyboard();
            let focus = state.watches_focus();
            let multiplier = state.scroll_multiplier();
            let outputs = state.set_devices(snapshots);
            changed |= multiplier != state.scroll_multiplier()
                || needed != state.needs_keyboard()
                || focus != state.watches_focus();
            outputs
        });
        if changed {
            if let Some(worker) = &self.worker {
                worker.refresh();
            }
        }
    }
    pub fn detect_local_models(&self, provider: crate::types::AiProvider) {
        let shared = self.shared.clone();
        let _ = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || match web::detect_local_models(provider) {
                Ok(models) => (shared.callback)(RemapUiEvent::LocalAiModelsDetected(models)),
                Err(message) => shared.banner(message),
            });
    }
    pub fn execute_action(&self, action: &RemapAction) {
        executor::execute(&self.shared, action)
    }
    pub fn handle_diverted_hidpp_event(
        &self,
        device_id: &str,
        pressed_cids: &[u16],
        raw_xy: Option<(i16, i16)>,
    ) {
        self.update(|state| state.hid_event(device_id, pressed_cids, raw_xy))
    }
    pub fn handle_thumbwheel_event(&self, device_id: &str, rotation: i16) {
        self.update(|state| state.wheel_event(device_id, rotation))
    }
    /// Plays the feedback that the user configured for `event`.
    pub fn haptic(&self, event: HapticEvent) {
        executor::haptic(&self.shared, event)
    }
    /// Moves the linked devices, or the default device when none are linked, to a 0-based host.
    pub fn switch_host(&self, host_index: u8) {
        executor::switch_host(&self.shared, host_index)
    }
    /// Connected devices that change host together.
    pub fn linked_hosts(&self) -> Vec<String> {
        self.shared.state.lock().unwrap().linked_hosts()
    }
    pub fn required_divert_cids(config: &AppConfig, snapshots: &[DeviceSnapshot]) -> Vec<u16> {
        let needed = |s: &DeviceSnapshot, cid| {
            cid_to_logical_trigger(cid).is_some_and(|t| is_bound(config, &s.id, t))
        };
        snapshots
            .iter()
            .flat_map(|s| s.controls.iter().map(move |c| (s, c)))
            .filter(|(s, c)| c.divertable && needed(s, c.cid))
            .map(|(_, c)| c.cid)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    /// Whether the thumbwheel has to report to this program instead of scrolling by itself.
    pub fn wants_thumbwheel_divert(config: &AppConfig, device_id: &str) -> bool {
        let device_mode = config
            .devices
            .get(device_id)
            .and_then(|d| d.thumbwheel_mode);
        config.general.enable_remapping
            && (config
                .active_profiles()
                .map(|p| p.thumbwheel_mode)
                .chain([device_mode])
                .flatten()
                .any(|m| !matches!(m, ThumbwheelMode::HorizontalScroll | ThumbwheelMode::Custom))
                || is_bound(config, device_id, LogicalTrigger::ThumbwheelLeft)
                || is_bound(config, device_id, LogicalTrigger::ThumbwheelRight))
    }
    pub fn shutdown(&mut self) {
        let Some(worker) = self.worker.take() else {
            return;
        };
        *self.shared.stopping.lock().unwrap() = true;
        self.shared.stop_signal.notify_all();
        worker.stop();
        self.update(State::reset);
        self.shared.runs.cancel_all();
        *self.shared.widgets.lock().unwrap() = Default::default();
        self.shared.runs.wait_until_idle(Duration::from_millis(500));
    }
}
impl Drop for RemapEngine {
    fn drop(&mut self) {
        self.shutdown()
    }
}

fn is_bound(config: &AppConfig, device_id: &str, trigger: LogicalTrigger) -> bool {
    let key = trigger_to_key(trigger);
    config
        .active_binding_layers(Some(device_id))
        .any(|layer| !matches!(layer.get(&key), None | Some(RemapAction::Passthrough)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SavedDeviceSettings;
    use crate::types::{
        GesturePreset, HapticState, HostSwitchState, MediaAction, ReprogControlInfo, SysAction,
    };
    #[test]
    fn worker_processes_updates_and_stops_without_hooks() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = AppConfig::default();
        config.general.enable_per_app_profiles = false;
        let mut engine = RemapEngine::start(config.clone(), move |event| {
            let _ = tx.send(event);
        });
        engine.update_config(config);
        for _ in 0..2 {
            assert!(matches!(
                rx.recv_timeout(std::time::Duration::from_secs(3)),
                Ok(RemapUiEvent::ForegroundAppChanged {
                    profile_name: None,
                    ..
                })
            ));
        }
        engine.shutdown();
        engine.shutdown();
    }
    #[test]
    fn keyboard_layers_and_focus() {
        use crate::types::{KeycontrolEntry, KeycontrolLayer::*};
        let mut state = State::default();
        state
            .config
            .devices
            .entry("kbd".into())
            .or_default()
            .keycontrol = [Base, Layer2, ShiftMod, AltMod, CtrlMod, GShift]
            .into_iter()
            .map(|layer| KeycontrolEntry {
                usage: 4,
                layer,
                action: RemapAction::TextMacro {
                    text: layer.label().into(),
                },
            })
            .collect();
        assert!(!state.needs_keyboard());
        state.targets.keyboards.push("kbd".into());
        assert!(state.needs_keyboard());
        let check = |s: &State, mods: &[KeyMod], layer: KeycontrolLayer| {
            assert_eq!(
                s.key_binding(4, 65, mods),
                Some(RemapAction::TextMacro {
                    text: layer.label().into()
                })
            )
        };
        check(&state, &[], Base);
        state.layer2 = true;
        check(&state, &[], Layer2);
        check(&state, &[KeyMod::Shift], ShiftMod);
        check(&state, &[KeyMod::Alt], AltMod);
        check(&state, &[KeyMod::Ctrl, KeyMod::Shift], CtrlMod);
        state
            .gshift
            .insert((String::new(), LogicalTrigger::MouseMiddle));
        check(&state, &[KeyMod::Alt], GShift);
        state.config.smart_actions.push(SmartAction {
            trigger: SmartActionTrigger::OnAppFocus {
                exe: "code.exe".into(),
            },
            ..Default::default()
        });
        assert_eq!(state.focus_actions("CODE.EXE").len(), 1);
        state.exe = Some("code.exe".into());
        assert!(state.focus_actions("CODE.EXE").is_empty());
        assert!(state.focus_actions("other.exe").is_empty());
    }
    #[test]
    fn profile_and_hotkey_activation() {
        use crate::types::{KeycontrolEntry, KeycontrolLayer};
        let mut s = State::default();
        s.config.general.enable_per_app_profiles = true;
        s.config.app_profiles = vec![AppProfileRule {
            enabled: true,
            executables: vec!["calc.exe".into()],
            keycontrol: vec![KeycontrolEntry {
                usage: 4,
                layer: KeycontrolLayer::Base,
                action: RemapAction::Passthrough,
            }],
            ..Default::default()
        }];
        assert!(!s.needs_keyboard());
        s.exe = Some("calc.exe".into());
        assert!(s.needs_keyboard());
        s.targets.keyboards.push("kbd".into());
        s.config.devices.entry("kbd".into()).or_default().keycontrol = vec![
            KeycontrolEntry {
                usage: 4,
                layer: KeycontrolLayer::Base,
                action: COPY,
            },
            KeycontrolEntry {
                usage: 4,
                layer: KeycontrolLayer::Layer2,
                action: RemapAction::Disabled,
            },
        ];
        assert_eq!(s.key_binding(4, 65, &[]), Some(RemapAction::Passthrough));
        s.layer2 = true;
        assert_eq!(s.key_binding(4, 65, &[]), Some(RemapAction::Disabled));
        s.exe = None;
        s.targets.keyboards.clear();
        assert!(!s.needs_keyboard());
        s.config.smart_actions.push(SmartAction {
            id: "hotkey".into(),
            trigger: SmartActionTrigger::Hotkey {
                modifiers: vec![KeyMod::Ctrl],
                key: "A".into(),
            },
            ..Default::default()
        });
        assert!(s.needs_keyboard());
        assert_eq!(
            s.key_binding(4, 65, &[KeyMod::Ctrl]),
            Some(RemapAction::SmartAction {
                id: "hotkey".into()
            })
        );
        assert_eq!(s.key_binding(4, 65, &[KeyMod::Ctrl, KeyMod::Shift]), None);
        s.config.general.enable_remapping = false;
        assert!(!s.needs_keyboard());
        assert_eq!(s.key_binding(4, 65, &[KeyMod::Ctrl]), None);
    }
    #[test]
    fn nested_actions_stop_at_six_and_timers_cancel() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = AppConfig::default();
        config.general.enable_per_app_profiles = false;
        let mut engine = RemapEngine::start(config, move |ev| {
            if let RemapUiEvent::Toast { title, .. } = ev {
                let _ = tx.send(title);
            }
        });
        let mut action = RemapAction::ShowToast {
            title: "ready".into(),
            message: String::new(),
        };
        for _ in 0..6 {
            action = RemapAction::MultiAction {
                name: String::new(),
                steps: vec![action],
                delay_ms: 0,
            };
        }
        engine.execute_action(&action);
        assert_eq!(rx.try_recv().unwrap(), "ready");
        engine.execute_action(&RemapAction::MultiAction {
            name: String::new(),
            steps: vec![action],
            delay_ms: 0,
        });
        assert!(rx.try_recv().is_err());
        let tick = RemapAction::DelayedAction {
            delay_secs: 30,
            repeat: true,
            action: Box::new(RemapAction::Disabled),
        };
        engine.execute_action(&tick);
        assert!(engine.shared.widgets.lock().unwrap().next_ms().is_some());
        engine.execute_action(&tick);
        assert!(engine.shared.widgets.lock().unwrap().next_ms().is_none());
        engine.execute_action(&RemapAction::DelayedAction {
            delay_secs: 0,
            repeat: false,
            action: Box::new(RemapAction::ShowToast {
                title: "timer".into(),
                message: String::new(),
            }),
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), "timer");
        engine.shutdown();
    }
    #[test]
    fn interval_trigger_fires_and_disarms() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = AppConfig::default();
        config.general.enable_per_app_profiles = false;
        config.smart_actions.push(SmartAction {
            id: "interval".into(),
            trigger: SmartActionTrigger::IntervalSecs { seconds: 1 },
            steps: vec![crate::types::SmartActionStep::Action {
                action: Box::new(RemapAction::ShowToast {
                    title: "interval".into(),
                    message: String::new(),
                }),
            }],
            ..Default::default()
        });
        let mut engine = RemapEngine::start(config.clone(), move |ev| {
            if let RemapUiEvent::Toast { title, .. } = ev {
                let _ = tx.send(title);
            }
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "interval");
        config.smart_actions.clear();
        engine.update_config(config);
        assert!(engine.shared.widgets.lock().unwrap().next_ms().is_none());
        engine.shutdown();
    }
    #[test]
    fn one_profile_can_override_the_device_dial() {
        let mut state = State::default();
        let settings = state.config.devices.entry("m".into()).or_default();
        settings.thumbwheel_mode = Some(ThumbwheelMode::CustomAdjustment);
        settings.thumbwheel_adjustment_id = Some("base".into());
        let turn = |id: &str, step| {
            Some(Output::Repeat(
                RemapAction::CustomAdjustment {
                    id: id.into(),
                    step,
                },
                1,
            ))
        };
        assert_eq!(state.wheel_event("m", 7), turn("base", 1));
        state.config.general.enable_per_app_profiles = true;
        state.config.app_profiles = vec![AppProfileRule {
            enabled: true,
            executables: vec!["app.exe".into()],
            thumbwheel_adjustment_id: Some("work".into()),
            ..Default::default()
        }];
        state.exe = Some("app.exe".into());
        assert_eq!(state.wheel_event("m", -7), turn("work", -1));
    }
    #[test]
    fn game_mode_and_shift_trigger() {
        let mut s = State::default();
        s.targets.keyboards.push("k".into());
        let settings = s.config.devices.entry("k".into()).or_default();
        settings.game_mode_disabled_keys = Some(vec![227]);
        settings.game_mode = Some(true);
        settings.gshift_trigger_key = Some(57);
        assert!(s.needs_keyboard());
        assert_eq!(s.key_binding(227, 0, &[]), Some(RemapAction::Disabled));
        assert_eq!(s.key_binding(57, 0, &[]), Some(RemapAction::GShiftHold));
        assert_eq!(s.key_binding(4, 0, &[]), None);
        s.config.general.enable_per_app_profiles = true;
        s.exe = Some("app.exe".into());
        s.config.app_profiles = vec![AppProfileRule {
            enabled: true,
            executables: vec!["app.exe".into()],
            game_mode_override: Some(false),
            ..Default::default()
        }];
        assert_eq!(s.key_binding(227, 0, &[]), None);
    }
    #[test]
    fn thresholds_and_axes() {
        use Direction::*;
        for (x, y, d) in [
            (0, 15, Click),
            (16, -10, Right),
            (-20, 10, Left),
            (12, -21, Up),
            (0, 20, Down),
        ] {
            assert_eq!(direction(x, y, 1), d);
        }
        assert_eq!(direction(20, 20, 38), Click);
    }
    #[test]
    fn independent_thumb_controls() {
        let mut s = State::default();
        s.config
            .set_global_binding(LogicalTrigger::ActionButton, RemapAction::Disabled);
        assert_eq!(
            s.hid_event("mx", &[0xd7], None),
            vec![Output::Action(RemapAction::Disabled)]
        );
        assert_eq!(
            s.hid_event("mx", &[0xd7, 0x1a0], None),
            vec![Output::Action(RemapAction::OpenActionsRing)]
        );
    }
    #[test]
    fn separate_motion_reports_do_not_release() {
        let mut s = State::default();
        assert!(s.hid_event("dev1", &[0xc3], None).is_empty());
        assert!(s.hid_event("dev2", &[], None).is_empty());
        for _ in 0..3 {
            assert!(s.hid_event("dev1", &[], Some((15, 0))).is_empty());
        }
        assert_eq!(
            s.hid_event("dev1", &[], None),
            vec![Output::Action(RemapAction::System {
                action: SysAction::VirtualDesktopRight
            })]
        );
        assert!(s.hid_event("dev1", &[], None).is_empty());
    }
    #[test]
    fn diverted_passthrough_preserves_press_and_release() {
        let mut s = State::default();
        let t = LogicalTrigger::MouseBack;
        assert_eq!(
            s.hid_event("dev1", &[0x53], None),
            vec![Output::Mouse(t, true)]
        );
        assert!(s.hid_event("dev1", &[0x53], None).is_empty());
        assert_eq!(
            s.hid_event("dev1", &[], None),
            vec![Output::Mouse(t, false)]
        );
    }
    #[test]
    fn diversion_filters_and_deduplicates() {
        let mut s: DeviceSnapshot = toml::from_str(
            r#"
 id="test"
 name="test"
 vendor_id=1133
 product_id=1
 kind="mouse"
 transport="usb_wired"
 device_index=0
 online=true
 supported_features=[]
 controls=[]
 "#,
        )
        .unwrap();
        for cid in [0x50, 0x51, 0x52, 0x53, 0xc3, 0xc3, 0x1a0] {
            s.controls.push(ReprogControlInfo {
                cid,
                tid: 0,
                name: String::new(),
                flags: 0,
                divertable: cid != 0x1a0,
                persist_divertable: false,
                raw_xy_capable: false,
                diverted: false,
            });
        }
        let mut c = AppConfig::default();
        for cid in [0x50, 0x51] {
            c.set_global_binding(LogicalTrigger::HidppCid(cid), RemapAction::Disabled);
        }
        let ids = |c: &AppConfig| RemapEngine::required_divert_cids(c, std::slice::from_ref(&s));
        assert_eq!(ids(&c), [0xc3]);
        c.app_profiles[0].enabled = true;
        assert_eq!(ids(&c), [0x53, 0xc3]);
        c.general.enable_per_app_profiles = false;
        assert_eq!(ids(&c), [0xc3]);
        // G-Shift and per-device assignments count, but only for the device they belong to.
        c.global_gshift_bindings
            .insert("mouse_middle".into(), RemapAction::Disabled);
        for (id, key) in [("test", "mouse_back"), ("other", "smartshift_button")] {
            let mut device = SavedDeviceSettings::default();
            device.bindings.insert(key.into(), RemapAction::Disabled);
            c.devices.insert(id.into(), device);
        }
        assert_eq!(ids(&c), [0x52, 0x53, 0xc3]);
        c.general.enable_remapping = false;
        assert!(ids(&c).is_empty());
    }

    fn online(id: &str, kind: DeviceKind) -> DeviceSnapshot {
        DeviceSnapshot {
            id: id.into(),
            kind,
            online: true,
            ..Default::default()
        }
    }
    const COPY: RemapAction = RemapAction::System {
        action: SysAction::Copy,
    };

    #[test]
    fn gshift_spans_devices_and_counts_holders() {
        let mut s = State::default();
        for t in [LogicalTrigger::GKey(1), LogicalTrigger::ActionButton] {
            s.config.set_global_binding(t, RemapAction::GShiftHold);
        }
        s.config
            .global_gshift_bindings
            .insert("mouse_back".into(), COPY);
        let back = |s: &mut State| {
            let pressed = s.hid_event("mouse", &[0x53], None);
            s.hid_event("mouse", &[], None);
            pressed
        };
        let normal = [Output::Mouse(LogicalTrigger::MouseBack, true)];
        let shifted = [Output::Action(COPY)];
        assert_eq!(back(&mut s), normal);
        // Held on the keyboard and on another mouse at once.
        assert!(s.hid_event("kb", &[0x6e], None).is_empty());
        assert_eq!(back(&mut s), shifted);
        s.hid_event("mouse2", &[0xd7], None);
        s.hid_event("kb", &[], None);
        assert_eq!(back(&mut s), shifted);
        s.hid_event("mouse2", &[], None);
        assert_eq!(back(&mut s), normal);
        // A control without a G-Shift assignment keeps its own action.
        s.hid_event("kb", &[0x6e], None);
        assert_eq!(
            s.hid_event("mouse", &[0x1a0], None),
            [Output::Action(RemapAction::OpenActionsRing)]
        );
        assert_eq!(s.hid_event("mouse", &[], None), [Output::ReleaseRing]);
        // Losing the keyboard ends the shift.
        s.set_devices(&[online("mouse", DeviceKind::Mouse)]);
        assert_eq!(back(&mut s), normal);
    }

    #[test]
    fn release_uses_the_action_from_the_press() {
        let mut s = State::default();
        s.config
            .set_global_binding(LogicalTrigger::GKey(1), RemapAction::GShiftHold);
        s.config
            .global_gshift_bindings
            .insert("mouse_back".into(), COPY);
        let t = LogicalTrigger::MouseBack;
        assert_eq!(
            s.hid_event("mouse", &[0x53], None),
            [Output::Mouse(t, true)]
        );
        s.hid_event("kb", &[0x6e], None);
        // Otherwise the button would stay down.
        assert_eq!(s.hid_event("mouse", &[], None), [Output::Mouse(t, false)]);
    }

    #[test]
    fn dpi_shift_restores_when_the_last_holder_lets_go() {
        let mut s = State::default();
        for t in [LogicalTrigger::ActionButton, LogicalTrigger::MouseBack] {
            s.config.set_global_binding(t, RemapAction::DpiShiftHold);
        }
        assert_eq!(s.hid_event("m", &[0xd7], None), [Output::DpiShift(true)]);
        assert!(s.hid_event("m", &[0xd7, 0x53], None).is_empty());
        assert!(s.hid_event("m", &[0x53], None).is_empty());
        assert_eq!(s.hid_event("m", &[], None), [Output::DpiShift(false)]);
        // Changing the configuration or losing the mouse must not leave the slow stage active.
        s.hid_event("m", &[0xd7], None);
        assert_eq!(s.reset(), [Output::DpiShift(false)]);
        assert!(s.reset().is_empty());
        s.hid_event("m", &[0xd7], None);
        assert_eq!(s.set_devices(&[]), [Output::DpiShift(false)]);
    }

    #[test]
    fn shutdown_restores_the_dpi() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = AppConfig::default();
        config.general.enable_per_app_profiles = false;
        config.set_global_binding(LogicalTrigger::ActionButton, RemapAction::DpiShiftHold);
        let mut engine = RemapEngine::start(config, move |event| {
            if let RemapUiEvent::HardwareAction(HardwareCommand::SetDpiShift { held, .. }) = event {
                let _ = tx.send(held);
            }
        });
        engine.handle_diverted_hidpp_event("m", &[0xd7], None);
        assert_eq!(rx.try_recv(), Ok(true));
        engine.shutdown();
        assert_eq!(rx.try_recv(), Ok(false));
    }

    #[test]
    fn gesture_preset_replaces_directions() {
        let mut s = State::default();
        let device = SavedDeviceSettings {
            gesture_preset: Some(GesturePreset::MediaControls),
            ..Default::default()
        };
        s.config.devices.insert("m".into(), device);
        let swipe_up = |s: &mut State, device| {
            s.hid_event(device, &[0xc3], None);
            s.hid_event(device, &[], Some((0, -60)));
            s.hid_event(device, &[], None)
        };
        assert_eq!(
            swipe_up(&mut s, "m"),
            [Output::Action(RemapAction::Media {
                action: MediaAction::VolumeUp
            })]
        );
        assert_eq!(
            swipe_up(&mut s, "other"),
            [Output::Action(RemapAction::System {
                action: SysAction::MaximizeWindow
            })]
        );
    }

    #[test]
    fn thumbwheel_follows_mode_and_profile() {
        let mut s = State::default();
        let wants = |s: &State| RemapEngine::wants_thumbwheel_divert(&s.config, "m");
        assert!(!wants(&s));
        assert_eq!(s.wheel_event("m", 2), Some(Output::Scroll(36)));
        let device = SavedDeviceSettings {
            thumbwheel_mode: Some(ThumbwheelMode::Zoom),
            ..Default::default()
        };
        s.config.devices.insert("m".into(), device);
        assert!(wants(&s));
        assert_eq!(s.wheel_event("m", 4), None);
        assert_eq!(
            s.wheel_event("m", 4),
            Some(Output::Wheel(ThumbwheelMode::Zoom, 1))
        );
        // Turning back starts a new step instead of using up the old remainder.
        assert_eq!(
            s.wheel_event("m", -7),
            Some(Output::Wheel(ThumbwheelMode::Zoom, -1))
        );
        s.config.app_profiles[0].enabled = true;
        s.config.app_profiles[0].thumbwheel_mode = Some(ThumbwheelMode::Custom);
        s.exe = Some("Code.exe".into());
        assert_eq!(s.wheel_event("m", 1), Some(Output::Scroll(18)));
        s.config.app_profiles[0]
            .gshift_bindings
            .insert("thumbwheel_right".into(), COPY);
        assert_eq!(s.wheel_event("m", 14), Some(Output::Scroll(252)));
        s.gshift.insert(("kb".into(), LogicalTrigger::GKey(1)));
        assert_eq!(s.wheel_event("m", 14), Some(Output::Repeat(COPY, 2)));
        s.config.general.enable_remapping = false;
        assert!(!wants(&s));
        assert_eq!(s.wheel_event("m", 1), Some(Output::Scroll(18)));
    }

    #[test]
    fn thumbwheel_uses_the_resolution_of_the_device() {
        let wheel = |native_resolution, diverted_resolution| DeviceSnapshot {
            thumbwheel: Some(ThumbwheelState {
                native_resolution,
                diverted_resolution,
                inverted: false,
                diverted: true,
                touch_capable: false,
                proxy_capable: false,
            }),
            ..online("m", DeviceKind::Mouse)
        };
        let mut s = State::default();
        // One turn is 20 notches or 40 units, so one unit is half a notch.
        s.set_devices(&[wheel(20, 40)]);
        assert_eq!(s.wheel_event("m", 1), Some(Output::Scroll(60)));
        let device = SavedDeviceSettings {
            thumbwheel_mode: Some(ThumbwheelMode::Volume),
            ..Default::default()
        };
        s.config.devices.insert("m".into(), device);
        assert_eq!(s.wheel_event("m", 1), None);
        assert_eq!(
            s.wheel_event("m", 1),
            Some(Output::Wheel(ThumbwheelMode::Volume, 1))
        );
        // Unknown resolutions fall back to those of the MX Master.
        s.set_devices(&[wheel(0, 40)]);
        assert_eq!(s.targets.wheels["m"], WheelScale::default());
    }

    #[test]
    fn targets_and_links() {
        let host = |id: &str, kind| DeviceSnapshot {
            host_switch: Some(HostSwitchState {
                num_hosts: 3,
                current_host: 0,
                host_names: vec![],
            }),
            haptic: Some(HapticState {
                supported: kind == DeviceKind::Mouse,
                enabled: true,
                level: 50,
            }),
            ..online(id, kind)
        };
        let mut s = State::default();
        let mut devices = vec![
            host("kb", DeviceKind::Keyboard),
            host("m", DeviceKind::Mouse),
        ];
        for id in ["kb", "m", "away"] {
            let device = SavedDeviceSettings {
                linked_easy_switch: true,
                ..Default::default()
            };
            s.config.devices.insert(id.into(), device);
        }
        s.set_devices(&devices);
        assert_eq!(s.linked_hosts(), ["kb", "m"]);
        assert_eq!(s.targets.haptic.as_deref(), Some("m"));
        assert_eq!(s.targets.only_mouse.as_deref(), Some("m"));
        // Clicks from the mouse hook use the assignments of the only mouse.
        let device = s.config.devices.get_mut("m").unwrap();
        device.bindings.insert("mouse_back".into(), COPY);
        assert_eq!(s.binding("", LogicalTrigger::MouseBack), Some(COPY));
        devices.push(online("m2", DeviceKind::Mouse));
        s.set_devices(&devices);
        assert_eq!(
            s.binding("", LogicalTrigger::MouseBack),
            Some(RemapAction::Passthrough)
        );
    }

    #[test]
    fn forced_profile_applies_without_its_program() {
        let mut s = State {
            exe: Some("other.exe".into()),
            forced_profile: Some("Code Editors".into()),
            ..Default::default()
        };
        // Disabled profiles cannot be forced: their controls are not diverted.
        assert!(s.profile().is_none());
        s.config.app_profiles[0].enabled = true;
        assert_eq!(s.profile().unwrap().name, "Code Editors");
    }
}
