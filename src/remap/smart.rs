//! Runs smart actions. Each run has its own short-lived thread, and however it ends, every key and
//! mouse button it pressed is released again.

use super::{
    executor::{self, button_input, chord_inputs, input, media_key, parse_key, system_keys, tap},
    Shared, Source,
};
use crate::types::{MacroRepeatMode, MouseButtonKind, PressKind, SmartAction, SmartActionStep};
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY,
};

const MAX_STEPS: usize = 1000;
const MAX_DELAY: Duration = Duration::from_secs(10);
/// Keeps a repeating action without delays from flooding the system with input.
const LOOP_PAUSE: Duration = Duration::from_millis(10);
const MAX_RUNS: usize = 16;

/// How far the control that started a run has progressed. Later phases outrank earlier ones.
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
enum Phase {
    #[default]
    Held,
    Released,
    Cancelled,
}

#[derive(Default)]
struct Signal {
    phase: Mutex<Phase>,
    changed: Condvar,
}

impl Signal {
    fn advance(&self, to: Phase) {
        let mut phase = self.phase.lock().unwrap();
        if *phase < to {
            *phase = to;
            self.changed.notify_all();
        }
    }

    fn reached(&self, limit: Phase) -> bool {
        *self.phase.lock().unwrap() >= limit
    }

    /// Returns `false` as soon as `limit` is reached, without waiting for the rest of `time`.
    fn sleep(&self, time: Duration, limit: Phase) -> bool {
        let until = Instant::now() + time;
        let mut phase = self.phase.lock().unwrap();
        while *phase < limit {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            phase = self.changed.wait_timeout(phase, left).unwrap().0;
        }
        false
    }

    /// Returns `false` when the run was cancelled instead.
    fn wait_for_release(&self) -> bool {
        let mut phase = self.phase.lock().unwrap();
        while *phase == Phase::Held {
            phase = self.changed.wait(phase).unwrap();
        }
        *phase == Phase::Released
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum RunKey {
    /// Ends with the control that started it.
    Control(Source),
    /// Independent of a control: toggles, and actions started from a menu or gesture.
    Action(String),
}

#[derive(Default)]
pub(super) struct Runs {
    active: Mutex<BTreeMap<RunKey, Arc<Signal>>>,
    finished: Condvar,
}

impl Runs {
    pub fn cancel_all(&self) {
        for signal in self.active.lock().unwrap().values() {
            signal.advance(Phase::Cancelled);
        }
    }

    /// Gives cancelled runs a moment to release their keys before the process exits.
    pub fn wait_until_idle(&self, limit: Duration) {
        let active = self.active.lock().unwrap();
        let _ = self
            .finished
            .wait_timeout_while(active, limit, |a| !a.is_empty());
    }

    fn finish(&self, key: &RunKey) {
        self.active.lock().unwrap().remove(key);
        self.finished.notify_all();
    }
}

/// Starts `action`, or stops it when it is a toggle that is already running. `source` is the
/// control being held, if there is one.
pub(super) fn start(shared: &Arc<Shared>, source: Option<Source>, action: SmartAction) {
    start_nested(shared, source, action, 0)
}
pub(super) fn start_nested(
    shared: &Arc<Shared>,
    source: Option<Source>,
    mut action: SmartAction,
    depth: u8,
) {
    if depth > 6 {
        return;
    }
    let toggle = action.repeat_mode == MacroRepeatMode::Toggle;
    let signal = Arc::new(Signal::default());
    let key = match source {
        Some(source) if !toggle => RunKey::Control(source),
        _ => {
            // Nothing will be released later, so a single pass has to do.
            if action.repeat_mode == MacroRepeatMode::RepeatWhileHolding {
                action.repeat_mode = MacroRepeatMode::Once;
            }
            signal.advance(Phase::Released);
            RunKey::Action(action.id.clone())
        }
    };
    {
        let mut active = shared.runs.active.lock().unwrap();
        if let Some(running) = active.get(&key) {
            if toggle {
                running.advance(Phase::Cancelled);
            }
            return;
        }
        if active.len() >= MAX_RUNS {
            return;
        }
        active.insert(key.clone(), signal.clone());
    }
    let worker = {
        let (shared, key) = (shared.clone(), key.clone());
        move || {
            run(&action, &signal, &mut Live(&shared, depth));
            if !signal.reached(Phase::Cancelled) {
                executor::haptic(&shared, crate::types::HapticEvent::SmartActionDone);
            }
            shared.runs.finish(&key);
        }
    };
    if std::thread::Builder::new()
        .name("smart-action".into())
        .stack_size(128 * 1024)
        .spawn(worker)
        .is_err()
    {
        shared.runs.finish(&key);
    }
}

pub(super) fn release(shared: &Shared, source: Source) {
    let active = shared.runs.active.lock().unwrap();
    if let Some(signal) = active.get(&RunKey::Control(source)) {
        signal.advance(Phase::Released);
    }
}

/// Where a run sends its output; replaced in tests.
trait Sink {
    fn input(&mut self, events: &[INPUT]);
    /// Performs a step that is not plain keyboard or mouse input.
    fn effect(&mut self, step: &SmartActionStep);
}

struct Live<'a>(&'a Arc<Shared>, u8);

impl Sink for Live<'_> {
    fn input(&mut self, events: &[INPUT]) {
        executor::send(events)
    }
    fn effect(&mut self, step: &SmartActionStep) {
        executor::effect(self.0, step, self.1)
    }
}

#[derive(Default)]
struct Pressed {
    keys: Vec<VIRTUAL_KEY>,
    buttons: Vec<MouseButtonKind>,
}

impl Pressed {
    fn key(&mut self, key: &str, down: bool, sink: &mut impl Sink) {
        let Some(key) = parse_key(key) else { return };
        if self.keys.contains(&key) == down {
            return;
        }
        if down {
            self.keys.push(key);
        } else {
            self.keys.retain(|k| *k != key);
        }
        sink.input(&[key_input(key, down)]);
    }

    fn button(&mut self, button: MouseButtonKind, down: bool, sink: &mut impl Sink) {
        if self.buttons.contains(&button) == down {
            return;
        }
        if down {
            self.buttons.push(button);
        } else {
            self.buttons.retain(|b| *b != button);
        }
        sink.input(&[button_input(button, down)]);
    }

    fn release_all(&mut self, sink: &mut impl Sink) {
        for button in std::mem::take(&mut self.buttons).into_iter().rev() {
            sink.input(&[button_input(button, false)]);
        }
        for key in std::mem::take(&mut self.keys).into_iter().rev() {
            sink.input(&[key_input(key, false)]);
        }
    }
}

fn key_input(key: VIRTUAL_KEY, down: bool) -> INPUT {
    let flags = if down {
        KEYBD_EVENT_FLAGS(0)
    } else {
        KEYEVENTF_KEYUP
    };
    input(key, 0, flags)
}

fn run(action: &SmartAction, signal: &Signal, sink: &mut impl Sink) {
    let mut pressed = Pressed::default();
    let mut pass = |steps: &[SmartActionStep], limit, sink: &mut _| {
        run_steps(steps, &mut pressed, signal, limit, sink)
    };
    match action.repeat_mode {
        MacroRepeatMode::Once => {
            pass(&action.steps, Phase::Cancelled, sink);
        }
        MacroRepeatMode::RepeatWhileHolding | MacroRepeatMode::Toggle => {
            let limit = match action.repeat_mode {
                MacroRepeatMode::Toggle => Phase::Cancelled,
                _ => Phase::Released,
            };
            while !action.steps.is_empty()
                && pass(&action.steps, limit, sink)
                && signal.sleep(LOOP_PAUSE, limit)
            {}
        }
        // Keys pressed by the first part stay down until the release part has run.
        MacroRepeatMode::Sequence => {
            if pass(&action.steps, Phase::Cancelled, sink) && signal.wait_for_release() {
                pass(&action.on_release_steps, Phase::Cancelled, sink);
            }
        }
    }
    pressed.release_all(sink);
}

/// Returns `false` when `limit` was reached before the end.
fn run_steps(
    steps: &[SmartActionStep],
    pressed: &mut Pressed,
    signal: &Signal,
    limit: Phase,
    sink: &mut impl Sink,
) -> bool {
    use SmartActionStep::*;
    for step in steps.iter().take(MAX_STEPS) {
        if signal.reached(limit) {
            return false;
        }
        match step {
            KeyTap { key } => tap(&[], key, &pressed.keys, |e| sink.input(e)),
            KeyChord { modifiers, key } => tap(modifiers, key, &pressed.keys, |e| sink.input(e)),
            KeyDown { key } => pressed.key(key, true, sink),
            KeyUp { key } => pressed.key(key, false, sink),
            MouseButton { button, press } => match press {
                PressKind::Down => pressed.button(*button, true, sink),
                PressKind::Up => pressed.button(*button, false, sink),
                PressKind::Click if !pressed.buttons.contains(button) => {
                    sink.input(&[button_input(*button, true), button_input(*button, false)])
                }
                PressKind::Click => {}
            },
            MouseScroll { dx, dy } => sink.input(&executor::scroll_inputs(
                i32::from(*dx) * 120,
                i32::from(*dy) * 120,
            )),
            DelayMs { ms } => {
                let time = Duration::from_millis((*ms).into()).min(MAX_DELAY);
                if !signal.sleep(time, limit) {
                    return false;
                }
            }
            TextPaste { text } => executor::type_text(text, |e| sink.input(e)),
            Media { action } => sink.input(&chord_inputs(&[media_key(*action)])),
            System { action } => match system_keys(*action) {
                Some(keys) => sink.input(&chord_inputs(keys)),
                None => sink.effect(step),
            },
            LaunchApp { .. }
            | OpenUrl { .. }
            | Device { .. }
            | HapticPulse { .. }
            | SwitchProfile { .. }
            | LightingPreset { .. }
            | Action { .. } => sink.effect(step),
        }
    }
    !signal.reached(limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{HapticWaveform, SysAction};
    use std::sync::mpsc;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Seen {
        Key(u16, bool),
        Mouse(u32),
        Effect(SmartActionStep),
    }

    struct Recorder(mpsc::Sender<Seen>);
    impl Sink for Recorder {
        fn input(&mut self, events: &[INPUT]) {
            for event in events {
                let seen = unsafe {
                    if event.r#type == INPUT_KEYBOARD {
                        let key = event.Anonymous.ki;
                        Seen::Key(key.wVk.0, !key.dwFlags.contains(KEYEVENTF_KEYUP))
                    } else {
                        Seen::Mouse(event.Anonymous.mi.dwFlags.0)
                    }
                };
                let _ = self.0.send(seen);
            }
        }
        fn effect(&mut self, step: &SmartActionStep) {
            let _ = self.0.send(Seen::Effect(step.clone()));
        }
    }

    const A: u16 = 0x41;
    const B: u16 = 0x42;

    fn down(key: &str) -> SmartActionStep {
        SmartActionStep::KeyDown { key: key.into() }
    }
    fn wait() -> SmartActionStep {
        SmartActionStep::DelayMs { ms: u32::MAX }
    }
    fn action(repeat_mode: MacroRepeatMode, steps: Vec<SmartActionStep>) -> SmartAction {
        SmartAction {
            repeat_mode,
            steps,
            ..Default::default()
        }
    }

    /// Runs `action` on a thread and advances it to `phase` once `after` inputs were seen.
    fn play(action: SmartAction, after: usize, phase: Phase) -> Vec<Seen> {
        let (tx, rx) = mpsc::channel();
        let signal = Arc::new(Signal::default());
        let thread = {
            let signal = signal.clone();
            std::thread::spawn(move || run(&action, &signal, &mut Recorder(tx)))
        };
        let timeout = Duration::from_secs(5);
        let mut seen: Vec<_> = (0..after)
            .map(|_| rx.recv_timeout(timeout).unwrap())
            .collect();
        signal.advance(phase);
        while let Ok(event) = rx.recv_timeout(timeout) {
            seen.push(event);
        }
        thread.join().unwrap();
        seen
    }

    #[test]
    fn release_interrupts_a_repeat_and_frees_its_keys() {
        let steps = vec![
            down("a"),
            SmartActionStep::MouseButton {
                button: MouseButtonKind::Left,
                press: PressKind::Down,
            },
            wait(),
            down("b"),
        ];
        let seen = play(
            action(MacroRepeatMode::RepeatWhileHolding, steps),
            2,
            Phase::Released,
        );
        assert_eq!(
            seen,
            [
                Seen::Key(A, true),
                Seen::Mouse(MOUSEEVENTF_LEFTDOWN.0),
                Seen::Mouse(MOUSEEVENTF_LEFTUP.0),
                Seen::Key(A, false),
            ]
        );
    }

    #[test]
    fn toggle_repeats_until_cancelled() {
        let steps = vec![SmartActionStep::KeyTap { key: "a".into() }];
        let seen = play(action(MacroRepeatMode::Toggle, steps), 6, Phase::Cancelled);
        assert!(seen.len() >= 6 && seen.len().is_multiple_of(2));
        for pair in seen.chunks(2) {
            assert_eq!(pair, [Seen::Key(A, true), Seen::Key(A, false)]);
        }
    }

    #[test]
    fn sequence_holds_keys_until_release() {
        let sequence = SmartAction {
            on_release_steps: vec![SmartActionStep::KeyTap { key: "b".into() }],
            ..action(MacroRepeatMode::Sequence, vec![down("a")])
        };
        assert_eq!(
            play(sequence.clone(), 1, Phase::Released),
            [
                Seen::Key(A, true),
                Seen::Key(B, true),
                Seen::Key(B, false),
                Seen::Key(A, false),
            ]
        );
        // Cancelling skips the release part but still frees the key.
        assert_eq!(
            play(sequence, 1, Phase::Cancelled),
            [Seen::Key(A, true), Seen::Key(A, false)]
        );
    }

    #[test]
    fn once_ignores_release_and_cleans_up() {
        let steps = vec![
            down("a"),
            SmartActionStep::DelayMs { ms: 30 },
            SmartActionStep::HapticPulse {
                waveform: HapticWaveform::Knock,
            },
            SmartActionStep::System {
                action: SysAction::LockWorkstation,
            },
        ];
        let effects = steps[2..].to_vec();
        let seen = play(action(MacroRepeatMode::Once, steps), 1, Phase::Released);
        assert_eq!(
            seen,
            [
                Seen::Key(A, true),
                Seen::Effect(effects[0].clone()),
                Seen::Effect(effects[1].clone()),
                Seen::Key(A, false),
            ]
        );
    }

    #[test]
    fn empty_loops_end_at_once() {
        for mode in MacroRepeatMode::all() {
            assert!(play(action(*mode, vec![]), 0, Phase::Released).is_empty());
        }
    }
}
