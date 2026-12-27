//! Fields for actions that have details: scripts, web requests, text, lists of steps and so on.

use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures,
    SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

use super::picker::{chord_text, join_args, split_args, toggle_modifier, Picker, MODIFIERS};
use super::settings::web_address;
use super::*;
use crate::remap::{parse_key_name, smart_action_presets};
use crate::types::{
    AiPromptAction, ClickCount, HttpMethod, MouseButtonKind, MouseMoveMode, MultiToggleState,
    SmartAction, SmartActionStep, SystemControlAction, WidgetAction, WindowsSettingPage,
};

const MAX_STEPS: usize = 24;
const STATES: std::ops::RangeInclusive<usize> = 2..=6;
const DAY_SECS: i64 = 86_400;

const FOLDERS: [(&str, GUID); 4] = [
    ("Desktop", FOLDERID_Desktop),
    ("Documents", FOLDERID_Documents),
    ("Downloads", FOLDERID_Downloads),
    ("Pictures", FOLDERID_Pictures),
];
/// Characters that no key types: em dash, bullet, ellipsis, arrows, check mark and others.
const CHARACTERS: [char; 10] = [
    '\u{2014}', '\u{2022}', '\u{2026}', '\u{2190}', '\u{2192}', '\u{2713}', '\u{20AC}', '\u{B0}',
    '\u{D7}', '\u{A9}',
];
const LANGUAGES: [&str; 6] = ["English", "Spanish", "French", "German", "Hindi", "Japanese"];
const BUTTONS: [MouseButtonKind; 5] = [
    MouseButtonKind::Left,
    MouseButtonKind::Right,
    MouseButtonKind::Middle,
    MouseButtonKind::Back,
    MouseButtonKind::Forward,
];

/// An action inside the one that is being set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    /// A step of a multi-action. The index after the last one adds a step.
    Step(usize),
    /// What a state of a toggle does.
    State(usize),
    /// What runs after a delay.
    Timed,
}

impl Picker {
    /// Name of a part and the action that it has now.
    pub fn part(&self, part: Part) -> (String, RemapAction) {
        let action = match (self.draft.as_ref(), part) {
            (Some(RemapAction::MultiAction { steps, .. }), Part::Step(i)) => steps.get(i),
            (Some(RemapAction::MultiToggle { states, .. }), Part::State(i)) => {
                states.get(i).map(|state| &state.action)
            }
            (Some(RemapAction::DelayedAction { action, .. }), Part::Timed) => Some(&**action),
            _ => None,
        };
        let title = match part {
            Part::Step(i) => format!("step {}", i + 1),
            Part::State(i) => format!("state {}", i + 1),
            Part::Timed => "the timer".to_owned(),
        };
        (title, action.cloned().unwrap_or(RemapAction::Disabled))
    }

    pub fn set_part(&mut self, part: Part, chosen: RemapAction) {
        match (self.draft.as_mut(), part) {
            (Some(RemapAction::MultiAction { steps, .. }), Part::Step(i)) => match steps.get_mut(i) {
                Some(step) => *step = chosen,
                None => steps.push(chosen),
            },
            (Some(RemapAction::MultiToggle { states, .. }), Part::State(i)) => {
                if let Some(state) = states.get_mut(i) {
                    state.action = chosen;
                }
            }
            (Some(RemapAction::DelayedAction { action, .. }), Part::Timed) => **action = chosen,
            _ => {}
        }
    }

    /// Fills in a file that was chosen in a dialog.
    pub fn set_file(&mut self, path: PathBuf) {
        let chosen = path.to_string_lossy().into_owned();
        match &mut self.draft {
            Some(RemapAction::LaunchCommand { program, .. }) => *program = chosen,
            Some(RemapAction::OpenPath { path } | RemapAction::PlaySound { path }) => {
                *path = chosen;
            }
            Some(RemapAction::RunShell { shell, .. }) => *shell = chosen,
            _ => {}
        }
    }
}

/// A toggle keeps its state under this ID, so no two toggles may share one.
pub(super) fn new_toggle_id() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    format!("toggle-{:x}", now.unwrap_or_default().as_micros())
}

pub(super) fn has_editor(action: &RemapAction) -> bool {
    use RemapAction::*;
    match action {
        KeyChord { .. }
        | TextMacro { .. }
        | PasteUnicode { .. }
        | LaunchCommand { .. }
        | OpenPath { .. }
        | OpenUrl { .. }
        | PlaySound { .. }
        | MouseClick { .. }
        | MouseScrollAction { .. }
        | MouseMove { .. }
        | RunShell { .. }
        | HttpWebhook { .. }
        | MultiAction { .. }
        | MultiToggle { .. }
        | DelayedAction { .. }
        | ShowToast { .. } => true,
        WindowsSetting { page } => matches!(page, WindowsSettingPage::Custom(_)),
        Widget { action } => matches!(action, WidgetAction::TimerStart { .. }),
        Device { action } => matches!(action, DeviceControlAction::SetDpi(_)),
        SystemControl { action } => matches!(
            action,
            SystemControlAction::BrightnessSet(_) | SystemControlAction::VolumeSet(_)
        ),
        AiAction { action } => matches!(
            action,
            AiPromptAction::TranslateClipboard { .. } | AiPromptAction::CustomPrompt { .. }
        ),
        _ => false,
    }
}

/// Name of a kind of action with details.
pub(super) fn editor_title(action: &RemapAction) -> &'static str {
    use RemapAction::*;
    match action {
        KeyChord { .. } => "Keyboard shortcut",
        TextMacro { .. } => "Paste text",
        PasteUnicode { .. } => "Paste a character",
        LaunchCommand { .. } => "Open a program",
        OpenPath { .. } => "Open a file or folder",
        OpenUrl { .. } => "Open a website",
        PlaySound { .. } => "Play a sound",
        MouseClick { .. } => "Mouse click",
        MouseScrollAction { .. } => "Mouse scroll",
        MouseMove { .. } => "Move the pointer",
        RunShell { .. } => "Run a script",
        HttpWebhook { .. } => "Web request",
        MultiAction { .. } => "Multi-Action",
        MultiToggle { .. } => "Multi-Toggle",
        DelayedAction { .. } => "Delayed or repeating action",
        ShowToast { .. } => "Notification",
        WindowsSetting { .. } => "Page of the Windows settings",
        Widget { .. } => "Countdown timer",
        Device { .. } => "Pointer speed",
        SystemControl { action } => match action {
            SystemControlAction::BrightnessSet(_) => "Screen brightness",
            _ => "System volume",
        },
        AiAction { .. } => "AI Assistant",
        _ => "Action",
    }
}

/// What is still missing before the action can run.
fn missing(action: &RemapAction) -> Option<&'static str> {
    use RemapAction::*;
    let empty = |text: &str| text.trim().is_empty();
    match action {
        KeyChord { key, .. } if key.is_empty() => Some("Set a shortcut first."),
        TextMacro { text } if text.is_empty() => Some("Enter the text first."),
        PasteUnicode { codepoint } if char::from_u32(*codepoint).is_none_or(char::is_control) => {
            Some("There is no such character.")
        }
        LaunchCommand { program, .. } if empty(program) => Some("Choose a program first."),
        OpenPath { path } if empty(path) => Some("Choose a file or folder first."),
        OpenUrl { url } | HttpWebhook { url, .. } if web_address(url).is_none() => {
            Some("Enter a web address first.")
        }
        MouseScrollAction { dx: 0, dy: 0 } => Some("Enter a distance first."),
        RunShell { command, shell, .. } => {
            let text = "Enter the command and the program that runs it.";
            (empty(command) || empty(shell)).then_some(text)
        }
        MultiAction { steps, .. } if steps.is_empty() => Some("Add a step first."),
        DelayedAction { action, .. } if **action == Disabled => Some("Choose an action first."),
        ShowToast { title, message } if empty(title) && empty(message) => {
            Some("Enter a text first.")
        }
        WindowsSetting { page } if empty(&page.uri().replacen("ms-settings:", "", 1)) => {
            Some("Enter the address of the page first.")
        }
        AiAction { action } => match action {
            AiPromptAction::TranslateClipboard { language } if empty(language) => {
                Some("Enter a language first.")
            }
            AiPromptAction::CustomPrompt { prompt } if empty(prompt) => {
                Some("Enter a prompt first.")
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether a click on "Try it" is harmless and can work. Actions that end the session or delete
/// files are left out, and so are those that only make sense while a button is held.
pub(super) fn can_try(config: &AppConfig, action: &RemapAction) -> bool {
    is_harmless(config, action, 0)
}

fn is_harmless(config: &AppConfig, action: &RemapAction, depth: u8) -> bool {
    use RemapAction::*;
    // As deep as the actions run inside each other.
    if depth > 6 {
        return false;
    }
    let inner = |action: &RemapAction| is_harmless(config, action, depth + 1);
    match action {
        Passthrough | Disabled | Gesture { .. } | GShiftHold | DpiShiftHold => false,
        SystemControl { action } => !matches!(
            action,
            SystemControlAction::Shutdown
                | SystemControlAction::Restart
                | SystemControlAction::SignOut
                | SystemControlAction::Sleep
                | SystemControlAction::Hibernate
                | SystemControlAction::EmptyRecycleBin
                | SystemControlAction::WindowClose
        ),
        MultiAction { steps, .. } => !steps.is_empty() && steps.iter().all(inner),
        // A state may do nothing on purpose.
        MultiToggle { states, .. } => {
            let mut actions = states.iter().map(|state| &state.action);
            actions.all(|action| *action == Disabled || inner(action))
        }
        // A repeating action would need a button that stops it.
        DelayedAction { action, repeat, .. } => !repeat && inner(action),
        SmartAction { id } => {
            let presets = smart_action_presets();
            let known = config.smart_action(id);
            let known = known.or_else(|| presets.iter().find(|a| a.id == *id));
            known.is_some_and(|smart| steps_are_harmless(config, smart, depth + 1))
        }
        CustomAdjustment { id, step } => {
            let known = config.custom_adjustments.iter().find(|a| a.id == *id);
            let action = known.and_then(|a| match step.signum() {
                1 => Some(&a.cw_action),
                -1 => Some(&a.ccw_action),
                _ => a.press_action.as_ref(),
            });
            action.is_some_and(|action| inner(action))
        }
        action => missing(action).is_none(),
    }
}

/// [`can_try`] for a smart action that may not be saved yet.
pub(super) fn steps_are_harmless(config: &AppConfig, smart: &SmartAction, depth: u8) -> bool {
    let mut steps = smart.steps.iter().chain(&smart.on_release_steps);
    steps.all(|step| match step {
        SmartActionStep::Action { action } => is_harmless(config, action, depth),
        _ => true,
    })
}

/// Reads `U+2014`, `0x2014`, `2014` or the character itself.
fn parse_character(typed: &str) -> Option<u32> {
    let typed = typed.trim();
    let mut chars = typed.chars();
    if let (Some(only), None) = (chars.next(), chars.next()) {
        return Some(only.into());
    }
    let digits = ["U+", "u+", "0x", "0X", "\\u"];
    let digits = digits.iter().find_map(|prefix| typed.strip_prefix(prefix)).unwrap_or(typed);
    let code = u32::from_str_radix(digits, 16).ok()?;
    char::from_u32(code).map(u32::from)
}

/// Splits a duration into the largest unit that fits it exactly.
pub(super) fn duration_text(seconds: u32) -> String {
    match seconds {
        s if s >= 3600 && s % 3600 == 0 => format!("{} h", s / 3600),
        s if s >= 60 && s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// Reads `90`, `90 s`, `25 min`, `25m` or `2 h` as seconds.
pub(super) fn parse_duration(typed: &str) -> Option<u32> {
    let typed = typed.trim().to_lowercase();
    let split = typed.find(|c: char| !c.is_ascii_digit()).unwrap_or(typed.len());
    let (number, unit) = typed.split_at(split);
    let factor = match unit.trim() {
        "" | "s" | "sec" | "seconds" => 1,
        "m" | "min" | "minutes" => 60,
        "h" | "hours" => 3600,
        _ => return None,
    };
    number.parse::<u32>().ok()?.checked_mul(factor)
}

fn known_folder(id: &GUID) -> Option<String> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        text
    }
}

/// Whole number in a field of its own.
fn number_row(
    ui: &mut Ui,
    card: &mut Card,
    id: usize,
    title: &str,
    value: i64,
    (min, max): (i64, i64),
) -> Option<i64> {
    let control = ui.label(card, title, "", 120.0);
    let typed = ui.field(Id("edit-number", id), control, &value.to_string(), "0")?;
    let typed = typed.trim().parse::<i64>().ok()?;
    Some(typed.clamp(min, max))
}

/// Length of time in a field that also takes minutes and hours.
pub(super) fn duration_row(
    ui: &mut Ui,
    card: &mut Card,
    id: Id,
    title: &str,
    seconds: u32,
) -> Option<u32> {
    let control = ui.label(card, title, "For example 90 s, 25 min or 2 h", 120.0);
    let typed = ui.field(id, control, &duration_text(seconds), "10 min")?;
    Some(parse_duration(&typed)?.clamp(1, DAY_SECS as u32))
}

fn text_row(ui: &mut Ui, card: &mut Card, id: usize, title: &str, text: &mut String, hint: &str) {
    let control = ui.label(card, title, "", card.w * 0.7);
    if let Some(typed) = ui.field(Id("edit-text", id), control, text, hint) {
        *text = typed;
    }
}

fn percent_row(ui: &mut Ui, card: &mut Card, title: &str, value: &mut u8) {
    let show = |v: f32| format!("{v:.0}%");
    let now = f32::from(*value);
    if let Some(v) = ui.slider_row(card, Id("edit-percent", 0), title, now, (0.0, 100.0), show) {
        *value = v.round() as u8;
    }
}

/// Places the small buttons at the end of a line in a list.
fn tools(row: RectF, i: f32) -> RectF {
    RectF::xywh(row.right - 28.0 - i * 28.0, row.top + 5.0, 26.0, 26.0)
}

impl Studio {
    /// Shows the fields of `draft`. Returns the finished action, or the part to choose next.
    pub(super) fn action_editor(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        draft: &mut RemapAction,
    ) -> (Option<RemapAction>, Option<Part>) {
        use RemapAction::*;
        let mut part = None;
        match draft {
            KeyChord { modifiers, key } => self.chord_fields(ui, card, modifiers, key),
            TextMacro { text } => text_row(ui, card, 0, "Text", text, "Kind regards,"),
            PasteUnicode { codepoint } => self.character_fields(ui, card, codepoint),
            LaunchCommand { program, args } => {
                text_row(ui, card, 0, "Program", program, "notepad.exe or a full path");
                let mut joined = join_args(args);
                text_row(ui, card, 1, "Arguments", &mut joined, "Optional");
                *args = split_args(&joined);
                self.browse_row(ui, card, &[("Browse", FileKind::OpenProgram)]);
            }
            OpenPath { path } => {
                text_row(ui, card, 0, "File or folder", path, "C:\\Projects");
                // Explorer copies paths in quotation marks.
                *path = path.trim().trim_matches('"').to_owned();
                let kinds = [("Choose a file", FileKind::OpenAny), ("Choose a folder", FileKind::OpenFolder)];
                self.browse_row(ui, card, &kinds);
                ui.note(card, "Or one of your folders");
                if let Some(i) = ui.pills(card, &FOLDERS.map(|(name, _)| (name, false))) {
                    match known_folder(&FOLDERS[i].1) {
                        Some(folder) => *path = folder,
                        None => self.notice("Windows does not know this folder"),
                    }
                }
            }
            OpenUrl { url } => web_row(ui, card, url),
            PlaySound { path } => {
                text_row(ui, card, 0, "Sound file", path, "Empty plays a chime");
                *path = path.trim().trim_matches('"').to_owned();
                self.browse_row(ui, card, &[("Browse", FileKind::OpenSound)]);
                ui.note(card, "Files of the type .wav can be played.");
            }
            MouseClick {
                button,
                clicks,
                x,
                y,
            } => {
                let labels = BUTTONS.map(|b| (b.label(), b == *button));
                if let Some(i) = ui.pills(card, &labels) {
                    *button = BUTTONS[i];
                }
                let counts = [ClickCount::Single, ClickCount::Double, ClickCount::Triple];
                let names = ["Once", "Twice", "Three times"];
                let row = card.row(34.0);
                if let Some(i) = ui.segmented(row, &[0, 1, 2].map(|i| (names[i], counts[i] == *clicks)))
                {
                    *clicks = counts[i];
                }
                let fixed = x.is_some() || y.is_some();
                let sub = "Otherwise the click goes to where the pointer is.";
                if ui.toggle(card, "At a fixed place on the screen", sub, fixed) {
                    (*x, *y) = if fixed { (None, None) } else { (Some(0), Some(0)) };
                }
                if fixed {
                    let (mut left, mut top) = (x.unwrap_or(0), y.unwrap_or(0));
                    place_rows(ui, card, &mut left, &mut top);
                    (*x, *y) = (Some(left), Some(top));
                }
            }
            MouseScrollAction { dx, dy } => {
                let range = (-100, 100);
                if let Some(v) = number_row(ui, card, 0, "Up (minus: down)", (*dy).into(), range) {
                    *dy = v as i16;
                }
                if let Some(v) = number_row(ui, card, 1, "Right (minus: left)", (*dx).into(), range) {
                    *dx = v as i16;
                }
                ui.note(card, "Measured in notches of the wheel.");
            }
            MouseMove { mode, x, y } => {
                let absolute = *mode == MouseMoveMode::Absolute;
                let row = card.row(34.0);
                let options = [("By a distance", !absolute), ("To a place", absolute)];
                if let Some(i) = ui.segmented(row, &options) {
                    *mode = [MouseMoveMode::Relative, MouseMoveMode::Absolute][i];
                }
                card.y += 6.0;
                place_rows(ui, card, x, y);
            }
            RunShell {
                command,
                shell,
                hidden,
                copy_output,
            } => self.script_fields(ui, card, command, shell, hidden, copy_output),
            HttpWebhook {
                method,
                url,
                body,
                copy_response,
            } => {
                let row = card.row(34.0);
                let methods = [
                    HttpMethod::Post,
                    HttpMethod::Get,
                    HttpMethod::Put,
                    HttpMethod::Patch,
                    HttpMethod::Delete,
                ];
                let options = methods.map(|m| (m.as_str(), m == *method));
                if let Some(i) = ui.segmented(row, &options) {
                    *method = methods[i];
                }
                card.y += 6.0;
                web_row(ui, card, url);
                if *method != HttpMethod::Get {
                    text_row(ui, card, 1, "Content", body, "{\"text\": \"{{clipboard}}\"}");
                    ui.note(card, "{{clipboard}} stands for the text on the clipboard.");
                }
                if ui.toggle(card, "Copy the answer", "", *copy_response) {
                    *copy_response = !*copy_response;
                }
            }
            ShowToast { title, message } => {
                text_row(ui, card, 0, "Title", title, "Reminder");
                text_row(ui, card, 1, "Message", message, "Time for a break");
            }
            WindowsSetting { page } => {
                let mut uri = match &*page {
                    WindowsSettingPage::Custom(uri) => uri.clone(),
                    known => known.uri(),
                };
                text_row(ui, card, 0, "Address", &mut uri, "ms-settings:network-proxy");
                uri.retain(|c| !c.is_whitespace());
                *page = WindowsSettingPage::Custom(uri);
                let text = "Every page of the Windows settings has an address that starts with \
                            ms-settings:";
                ui.note(card, text);
            }
            Widget {
                action: WidgetAction::TimerStart { seconds, label },
            } => {
                let id = Id("edit-duration", 0);
                if let Some(typed) = duration_row(ui, card, id, "Runs for", *seconds) {
                    *seconds = typed;
                }
                let minutes = [1, 5, 10, 15, 25, 45, 60];
                let names = minutes.map(|m| format!("{m} min"));
                let options = [0, 1, 2, 3, 4, 5, 6].map(|i| (&*names[i], *seconds == minutes[i] * 60));
                if let Some(i) = ui.pills(card, &options) {
                    *seconds = minutes[i] * 60;
                }
                text_row(ui, card, 0, "Name", label, "Focus");
            }
            Device {
                action: DeviceControlAction::SetDpi(dpi),
            } => {
                let range = (100, 44_000);
                if let Some(v) = number_row(ui, card, 0, "Speed in DPI", (*dpi).into(), range) {
                    *dpi = v as u16;
                }
            }
            SystemControl { action } => match action {
                SystemControlAction::BrightnessSet(v) => percent_row(ui, card, "Brightness", v),
                SystemControlAction::VolumeSet(v) => percent_row(ui, card, "Volume", v),
                _ => {}
            },
            AiAction { action } => {
                match action {
                    AiPromptAction::TranslateClipboard { language } => {
                        text_row(ui, card, 0, "Language", language, "English");
                        let options = LANGUAGES.map(|name| (name, name == language.as_str()));
                        if let Some(i) = ui.pills(card, &options) {
                            *language = LANGUAGES[i].to_owned();
                        }
                    }
                    AiPromptAction::CustomPrompt { prompt } => {
                        let hint = "Turn this into a list";
                        text_row(ui, card, 0, "Prompt", prompt, hint);
                    }
                    _ => {}
                }
                let text = "Works on the text on the clipboard. The service that answers is chosen \
                            in the settings.";
                ui.note(card, text);
            }
            MultiAction {
                name,
                steps,
                delay_ms,
            } => {
                text_row(ui, card, 0, "Name", name, "Optional");
                part = self.step_list(ui, card, steps);
                let pause = i64::from(*delay_ms);
                let title = "Pause between steps in milliseconds";
                if let Some(v) = number_row(ui, card, 1, title, pause, (0, 60_000)) {
                    *delay_ms = v as u32;
                }
            }
            MultiToggle { name, states, .. } => {
                text_row(ui, card, 0, "Name", name, "Optional");
                ui.note(card, "Every press goes on to the next state and runs its action.");
                part = self.state_list(ui, card, states);
            }
            DelayedAction {
                delay_secs,
                action,
                repeat,
            } => {
                let row = card.row(34.0);
                let options = [("Once, after a delay", !*repeat), ("Again and again", *repeat)];
                if let Some(i) = ui.segmented(row, &options) {
                    *repeat = i == 1;
                }
                card.y += 6.0;
                let title = if *repeat { "Every" } else { "After" };
                let id = Id("edit-duration", 0);
                if let Some(typed) = duration_row(ui, card, id, title, *delay_secs) {
                    *delay_secs = typed;
                }
                let control = ui.label(card, "Action", "", card.w * 0.7);
                let label = action_label(&self.data.config, action);
                if ui.button(control, &label, Style::Normal) {
                    part = Some(Part::Timed);
                }
                if *repeat {
                    ui.note(card, "The next press stops it.");
                }
            }
            _ => {}
        }

        let missing = missing(draft);
        card.y += 6.0;
        let row = card.row(34.0);
        let assign = RectF::xywh(row.right - 130.0, row.top + 2.0, 130.0, 32.0);
        let mut chosen = None;
        if let Some(text) = missing {
            ui.text(row, text, F::Small, COLOR_TEXT_TERTIARY, Right);
        } else if ui.button(assign, "Assign", Style::Primary) {
            chosen = Some(finished(draft));
        }
        let try_it = RectF::xywh(row.left, assign.top, 90.0, 32.0);
        if missing.is_none() && can_try(&self.data.config, draft) && ui.button(try_it, "Try it", Style::Normal) {
            self.outbox.push(DeckEvent::Run(finished(draft)));
        }
        (chosen, part)
    }

    /// Buttons that open a dialog. The choice comes back through [`Picker::set_file`].
    fn browse_row(&mut self, ui: &mut Ui, card: &mut Card, kinds: &[(&str, FileKind)]) {
        let row = card.row(38.0);
        for (i, (label, kind)) in kinds.iter().rev().enumerate() {
            let left = row.right - 130.0 - i as f32 * 138.0;
            let browse = RectF::xywh(left, row.top + 2.0, 130.0, 30.0);
            if ui.button(browse, label, Style::Normal) {
                self.pick_file(*kind, "", FilePurpose::PickerFile);
            }
        }
    }

    fn chord_fields(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        modifiers: &mut Vec<KeyMod>,
        key: &mut String,
    ) {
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
        } else if key.is_empty() {
            ("Click here, then press a shortcut".to_owned(), COLOR_TEXT_TERTIARY)
        } else {
            (chord_text(modifiers, key), COLOR_TEXT_PRIMARY)
        };
        ui.text(area, &text, F::Heading, color, Center);

        let options = MODIFIERS.map(|(m, name)| (name, modifiers.contains(&m)));
        if let Some(i) = ui.pills(card, &options) {
            toggle_modifier(modifiers, MODIFIERS[i].0);
        }
        let hint = "A, F13, Tab, PageUp";
        if let Some(typed) = ui.field_row(card, Id("edit-key", 0), "Key", key, hint) {
            match parse_key_name(&typed) {
                Some(name) => *key = name,
                None => self.notice(format!("There is no key called \"{}\"", typed.trim())),
            }
        }
        let note = "Windows handles shortcuts with the Windows key itself, so choose Win above \
                    and type the key instead of pressing them.";
        ui.note(card, note);
    }

    fn character_fields(&mut self, ui: &mut Ui, card: &mut Card, codepoint: &mut u32) {
        let row = card.row(72.0);
        let preview = RectF::xywh(row.left, row.top, 64.0, 64.0);
        ui.cv.fill_rounded_rect(preview, 11.0, COLOR_BG);
        ui.cv.stroke_rounded_rect(preview, 11.0, 1.2, COLOR_BORDER);
        let shown = char::from_u32(*codepoint).filter(|c| !c.is_control());
        let shown = shown.map(String::from).unwrap_or_default();
        ui.text(preview, &shown, F::Big, COLOR_TEXT_PRIMARY, Center);
        let field = RectF::xywh(preview.right + 14.0, row.top + 17.0, 170.0, 30.0);
        let value = format!("U+{:04X}", *codepoint);
        if let Some(typed) = ui.field(Id("edit-character", 0), field, &value, "U+2014") {
            match parse_character(&typed) {
                Some(code) => *codepoint = code,
                None => self.notice("Enter a character or its number, for example U+2014"),
            }
        }
        let names = CHARACTERS.map(String::from);
        let options: Vec<_> = names
            .iter()
            .zip(CHARACTERS)
            .map(|(name, c)| (name.as_str(), u32::from(c) == *codepoint))
            .collect();
        if let Some(i) = ui.pills(card, &options) {
            *codepoint = CHARACTERS[i].into();
        }
    }

    fn script_fields(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        command: &mut String,
        shell: &mut String,
        hidden: &mut bool,
        copy_output: &mut bool,
    ) {
        let kind = match shell.as_str() {
            "powershell" => 0,
            "cmd" => 1,
            _ => 2,
        };
        let row = card.row(34.0);
        let options = [("PowerShell", kind == 0), ("Command Prompt", kind == 1), ("Program", kind == 2)];
        if let Some(i) = ui.segmented(row, &options).filter(|i| *i != kind) {
            *shell = ["powershell", "cmd", ""][i].to_owned();
        }
        card.y += 6.0;
        if kind == 2 {
            text_row(ui, card, 1, "Program", shell, "C:\\Python\\python.exe");
            self.browse_row(ui, card, &[("Browse", FileKind::OpenProgram)]);
        }
        let (title, hint) = match kind {
            0 => ("Command", "Get-Date"),
            1 => ("Command", "echo Hello"),
            _ => ("Argument", "C:\\Scripts\\clean.py"),
        };
        text_row(ui, card, 0, title, command, hint);
        if ui.toggle(card, "Run without a window", "", *hidden) {
            *hidden = !*hidden;
        }
        let sub = "Puts what the script prints on the clipboard.";
        if ui.toggle(card, "Copy the output", sub, *copy_output) {
            *copy_output = !*copy_output;
        }
    }

    fn step_list(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        steps: &mut Vec<RemapAction>,
    ) -> Option<Part> {
        let mut part = None;
        let (mut swap, mut remove) = (None, None);
        let count = steps.len();
        for (i, step) in steps.iter().enumerate() {
            let row = card.row(40.0);
            let area = RectF {
                bottom: row.bottom - 4.0,
                ..row
            };
            ui.cv.fill_rounded_rect(area, 9.0, COLOR_SURFACE_RAISED);
            let number = RectF::xywh(area.left + 4.0, area.top, 26.0, area.height());
            ui.text(number, &(i + 1).to_string(), F::Mono, COLOR_TEXT_TERTIARY, Center);
            let change = RectF::new(number.right + 4.0, area.top + 4.0, area.right - 92.0, area.bottom - 4.0);
            let label = action_label(&self.data.config, step);
            if ui.button(change, &label, Style::Normal) {
                part = Some(Part::Step(i));
            }
            if i > 0 && ui.icon_button(tools(area, 2.0), icon::UP, Style::Quiet) {
                swap = Some(i - 1);
            }
            if i + 1 < count && ui.icon_button(tools(area, 1.0), icon::DOWN, Style::Quiet) {
                swap = Some(i);
            }
            if ui.icon_button(tools(area, 0.0), icon::DELETE, Style::Quiet) {
                remove = Some(i);
            }
        }
        if let Some(i) = swap {
            steps.swap(i, i + 1);
        }
        if let Some(i) = remove {
            steps.remove(i);
        }
        let row = card.row(42.0);
        let add = RectF::xywh(row.left, row.top + 4.0, 130.0, 30.0);
        if count < MAX_STEPS && ui.button(add, "Add step", Style::Normal) {
            part = Some(Part::Step(steps.len()));
        }
        part
    }

    fn state_list(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        states: &mut Vec<MultiToggleState>,
    ) -> Option<Part> {
        let mut part = None;
        let mut remove = None;
        let count = states.len();
        for (i, state) in states.iter_mut().enumerate() {
            let row = card.row(40.0);
            let area = RectF {
                bottom: row.bottom - 4.0,
                ..row
            };
            ui.cv.fill_rounded_rect(area, 9.0, COLOR_SURFACE_RAISED);
            let number = RectF::xywh(area.left + 4.0, area.top, 26.0, area.height());
            ui.text(number, &(i + 1).to_string(), F::Mono, COLOR_TEXT_TERTIARY, Center);
            let middle = area.top + 4.0;
            let name = RectF::xywh(number.right + 4.0, middle, area.width() * 0.32, area.height() - 8.0);
            if let Some(typed) = ui.field(Id("edit-state", i), name, &state.label, "Name") {
                state.label = typed.trim().to_owned();
            }
            let change = RectF::new(name.right + 8.0, middle, area.right - 36.0, name.bottom);
            let label = action_label(&self.data.config, &state.action);
            if ui.button(change, &label, Style::Normal) {
                part = Some(Part::State(i));
            }
            let can_remove = count > *STATES.start();
            if can_remove && ui.icon_button(tools(area, 0.0), icon::DELETE, Style::Quiet) {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            states.remove(i);
        }
        let row = card.row(42.0);
        let add = RectF::xywh(row.left, row.top + 4.0, 130.0, 30.0);
        if count < *STATES.end() && ui.button(add, "Add state", Style::Normal) {
            states.push(MultiToggleState {
                label: format!("State {}", states.len() + 1),
                action: RemapAction::Disabled,
                ..Default::default()
            });
        }
        part
    }
}

fn web_row(ui: &mut Ui, card: &mut Card, url: &mut String) {
    text_row(ui, card, 0, "Web address", url, "https://");
}

fn place_rows(ui: &mut Ui, card: &mut Card, x: &mut i32, y: &mut i32) {
    let range = (-32_000, 32_000);
    for (id, title, value) in [(0, "Right, in pixels", x), (1, "Down, in pixels", y)] {
        if let Some(typed) = number_row(ui, card, id, title, (*value).into(), range) {
            *value = typed as i32;
        }
    }
}

/// The action as it is stored. Web addresses may be typed without their beginning.
fn finished(draft: &RemapAction) -> RemapAction {
    let mut action = draft.clone();
    if let RemapAction::OpenUrl { url } | RemapAction::HttpWebhook { url, .. } = &mut action {
        *url = web_address(url).unwrap_or_default();
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_and_durations_are_read() {
        for typed in ["U+2014", "u+2014", "0x2014", " 2014 ", "\u{2014}"] {
            assert_eq!(parse_character(typed), Some(0x2014), "{typed}");
        }
        assert_eq!(parse_character("U+1F600"), Some(0x1F600));
        assert_eq!(parse_character("U+D800"), None);
        assert_eq!(parse_character("dash"), None);
        for (typed, seconds) in [("90", 90), ("90 s", 90), ("25 min", 1500), ("2h", 7200)] {
            assert_eq!(parse_duration(typed), Some(seconds), "{typed}");
            assert_eq!(parse_duration(&duration_text(seconds)), Some(seconds));
        }
        assert_eq!(parse_duration("soon"), None);
        assert_eq!(parse_duration("9999999 h"), None);
    }

    #[test]
    fn nothing_that_ends_the_session_can_be_tried() {
        let mut config = AppConfig::default();
        let control = |action| RemapAction::SystemControl { action };
        assert!(can_try(&config, &control(SystemControlAction::ToggleDarkMode)));
        for action in [
            SystemControlAction::Shutdown,
            SystemControlAction::Restart,
            SystemControlAction::SignOut,
            SystemControlAction::EmptyRecycleBin,
        ] {
            assert!(!can_try(&config, &control(action)));
            let steps = vec![RemapAction::ToggleMicMute, control(action)];
            let inside = RemapAction::DelayedAction {
                delay_secs: 1,
                repeat: false,
                action: Box::new(RemapAction::MultiAction {
                    name: String::new(),
                    steps,
                    delay_ms: 0,
                }),
            };
            assert!(!can_try(&config, &inside));
            config.smart_actions = vec![SmartAction {
                id: "a".into(),
                steps: vec![SmartActionStep::Action {
                    action: Box::new(control(action)),
                }],
                ..Default::default()
            }];
            assert!(!can_try(&config, &RemapAction::SmartAction { id: "a".into() }));
        }
        // An action that runs itself is not followed forever.
        config.smart_actions[0].steps = vec![SmartActionStep::Action {
            action: Box::new(RemapAction::SmartAction { id: "a".into() }),
        }];
        assert!(!can_try(&config, &RemapAction::SmartAction { id: "a".into() }));
    }
}
