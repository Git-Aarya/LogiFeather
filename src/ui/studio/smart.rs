//! Smart actions: named lists of steps, recorded or put together by hand.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use super::picker::{chord_text, join_args, split_args, system_actions, MEDIA};
use super::*;
use crate::remap::smart_action_presets;
use crate::types::{
    HapticWaveform, MacroRepeatMode, MouseButtonKind, PressKind, RgbEffectKind, SmartAction,
    SmartActionStep,
};
use crate::ui::window::WM_DECK_RECORDED;

const LIST_W: f32 = 200.0;
const MAX_DELAY_MS: u32 = 60_000;

const BUTTONS: [MouseButtonKind; 5] = [
    MouseButtonKind::Left,
    MouseButtonKind::Right,
    MouseButtonKind::Middle,
    MouseButtonKind::Back,
    MouseButtonKind::Forward,
];
const PRESSES: [(PressKind, &str); 3] = [
    (PressKind::Click, "Click"),
    (PressKind::Down, "Hold"),
    (PressKind::Up, "Release"),
];
const SCROLLS: [(&str, i16, i16); 4] = [
    ("Up", 0, 1),
    ("Down", 0, -1),
    ("Left", -1, 0),
    ("Right", 1, 0),
];
const DEVICE_ACTIONS: [DeviceControlAction; 6] = [
    DeviceControlAction::CycleDpi,
    DeviceControlAction::ToggleSmartShift,
    DeviceControlAction::CycleLightingEffect,
    DeviceControlAction::SwitchHost(0),
    DeviceControlAction::SwitchHost(1),
    DeviceControlAction::SwitchHost(2),
];
const EFFECTS: [RgbEffectKind; 5] = [
    RgbEffectKind::Static,
    RgbEffectKind::Breathing,
    RgbEffectKind::Cycle,
    RgbEffectKind::Wave,
    RgbEffectKind::Off,
];

fn step_name(step: &SmartActionStep) -> &'static str {
    use SmartActionStep::*;
    match step {
        KeyTap { .. } | KeyChord { .. } => "Press keys",
        KeyDown { .. } => "Hold key",
        KeyUp { .. } => "Release key",
        MouseButton { .. } => "Mouse button",
        MouseScroll { .. } => "Scroll",
        DelayMs { .. } => "Wait",
        TextPaste { .. } => "Insert text",
        LaunchApp { .. } => "Open program",
        OpenUrl { .. } => "Open website",
        Media { .. } => "Media",
        System { .. } => "Windows",
        Device { .. } => "Device",
        HapticPulse { .. } => "Vibrate",
        SwitchProfile { .. } => "App profile",
        LightingPreset { .. } => "Lighting",
    }
}

/// One new step of every kind, in the order of the menu.
fn new_steps(config: &AppConfig) -> Vec<SmartActionStep> {
    use SmartActionStep::*;
    let key = || String::from("A");
    let profile = config.app_profiles.first().map(|p| p.name.clone());
    let mut steps = vec![
        KeyChord {
            modifiers: vec![KeyMod::Ctrl],
            key: key(),
        },
        KeyDown { key: key() },
        KeyUp { key: key() },
        MouseButton {
            button: MouseButtonKind::Left,
            press: PressKind::Click,
        },
        MouseScroll { dx: 0, dy: -1 },
        DelayMs { ms: 100 },
        TextPaste {
            text: String::new(),
        },
        LaunchApp {
            program: String::new(),
            args: Vec::new(),
        },
        OpenUrl { url: String::new() },
        Media {
            action: MediaAction::PlayPause,
        },
        System {
            action: SysAction::Copy,
        },
        Device {
            action: DeviceControlAction::CycleDpi,
        },
        HapticPulse {
            waveform: HapticWaveform::SubtleCollision,
        },
        LightingPreset {
            effect: RgbEffectKind::Static,
            rgb: [0x00, 0x47, 0xFF],
            brightness: 100,
        },
    ];
    steps.extend(profile.map(|profile| SwitchProfile { profile }));
    steps
}

/// An ID that no smart action uses yet.
fn free_id(config: &AppConfig) -> String {
    let taken = |id: &String| config.smart_action(id).is_some();
    (1..)
        .map(|n| format!("action-{n}"))
        .find(|id| !taken(id))
        .unwrap()
}

impl Studio {
    fn edit_action(&mut self, id: &str, change: impl FnOnce(&mut SmartAction) + 'static) {
        let id = id.to_owned();
        self.edit(move |config| {
            if let Some(action) = config.smart_actions.iter_mut().find(|a| a.id == id) {
                change(action);
            }
        });
    }

    fn edit_steps(
        &mut self,
        id: &str,
        on_release: bool,
        change: impl FnOnce(&mut Vec<SmartActionStep>) + 'static,
    ) {
        self.edit_action(id, move |action| {
            change(if on_release {
                &mut action.on_release_steps
            } else {
                &mut action.steps
            });
        });
    }

    fn replace_step(&mut self, at: StepRef, step: SmartActionStep) {
        self.edit_steps(&at.action, at.on_release, move |steps| {
            if let Some(slot) = steps.get_mut(at.index) {
                *slot = step;
            }
        });
    }

    pub(super) fn set_step_keys(&mut self, at: StepRef, modifiers: Vec<KeyMod>, key: String) {
        use SmartActionStep::*;
        self.edit_steps(&at.action, at.on_release, move |steps| {
            if let Some(step) = steps.get_mut(at.index) {
                *step = match step {
                    KeyDown { .. } => KeyDown { key },
                    KeyUp { .. } => KeyUp { key },
                    _ => KeyChord { modifiers, key },
                };
            }
        });
    }

    pub(super) fn set_step_program(&mut self, at: StepRef, path: PathBuf) {
        let program = path.to_string_lossy().into_owned();
        self.edit_steps(&at.action, at.on_release, move |steps| {
            if let Some(SmartActionStep::LaunchApp { program: old, .. }) = steps.get_mut(at.index) {
                *old = program;
            }
        });
    }

    fn start_recording(&mut self, id: &str, on_release: bool) {
        let hwnd = self.hwnd;
        if hwnd == 0 {
            return;
        }
        let notify = move || unsafe {
            let window = HWND(hwnd as *mut _);
            let _ = PostMessageW(window, WM_DECK_RECORDED, WPARAM(0), LPARAM(0));
        };
        match MacroRecorder::start(notify) {
            Some(recorder) => self.recorder = Some((recorder, id.to_owned(), on_release)),
            None => self.notice("Windows did not allow the recording to start"),
        }
    }

    /// Ends a recording and appends its steps.
    pub fn stop_recording(&mut self) {
        let Some((recorder, id, on_release)) = self.recorder.take() else {
            return;
        };
        let recorded = recorder.stop();
        if !recorded.is_empty() {
            self.edit_steps(&id, on_release, move |steps| steps.extend(recorded));
        }
    }

    fn add_action(&mut self, mut action: SmartAction) {
        action.id = free_id(&self.data.config);
        self.smart_id = Some(action.id.clone());
        self.smart_release = false;
        self.edit(move |config| config.smart_actions.push(action));
    }

    pub(super) fn smart_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let config = self.data.config.clone();
        let wanted = self.smart_id.as_deref();
        let action = wanted
            .and_then(|id| config.smart_action(id))
            .or(config.smart_actions.first());
        let selected = action.map(|a| a.id.clone());

        let mut list = ui.card(Id("smart-list", 0), x, y, LIST_W, "Your actions");
        for item in &config.smart_actions {
            let active = Some(&item.id) == selected.as_ref();
            if list_row(ui, &mut list, &item.name, item.repeat_mode.label(), active) {
                self.stop_recording();
                self.capture = None;
                self.smart_id = Some(item.id.clone());
                self.smart_release = false;
            }
        }
        let row = list.row(38.0);
        let add = RectF::new(row.left, row.top + 6.0, row.right, row.bottom);
        if ui.button(add, "New action", Style::Primary) {
            self.stop_recording();
            self.add_action(SmartAction {
                name: "New action".to_owned(),
                category: "Custom".to_owned(),
                ..Default::default()
            });
        }
        let row = list.row(40.0);
        let menu = RectF::new(row.left, row.top + 8.0, row.right, row.bottom);
        let presets = smart_action_presets();
        let names = || presets.iter().map(|p| p.name.clone()).collect();
        if let Some(i) = ui.select(Id("smart-preset", 0), menu, "From a template", None, names) {
            self.stop_recording();
            self.add_action(presets[i].clone());
        }
        let list_bottom = ui.end_card(list);

        let at = (x + LIST_W + GAP, y, w - LIST_W - GAP);
        let bottom = match action {
            Some(action) => self.smart_editor(ui, &config, action, at),
            None => {
                let text = "A smart action runs several steps with one press: keys, text, \
                            programs, media, lighting and more. Create one or start from a \
                            template, then assign it to a button or a ring bubble.";
                self.empty_page(ui, at, "Nothing here yet", text)
            }
        };
        bottom.max(list_bottom)
    }

    fn smart_editor(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        action: &SmartAction,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("smart", 0), x, y, w, "Settings");
        let index = config.smart_actions.iter().position(|a| a.id == action.id);
        let index = index.unwrap_or_default();
        let id = Id("smart-name", index);
        if let Some(name) = ui.field_row(&mut card, id, "Name", &action.name, "Name") {
            let name = name.trim().to_owned();
            if !name.is_empty() {
                self.edit_action(&action.id, move |a| a.name = name);
            }
        }
        let modes = MacroRepeatMode::all();
        let options: Vec<_> = modes
            .iter()
            .map(|m| (m.label(), *m == action.repeat_mode))
            .collect();
        if let Some(i) = ui.pills(&mut card, &options) {
            let mode = modes[i];
            self.smart_release = false;
            self.edit_action(&action.id, move |a| a.repeat_mode = mode);
        }
        let hint = match action.repeat_mode {
            MacroRepeatMode::Once => "Runs once per press.",
            MacroRepeatMode::RepeatWhileHolding => {
                "Repeats for as long as the button is held. Some online games forbid macros that \
                 repeat clicks or keys."
            }
            MacroRepeatMode::Toggle => {
                "Repeats until the button is pressed again. Some online games forbid macros that \
                 repeat clicks or keys."
            }
            MacroRepeatMode::Sequence => "Runs one list on press and another on release.",
        };
        ui.note(&mut card, hint);
        let row = card.row(34.0);
        let run = RectF::xywh(row.left, row.top + 4.0, 90.0, 28.0);
        if !action.steps.is_empty() && ui.button(run, "Try it", Style::Normal) {
            // A repeating action has no button here that could stop it.
            if action.repeat_mode == MacroRepeatMode::Once {
                let id = action.id.clone();
                self.outbox
                    .push(DeckEvent::Run(RemapAction::SmartAction { id }));
            } else {
                self.notice("Assign a repeating action to a button to try it");
            }
        }
        let delete = RectF::xywh(row.right - 120.0, row.top + 4.0, 120.0, 28.0);
        if ui.confirm_button(Id("smart-delete", index), delete, "Delete action") {
            let id = action.id.clone();
            self.edit(move |c| c.smart_actions.retain(|a| a.id != id));
        }
        let y = ui.end_card(card);
        self.steps_card(ui, config, action, (x, y, w))
    }

    fn steps_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        action: &SmartAction,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("steps", 0), x, y, w, "Steps");
        let sequence = action.repeat_mode == MacroRepeatMode::Sequence;
        self.smart_release &= sequence;
        if sequence {
            let row = card.row(34.0);
            let options = [
                ("When pressed", !self.smart_release),
                ("When released", self.smart_release),
            ];
            if let Some(i) = ui.segmented(row, &options) {
                self.stop_recording();
                self.capture = None;
                self.smart_release = i == 1;
            }
            card.y += 8.0;
        }
        let on_release = self.smart_release;
        let steps = if on_release {
            &action.on_release_steps
        } else {
            &action.steps
        };
        if steps.is_empty() {
            ui.note(&mut card, "No steps yet. Record your keys or add steps below.");
        }
        for (index, step) in steps.iter().enumerate() {
            let at = StepRef {
                action: action.id.clone(),
                on_release,
                index,
            };
            self.step_row(ui, &mut card, config, at, step, steps.len());
        }
        let row = card.row(42.0);
        let record = RectF::xywh(row.left, row.top + 8.0, 150.0, 30.0);
        if self.recorder.is_some() {
            if ui.button(record, "Stop recording", Style::Danger) {
                self.stop_recording();
            }
            let text = RectF::new(record.right + 12.0, record.top, row.right, record.bottom);
            ui.text(
                text,
                "Recording. Keys go only to this list.",
                F::Small,
                COLOR_ERROR,
                Left,
            );
        } else {
            if ui.button(record, "Record keys", Style::Normal) {
                self.start_recording(&action.id, on_release);
            }
            let new = new_steps(config);
            let menu = RectF::xywh(record.right + 8.0, record.top, 150.0, 30.0);
            let names = || new.iter().map(|s| step_name(s).to_owned()).collect();
            if let Some(i) = ui.select(Id("step-add", 0), menu, "Add step", None, names) {
                let step = new[i].clone();
                self.edit_steps(&action.id, on_release, move |steps| steps.push(step));
            }
        }
        ui.end_card(card)
    }

    fn step_row(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        config: &AppConfig,
        at: StepRef,
        step: &SmartActionStep,
        count: usize,
    ) {
        let row = card.row(40.0);
        let area = RectF::new(row.left, row.top, row.right, row.bottom - 4.0);
        ui.cv.fill_rounded_rect(area, 9.0, COLOR_SURFACE_RAISED);
        let index = at.index;
        let number = RectF::xywh(area.left + 4.0, area.top, 24.0, area.height());
        let text = (index + 1).to_string();
        ui.text(number, &text, F::Mono, COLOR_TEXT_TERTIARY, Center);
        let name = RectF::xywh(area.left + 32.0, area.top, 92.0, area.height());
        ui.text(name, step_name(step), F::Small, COLOR_TEXT_SECONDARY, Left);
        let content = RectF::new(area.left + 126.0, area.top + 4.0, area.right - 88.0, area.bottom - 4.0);
        if let Some(step) = self.step_content(ui, config, &at, step, content) {
            self.replace_step(at.clone(), step);
        }
        let tool = |i: f32| RectF::xywh(area.right - 84.0 + i * 27.0, area.top + 4.0, 26.0, 28.0);
        let mut moved = None;
        if index > 0 && ui.icon_button(tool(0.0), icon::UP, Style::Quiet) {
            moved = Some(index - 1);
        }
        if index + 1 < count && ui.icon_button(tool(1.0), icon::DOWN, Style::Quiet) {
            moved = Some(index + 1);
        }
        if let Some(to) = moved {
            self.capture = None;
            self.edit_steps(&at.action, at.on_release, move |steps| {
                if index.max(to) < steps.len() {
                    steps.swap(index, to);
                }
            });
        }
        if ui.icon_button(tool(2.0), icon::DELETE, Style::Quiet) {
            self.capture = None;
            self.edit_steps(&at.action, at.on_release, move |steps| {
                if index < steps.len() {
                    steps.remove(index);
                }
            });
        }
    }

    /// Controls for the details of one step. Returns the step after a change.
    fn step_content(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        at: &StepRef,
        step: &SmartActionStep,
        area: RectF,
    ) -> Option<SmartActionStep> {
        use SmartActionStep::*;
        let id = Id("step", at.index);
        let second = Id("step-second", at.index);
        let half = (area.width() - 6.0) * 0.5;
        let left = RectF::xywh(area.left, area.top, half, area.height());
        let right = RectF::xywh(area.left + half + 6.0, area.top, half, area.height());
        match step {
            KeyTap { key } | KeyDown { key } | KeyUp { key } => {
                self.key_button(ui, at, area, key.clone());
                None
            }
            KeyChord { modifiers, key } => {
                self.key_button(ui, at, area, chord_text(modifiers, key));
                None
            }
            MouseButton { button, press } => {
                let buttons = BUTTONS.map(MouseButtonKind::label);
                let presses = PRESSES.map(|(_, label)| label);
                let new_button = choose(ui, id, left, &buttons, button.label());
                let now = PRESSES.iter().find(|(p, _)| p == press).unwrap().1;
                let new_press = choose(ui, second, right, &presses, now);
                (new_button.is_some() || new_press.is_some()).then(|| MouseButton {
                    button: new_button.map_or(*button, |i| BUTTONS[i]),
                    press: new_press.map_or(*press, |i| PRESSES[i].0),
                })
            }
            MouseScroll { dx, dy } => {
                let now = match (dx.signum(), dy.signum()) {
                    (0, 1) => 0,
                    (-1, _) => 2,
                    (1, _) => 3,
                    _ => 1,
                };
                let amount = dx.unsigned_abs().max(dy.unsigned_abs()).max(1);
                let names = SCROLLS.map(|(name, ..)| name);
                let direction = choose(ui, id, left, &names, names[now]);
                let typed = ui.field(second, right, &amount.to_string(), "Notches");
                let typed = typed.and_then(|t| t.trim().parse::<i16>().ok());
                (direction.is_some() || typed.is_some()).then(|| {
                    let (_, x, y) = SCROLLS[direction.unwrap_or(now)];
                    let n = typed.unwrap_or(amount.min(100) as i16).clamp(1, 100);
                    MouseScroll {
                        dx: x * n,
                        dy: y * n,
                    }
                })
            }
            DelayMs { ms } => {
                let unit = RectF {
                    left: left.right + 6.0,
                    ..area
                };
                ui.text(unit, "milliseconds", F::Small, COLOR_TEXT_TERTIARY, Left);
                let typed = ui.field(id, left, &ms.to_string(), "100")?;
                let ms = typed.trim().parse::<u32>().ok()?.min(MAX_DELAY_MS);
                Some(DelayMs { ms })
            }
            TextPaste { text } => {
                let text = ui.field(id, area, text, "Text")?;
                Some(TextPaste { text })
            }
            LaunchApp { program, args } => {
                let browse = RectF {
                    left: area.right - 28.0,
                    ..area
                };
                if ui.icon_button(browse, icon::FOLDER, Style::Quiet) {
                    let purpose = FilePurpose::StepProgram(at.clone());
                    self.pick_file(FileKind::OpenProgram, "", purpose);
                }
                let right = RectF {
                    right: browse.left - 4.0,
                    ..right
                };
                let new_program = ui.field(id, left, program, "Program");
                let new_args = ui.field(second, right, &join_args(args), "Arguments");
                (new_program.is_some() || new_args.is_some()).then(|| LaunchApp {
                    program: new_program.unwrap_or_else(|| program.clone()),
                    args: new_args.map_or_else(|| args.clone(), |text| split_args(&text)),
                })
            }
            OpenUrl { url } => {
                let url = ui.field(id, area, url, "https://")?;
                Some(OpenUrl {
                    url: url.trim().to_owned(),
                })
            }
            Media { action } => {
                let names = MEDIA.map(MediaAction::label);
                let i = choose(ui, id, area, &names, action.label())?;
                Some(Media { action: MEDIA[i] })
            }
            System { action } => {
                let actions = system_actions();
                let names: Vec<_> = actions.iter().map(|a| a.label()).collect();
                let i = choose(ui, id, area, &names, action.label())?;
                Some(System { action: actions[i] })
            }
            Device { action } => {
                let label = |action: &DeviceControlAction| {
                    let action = action.clone();
                    RemapAction::Device { action }.short_label()
                };
                let names = DEVICE_ACTIONS.each_ref().map(label);
                let names = names.each_ref().map(String::as_str);
                let i = choose(ui, id, area, &names, &label(action))?;
                Some(Device {
                    action: DEVICE_ACTIONS[i].clone(),
                })
            }
            HapticPulse { waveform } => {
                let waveforms = HapticWaveform::all_presets();
                let names: Vec<_> = waveforms.iter().map(|w| w.label()).collect();
                let i = choose(ui, id, area, &names, waveform.label())?;
                Some(HapticPulse {
                    waveform: waveforms[i],
                })
            }
            SwitchProfile { profile } => {
                let names: Vec<_> = config.app_profiles.iter().map(|p| &*p.name).collect();
                let i = choose(ui, id, area, &names, profile)?;
                Some(SwitchProfile {
                    profile: names[i].to_owned(),
                })
            }
            LightingPreset {
                effect,
                rgb,
                brightness,
            } => {
                let names = EFFECTS.map(RgbEffectKind::label);
                let new_effect = choose(ui, id, left, &names, effect.label());
                let typed = ui.field(second, right, &hex_color(*rgb), "#RRGGBB");
                let new_rgb = typed.and_then(|t| parse_hex_color(&t));
                (new_effect.is_some() || new_rgb.is_some()).then(|| LightingPreset {
                    effect: new_effect.map_or(*effect, |i| EFFECTS[i]),
                    rgb: new_rgb.unwrap_or(*rgb),
                    brightness: *brightness,
                })
            }
        }
    }

    fn key_button(&mut self, ui: &mut Ui, at: &StepRef, area: RectF, label: String) {
        let waiting = self.capture.as_ref() == Some(&Capture::Step(at.clone()));
        let (label, style) = if waiting {
            ("Press the keys, or Esc".to_owned(), Style::Primary)
        } else {
            (label, Style::Normal)
        };
        if ui.button(area, &label, style) {
            self.capture = (!waiting).then(|| Capture::Step(at.clone()));
        }
    }
}

/// Menu of fixed names.
fn choose(ui: &mut Ui, id: Id, rect: RectF, names: &[&str], now: &str) -> Option<usize> {
    let current = names.iter().position(|n| *n == now);
    let items = || names.iter().map(|n| (*n).to_owned()).collect();
    ui.select(id, rect, now, current, items)
}

/// Selectable line of a list card, with a smaller second line.
pub(super) fn list_row(ui: &mut Ui, list: &mut Card, title: &str, sub: &str, active: bool) -> bool {
    let row = list.row(46.0);
    let row = RectF::new(row.left - 8.0, row.top, row.right + 8.0, row.bottom - 3.0);
    let clicked = ui.clicked(row);
    if active {
        ui.cv.fill_rounded_rect(row, 9.0, COLOR_ACCENT_SOFT);
    } else if ui.hovered(row) {
        ui.cv.fill_rounded_rect(row, 9.0, COLOR_SURFACE_RAISED);
    }
    let text = row.inset(10.0, 0.0);
    let top = RectF::xywh(text.left, row.top + 3.0, text.width(), 20.0);
    ui.text(top, title, F::Body, COLOR_TEXT_PRIMARY, Left);
    let bottom = RectF::xywh(text.left, row.top + 21.0, text.width(), 18.0);
    ui.text(bottom, sub, F::Small, COLOR_TEXT_TERTIARY, Left);
    clicked
}
