//! Smart actions: named lists of steps, recorded or put together by hand, and what starts them.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use super::editor::{duration_row, duration_text, new_toggle_id, steps_are_harmless};
use super::haptics::WAVEFORMS;
use super::picker::{
    chord_text, join_args, split_args, system_actions, toggle_modifier, Picker, Target, MEDIA,
    MODIFIERS,
};
use super::*;
use crate::remap::smart_action_presets;
use crate::types::{
    ClipboardAction, HapticWaveform, MacroRepeatMode, MouseButtonKind, MultiToggleState, PressKind,
    RgbEffectKind, SmartAction, SmartActionStep, SmartActionTrigger, SystemControlAction,
    WidgetAction,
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
        Action { .. } => "Any action",
    }
}

/// One new step of every kind, in the order of the menu.
fn new_steps(config: &AppConfig) -> Vec<SmartActionStep> {
    use SmartActionStep::*;
    let key = || String::from("A");
    let profile = config.app_profiles.first().map(|p| p.name.clone());
    let mut steps = vec![
        Action {
            action: Box::default(),
        },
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

/// Starting points for new actions. Unlike presets, these are always copied before use.
fn templates() -> Vec<SmartAction> {
    use SmartActionStep::*;
    let keys = |modifiers: &[KeyMod], key: &str| KeyChord {
        modifiers: modifiers.to_vec(),
        key: key.into(),
    };
    let light = |effect, rgb, brightness| LightingPreset {
        effect,
        rgb,
        brightness,
    };
    let launch = |program: &str| LaunchApp {
        program: program.into(),
        args: Vec::new(),
    };
    let new = |name: &str, category: &str, steps| SmartAction {
        name: name.into(),
        category: category.into(),
        steps,
        ..Default::default()
    };
    let hotkey = |key: &str| SmartActionTrigger::Hotkey {
        modifiers: vec![KeyMod::Ctrl, KeyMod::Alt],
        key: key.into(),
    };
    let focus = |exe: &str| SmartActionTrigger::OnAppFocus { exe: exe.into() };
    let mute = || keys(&[KeyMod::Win, KeyMod::Alt], "K");
    let run = |action| Action {
        action: Box::new(action),
    };
    let system = |action| run(RemapAction::SystemControl { action });
    let state = |label: &str, rgb, steps: Vec<RemapAction>| MultiToggleState {
        label: label.into(),
        accent_rgb: Some(rgb),
        action: RemapAction::MultiAction {
            name: label.into(),
            steps,
            delay_ms: 200,
        },
        ..Default::default()
    };
    let volume = |percent| RemapAction::SystemControl {
        action: SystemControlAction::VolumeSet(percent),
    };
    let more = [
        new(
            "Search the Selection",
            "Browsing",
            vec![
                keys(&[KeyMod::Ctrl], "C"),
                DelayMs { ms: 120 },
                keys(&[KeyMod::Ctrl], "T"),
                DelayMs { ms: 250 },
                keys(&[KeyMod::Ctrl], "V"),
                keys(&[], "Enter"),
            ],
        ),
        new(
            "Duplicate Tab",
            "Browsing",
            vec![
                keys(&[KeyMod::Ctrl], "L"),
                DelayMs { ms: 80 },
                keys(&[KeyMod::Alt], "Enter"),
            ],
        ),
        new(
            "Format and Save",
            "Development",
            vec![
                keys(&[KeyMod::Shift, KeyMod::Alt], "F"),
                DelayMs { ms: 300 },
                keys(&[KeyMod::Ctrl], "S"),
            ],
        ),
        new(
            "Insert Signature",
            "Editing",
            vec![TextPaste {
                text: "Kind regards,".into(),
            }],
        ),
        new(
            "Browser on a New Desktop",
            "Windows",
            vec![
                keys(&[KeyMod::Ctrl, KeyMod::Win], "D"),
                DelayMs { ms: 400 },
                launch("msedge.exe"),
            ],
        ),
        SmartAction {
            trigger: hotkey("N"),
            ..new("Quick Note", "Productivity", vec![launch("notepad.exe")])
        },
        SmartAction {
            trigger: hotkey("L"),
            ..new(
                "Step Away",
                "Productivity",
                vec![
                    Media {
                        action: MediaAction::Stop,
                    },
                    System {
                        action: SysAction::LockWorkstation,
                    },
                ],
            )
        },
        SmartAction {
            trigger: focus("Spotify.exe"),
            ..new(
                "Music Lights",
                "Lighting",
                vec![light(RgbEffectKind::Breathing, [0x34, 0xC7, 0x59], 80)],
            )
        },
        SmartAction {
            trigger: focus("POWERPNT.EXE"),
            ..new(
                "Presentation Lights",
                "Lighting",
                vec![light(RgbEffectKind::Static, [0xFF, 0xFF, 0xFF], 20)],
            )
        },
        new(
            "Clean Up and Paste",
            "Editing",
            vec![
                run(RemapAction::Clipboard {
                    action: ClipboardAction::TrimWhitespace,
                }),
                DelayMs { ms: 80 },
                run(RemapAction::Clipboard {
                    action: ClipboardAction::PastePlainText,
                }),
            ],
        ),
        new(
            "Pomodoro 25 min",
            "Productivity",
            vec![
                run(RemapAction::Widget {
                    action: WidgetAction::TimerStart {
                        seconds: 25 * 60,
                        label: "Focus time is over".into(),
                    },
                }),
                run(RemapAction::ShowToast {
                    title: "Pomodoro".into(),
                    message: "25 minutes of focus start now.".into(),
                }),
            ],
        ),
        new(
            "Dark Mode and Lights",
            "Lighting",
            vec![
                system(SystemControlAction::ToggleDarkMode),
                light(RgbEffectKind::Static, [0x00, 0x47, 0xFF], 40),
            ],
        ),
        new(
            "Work or Game",
            "Productivity",
            vec![run(RemapAction::MultiToggle {
                id: new_toggle_id(),
                name: "Work or Game".into(),
                states: vec![
                    state("Game", [0xFF, 0x45, 0x3A], vec![RemapAction::ToggleGameMode, volume(70)]),
                    state("Work", [0x00, 0x47, 0xFF], vec![RemapAction::ToggleGameMode, volume(30)]),
                ],
            })],
        ),
        SmartAction {
            repeat_mode: MacroRepeatMode::Sequence,
            on_release_steps: vec![mute()],
            ..new("Unmute While Held", "Meetings", vec![mute()])
        },
        SmartAction {
            repeat_mode: MacroRepeatMode::Toggle,
            ..new(
                "Reading Scroll",
                "Browsing",
                vec![MouseScroll { dx: 0, dy: -1 }, DelayMs { ms: 900 }],
            )
        },
    ];
    smart_action_presets().into_iter().chain(more).collect()
}

/// Second line of an action in the list.
fn start_label(action: &SmartAction) -> String {
    match &action.trigger {
        SmartActionTrigger::Manual => action.repeat_mode.label().to_owned(),
        SmartActionTrigger::OnAppFocus { exe } if exe.is_empty() => "No program yet".to_owned(),
        SmartActionTrigger::OnAppFocus { exe } => format!("With {exe}"),
        SmartActionTrigger::Hotkey { key, .. } if key.is_empty() => "No shortcut yet".to_owned(),
        SmartActionTrigger::Hotkey { modifiers, key } => chord_text(modifiers, key),
        SmartActionTrigger::IntervalSecs { seconds } => format!("Every {}", duration_text(*seconds)),
    }
}

/// Whether a shortcut takes a key away that is needed for typing.
fn blocks_typing(modifiers: &[KeyMod], key: &str) -> bool {
    let is_function_key = key.starts_with('F') && key.len() > 1;
    !key.is_empty() && !is_function_key && modifiers.iter().all(|m| *m == KeyMod::Shift)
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

    /// Stores an action that was chosen for a step, or adds it when there is no such step yet.
    pub(super) fn set_step_action(&mut self, at: StepRef, action: RemapAction) {
        let step = SmartActionStep::Action {
            action: Box::new(action),
        };
        self.edit_steps(&at.action, at.on_release, move |steps| {
            match steps.get_mut(at.index) {
                Some(slot) => *slot = step,
                None => steps.push(step),
            }
        });
    }

    fn choose_step_action(&mut self, at: &StepRef, current: &RemapAction) {
        let title = format!("step {}", at.index + 1);
        self.stop_recording();
        self.capture = None;
        self.picker = Some(Picker::new(Target::Step(at.clone()), &title, current));
        self.scroll = 0.0;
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

    pub(super) fn set_trigger_program(&mut self, id: &str, exe: String) {
        self.edit_action(id, move |a| {
            a.trigger = SmartActionTrigger::OnAppFocus { exe };
        });
    }

    pub(super) fn set_hotkey(&mut self, id: &str, modifiers: Vec<KeyMod>, key: String) {
        self.edit_action(id, move |a| {
            a.trigger = SmartActionTrigger::Hotkey { modifiers, key };
        });
    }

    pub(super) fn start_recording(&mut self, id: &str, on_release: bool) {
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

    fn add_action(&mut self, mut action: SmartAction) -> String {
        let id = free_id(&self.data.config);
        action.id = id.clone();
        self.smart_id = Some(id.clone());
        self.smart_release = false;
        self.edit(move |config| config.smart_actions.push(action));
        id
    }

    /// Adds an action without steps and returns its ID.
    pub(super) fn new_smart_action(&mut self, name: &str) -> String {
        self.add_action(SmartAction {
            name: name.to_owned(),
            category: "Custom".to_owned(),
            ..Default::default()
        })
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
            if list_row(ui, &mut list, &item.name, &start_label(item), active) {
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
            self.new_smart_action("New action");
        }
        let row = list.row(40.0);
        let menu = RectF::new(row.left, row.top + 8.0, row.right, row.bottom);
        let names = || templates().into_iter().map(|t| t.name).collect();
        if let Some(i) = ui.select(Id("smart-preset", 0), menu, "From a template", None, names) {
            self.stop_recording();
            self.add_action(templates().swap_remove(i));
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
        let harmless = !action.steps.is_empty() && steps_are_harmless(config, action, 0);
        if harmless && ui.button(run, "Try it", Style::Normal) {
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
        let y = self.start_card(ui, action, index, (x, y, w));
        self.steps_card(ui, config, action, (x, y, w))
    }

    fn start_card(
        &mut self,
        ui: &mut Ui,
        action: &SmartAction,
        index: usize,
        (x, y, w): At,
    ) -> f32 {
        use SmartActionTrigger::*;
        let mut card = ui.card(Id("smart-trigger", 0), x, y, w, "Start");
        let row = card.row(34.0);
        let options = [
            ("Manual", action.trigger == Manual),
            ("On App Focus", matches!(action.trigger, OnAppFocus { .. })),
            ("Global Hotkey", matches!(action.trigger, Hotkey { .. })),
            ("On a Timer", matches!(action.trigger, IntervalSecs { .. })),
        ];
        let chosen = ui.segmented(row, &options);
        if let Some(i) = chosen.filter(|i| !options[*i].1) {
            self.capture = None;
            let trigger = match i {
                0 => Manual,
                1 => OnAppFocus { exe: String::new() },
                3 => IntervalSecs { seconds: 600 },
                _ => Hotkey {
                    modifiers: Vec::new(),
                    key: String::new(),
                },
            };
            self.edit_action(&action.id, move |a| a.trigger = trigger);
        }
        card.y += 8.0;
        match &action.trigger {
            Manual => {
                let text = "Runs from the button, key or ring bubble that it is assigned to.";
                ui.note(&mut card, text);
            }
            OnAppFocus { exe } => {
                let text = "Runs whenever a window of the program comes to the front, also when it \
                            has just started.";
                ui.note(&mut card, text);
                let id = Id("trigger-program", index);
                if let Some(typed) = ui.field_row(&mut card, id, "Program", exe, "Spotify.exe") {
                    self.set_trigger_program(&action.id, typed.trim().to_owned());
                }
                let row = card.row(40.0);
                let running = RectF::xywh(row.left, row.top + 4.0, 170.0, 30.0);
                if let Some(exe) = self.running_menu(ui, Id("trigger-running", 0), running) {
                    self.set_trigger_program(&action.id, exe);
                }
                let browse = RectF::xywh(running.right + 8.0, running.top, 90.0, 30.0);
                if ui.button(browse, "Browse", Style::Normal) {
                    let purpose = FilePurpose::TriggerProgram(action.id.clone());
                    self.pick_file(FileKind::OpenProgram, "", purpose);
                }
                if action.repeat_mode == MacroRepeatMode::RepeatWhileHolding {
                    ui.note(&mut card, "Runs once, because no button is held.");
                }
            }
            Hotkey { modifiers, key } => {
                let text = "Works in every program and comes before key assignments. For a \
                            shortcut with the Windows key, choose Win here instead of pressing it.";
                ui.note(&mut card, text);
                let waiting = self.capture == Some(Capture::Hotkey(action.id.clone()));
                let (label, style) = match (waiting, key.is_empty()) {
                    (true, _) => ("Press the keys, or Esc".to_owned(), Style::Primary),
                    (false, true) => ("Set a shortcut".to_owned(), Style::Primary),
                    (false, false) => (chord_text(modifiers, key), Style::Normal),
                };
                let row = card.row(42.0);
                let button = RectF::new(row.left, row.top, row.right, row.top + 32.0);
                if ui.button(button, &label, style) {
                    self.capture = (!waiting).then(|| Capture::Hotkey(action.id.clone()));
                }
                let options = MODIFIERS.map(|(m, name)| (name, modifiers.contains(&m)));
                if let Some(i) = ui.pills(&mut card, &options) {
                    let mut modifiers = modifiers.clone();
                    toggle_modifier(&mut modifiers, MODIFIERS[i].0);
                    self.set_hotkey(&action.id, modifiers, key.clone());
                }
                if blocks_typing(modifiers, key) {
                    let text = "You cannot type this key any more while the shortcut exists. Add \
                                Ctrl, Alt or Win to keep it.";
                    ui.note_colored(&mut card, text, COLOR_WARNING);
                }
            }
            IntervalSecs { seconds } => {
                ui.note(&mut card, "Runs again and again while LogiFeather is open.");
                let id = Id("trigger-seconds", index);
                if let Some(seconds) = duration_row(ui, &mut card, id, "Every", *seconds) {
                    self.edit_action(&action.id, move |a| a.trigger = IntervalSecs { seconds });
                }
                if action.repeat_mode == MacroRepeatMode::RepeatWhileHolding {
                    ui.note(&mut card, "Runs once each time, because no button is held.");
                }
            }
        }
        if action.trigger != Manual && !self.data.config.general.enable_remapping {
            let text = "Button assignments are turned off in the settings, so nothing starts by \
                        itself.";
            ui.note_colored(&mut card, text, COLOR_WARNING);
        }
        ui.end_card(card)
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
                if let SmartActionStep::Action { action: none } = &step {
                    let at = StepRef {
                        action: action.id.clone(),
                        on_release,
                        index: steps.len(),
                    };
                    self.choose_step_action(&at, none);
                } else {
                    self.edit_steps(&action.id, on_release, move |steps| steps.push(step));
                }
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
                let names = WAVEFORMS.map(HapticWaveform::label);
                let i = choose(ui, id, area, &names, waveform.label())?;
                Some(HapticPulse {
                    waveform: WAVEFORMS[i],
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
            Action { action } => {
                if ui.button(area, &action_label(config, action), Style::Normal) {
                    self.choose_step_action(at, action);
                }
                None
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remap::parse_key_name;

    #[test]
    fn templates_have_steps_that_work() {
        let templates = templates();
        assert!(templates.len() > smart_action_presets().len() + 9);
        for (i, action) in templates.iter().enumerate() {
            let name = &action.name;
            assert!(templates[..i].iter().all(|t| t.name != *name), "{name}");
            assert!(!action.steps.is_empty(), "{name}");
            for step in action.steps.iter().chain(&action.on_release_steps) {
                if let SmartActionStep::KeyChord { key, .. } = step {
                    assert!(parse_key_name(key).is_some(), "{name}: {key}");
                }
            }
            match &action.trigger {
                SmartActionTrigger::Manual => {}
                SmartActionTrigger::OnAppFocus { exe } => {
                    assert!(exe.to_ascii_lowercase().ends_with(".exe"), "{name}");
                }
                SmartActionTrigger::Hotkey { modifiers, key } => {
                    assert!(parse_key_name(key).is_some(), "{name}: {key}");
                    assert!(!blocks_typing(modifiers, key), "{name}");
                }
                SmartActionTrigger::IntervalSecs { seconds } => {
                    assert!(*seconds > 0, "{name}");
                }
            }
        }
    }

    #[test]
    fn warns_about_shortcuts_that_block_typing() {
        assert!(blocks_typing(&[], "A"));
        assert!(blocks_typing(&[KeyMod::Shift], "F"));
        assert!(!blocks_typing(&[], "F13"));
        assert!(!blocks_typing(&[KeyMod::Alt], "A"));
        assert!(!blocks_typing(&[], ""));
    }
}
