//! On-demand macro recording. The input hooks exist only while a recording is running.

use super::{executor::key_name, SYNTHETIC_EXTRA_INFO};
use crate::types::{MouseButtonKind, PressKind, SmartActionStep};
use std::{
    cell::RefCell,
    sync::mpsc,
    thread::{self, JoinHandle},
};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    System::Threading::{GetCurrentProcessId, GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE},
        WindowsAndMessaging::*,
    },
};

const STOP: u32 = WM_APP + 1;
const MAX_STEPS: usize = 500;
const MAX_RECORDING_MS: u32 = 120_000;
const MAX_DELAY_MS: u32 = 10_000;

/// Records keyboard and mouse button input, with timing, until it is stopped.
///
/// Recorded keys do not reach other programs, so recording a shortcut does not trigger it. Clicks
/// do, and clicks on this program's own windows are left out of the recording.
pub struct MacroRecorder {
    thread_id: u32,
    thread: Option<JoinHandle<Vec<SmartActionStep>>>,
}

impl MacroRecorder {
    /// `on_finish` runs on another thread when the recording ends by itself: after Escape, two
    /// minutes, or too many steps. Collect the result with [`Self::stop`] in either case.
    pub fn start(on_finish: impl FnOnce() + Send + 'static) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("macro-recorder".into())
            .stack_size(128 * 1024)
            .spawn(move || record(tx, on_finish))
            .ok()?;
        match rx.recv() {
            Ok(thread_id) => Some(Self {
                thread_id,
                thread: Some(thread),
            }),
            Err(_) => None,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Removes the hooks and returns the recorded steps.
    pub fn stop(mut self) -> Vec<SmartActionStep> {
        self.end()
    }

    fn end(&mut self) -> Vec<SmartActionStep> {
        let Some(thread) = self.thread.take() else {
            return Vec::new();
        };
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, STOP, WPARAM(1), LPARAM(0));
        }
        thread.join().unwrap_or_default()
    }
}

impl Drop for MacroRecorder {
    fn drop(&mut self) {
        self.end();
    }
}

thread_local! {static RECORDING:RefCell<Option<Recording>>=const{RefCell::new(None)};}

fn record(ready: mpsc::Sender<u32>, on_finish: impl FnOnce()) -> Vec<SmartActionStep> {
    unsafe {
        let mut msg = MSG::default();
        // Create the message queue before publishing the thread ID.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        RECORDING.with(|r| *r.borrow_mut() = Some(Recording::default()));
        let Ok(keyboard) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0) else {
            return Vec::new();
        };
        let Ok(mouse) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) else {
            let _ = UnhookWindowsHookEx(keyboard);
            return Vec::new();
        };
        let _ = ready.send(GetCurrentThreadId());
        let timer = SetTimer(None, 0, MAX_RECORDING_MS, None);
        let mut requested = false;
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                STOP => {
                    requested = msg.wParam.0 == 1;
                    break;
                }
                WM_TIMER => break,
                _ => {}
            }
        }
        let _ = KillTimer(None, timer);
        let _ = UnhookWindowsHookEx(mouse);
        let _ = UnhookWindowsHookEx(keyboard);
        let steps = RECORDING
            .with(|r| r.borrow_mut().take())
            .map_or_else(Vec::new, Recording::finish);
        if !requested {
            on_finish();
        }
        steps
    }
}

fn request_stop() {
    unsafe {
        let _ = PostThreadMessageW(GetCurrentThreadId(), STOP, WPARAM(0), LPARAM(0));
    }
}

/// Hands an event to the recording. Returns whether the event was recorded.
fn with_recording(f: impl FnOnce(&mut Recording) -> bool) -> bool {
    RECORDING.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(recording) = slot.as_mut() else {
            return false;
        };
        let recorded = f(recording);
        if recording.steps.len() >= MAX_STEPS {
            request_stop();
        }
        recorded
    })
}

unsafe extern "system" fn keyboard_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo != SYNTHETIC_EXTRA_INFO {
            let key = VIRTUAL_KEY(event.vkCode as u16);
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if key == VK_ESCAPE {
                if down {
                    request_stop();
                }
                return LRESULT(1);
            }
            if with_recording(|r| r.key(key, down, event.time)) {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    use MouseButtonKind::*;
    if code >= 0 {
        let event = &*(l.0 as *const MSLLHOOKSTRUCT);
        let side = if event.mouseData >> 16 == 1 {
            Back
        } else {
            Forward
        };
        let button = match w.0 as u32 {
            WM_LBUTTONDOWN => Some((Left, true)),
            WM_LBUTTONUP => Some((Left, false)),
            WM_RBUTTONDOWN => Some((Right, true)),
            WM_RBUTTONUP => Some((Right, false)),
            WM_MBUTTONDOWN => Some((Middle, true)),
            WM_MBUTTONUP => Some((Middle, false)),
            WM_XBUTTONDOWN => Some((side, true)),
            WM_XBUTTONUP => Some((side, false)),
            _ => None,
        };
        if let Some((button, down)) = button.filter(|_| event.dwExtraInfo != SYNTHETIC_EXTRA_INFO) {
            if !down || !over_own_window(event.pt) {
                with_recording(|r| r.button(button, down, event.time));
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

fn over_own_window(point: POINT) -> bool {
    let mut process = 0;
    unsafe {
        GetWindowThreadProcessId(WindowFromPoint(point), Some(&mut process));
        process == GetCurrentProcessId()
    }
}

#[derive(Default)]
struct Recording {
    steps: Vec<SmartActionStep>,
    keys: Vec<VIRTUAL_KEY>,
    buttons: Vec<MouseButtonKind>,
    /// System time of the last recorded event, in milliseconds. It wraps after 49 days.
    last: Option<u32>,
}

impl Recording {
    fn push(&mut self, step: SmartActionStep, time: u32) {
        if let Some(last) = self.last.replace(time) {
            let ms = time.wrapping_sub(last).min(MAX_DELAY_MS);
            if ms > 0 {
                self.steps.push(SmartActionStep::DelayMs { ms });
            }
        }
        self.steps.push(step);
    }

    /// Returns `false` for keys that have no name, and for the release of a key that was already
    /// down when recording began: other programs still need to see that one.
    fn key(&mut self, key: VIRTUAL_KEY, down: bool, time: u32) -> bool {
        let Some(name) = key_name(key) else {
            return false;
        };
        let held = self.keys.contains(&key);
        match (down, held) {
            // Keyboard auto-repeat.
            (true, true) => return true,
            (false, false) => return false,
            (true, false) => {
                self.keys.push(key);
                self.push(SmartActionStep::KeyDown { key: name }, time);
            }
            (false, true) => {
                self.keys.retain(|k| *k != key);
                self.push(SmartActionStep::KeyUp { key: name }, time);
            }
        }
        true
    }

    fn button(&mut self, button: MouseButtonKind, down: bool, time: u32) -> bool {
        if self.buttons.contains(&button) == down {
            return false;
        }
        let press = if down {
            self.buttons.push(button);
            PressKind::Down
        } else {
            self.buttons.retain(|b| *b != button);
            PressKind::Up
        };
        self.push(SmartActionStep::MouseButton { button, press }, time);
        true
    }

    /// Ends whatever is still held, so the steps are balanced when they are edited later.
    fn finish(mut self) -> Vec<SmartActionStep> {
        for button in self.buttons.into_iter().rev() {
            self.steps.push(SmartActionStep::MouseButton {
                button,
                press: PressKind::Up,
            });
        }
        for key in self.keys.into_iter().rev().filter_map(key_name) {
            self.steps.push(SmartActionStep::KeyUp { key });
        }
        self.steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;

    #[test]
    fn records_presses_with_their_timing() {
        let mut r = Recording::default();
        // Released, but never seen going down.
        assert!(!r.key(VK_RETURN, false, 0));
        assert!(r.key(VK_LCONTROL, true, u32::MAX - 9));
        assert!(r.key(VK_LCONTROL, true, u32::MAX));
        assert!(r.key(VK_C, true, 20));
        assert!(r.key(VK_C, false, 20));
        assert!(r.button(MouseButtonKind::Left, true, 60_000));
        assert!(!r.button(MouseButtonKind::Right, false, 60_001));
        assert!(!r.key(VIRTUAL_KEY(0xFF), true, 60_002));
        let key_down = |key: &str| SmartActionStep::KeyDown { key: key.into() };
        let key_up = |key: &str| SmartActionStep::KeyUp { key: key.into() };
        let left = |press| SmartActionStep::MouseButton {
            button: MouseButtonKind::Left,
            press,
        };
        assert_eq!(
            r.finish(),
            [
                key_down("Ctrl"),
                SmartActionStep::DelayMs { ms: 30 },
                key_down("C"),
                key_up("C"),
                SmartActionStep::DelayMs { ms: MAX_DELAY_MS },
                left(PressKind::Down),
                left(PressKind::Up),
                key_up("Ctrl"),
            ]
        );
    }
}
