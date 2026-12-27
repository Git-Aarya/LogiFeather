use super::{
    dispatch, foreground, Held, LogicalTrigger, RemapAction, Shared, Step, SYNTHETIC_EXTRA_INFO,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    sync::{mpsc, Arc},
    thread,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const REFRESH: u32 = WM_APP + 1;
const EXECUTE: u32 = WM_APP + 2;
const FOREGROUND: u32 = WM_APP + 3;
const PROFILE: u32 = WM_APP + 4;
const RESCHEDULE: u32 = WM_APP + 5;
pub(super) fn reschedule(shared: &Shared) {
    if let Some(&id) = shared.hook_thread.get() {
        unsafe {
            let _ = PostThreadMessageW(id, RESCHEDULE, WPARAM(0), LPARAM(0));
        }
    }
}

pub(super) fn profile_changed(shared: &Shared) {
    if let Some(&id) = shared.hook_thread.get() {
        unsafe {
            let _ = PostThreadMessageW(id, PROFILE, WPARAM(0), LPARAM(0));
        }
    }
}

struct Local {
    shared: Arc<Shared>,
    held: BTreeMap<LogicalTrigger, Held>,
    pending: VecDeque<Step>,
}
thread_local! {static LOCAL:RefCell<Option<Local>>=const{RefCell::new(None)};}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let msg = w.0 as u32;
    if code < 0
        || !matches!(
            msg,
            WM_MOUSEWHEEL | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP
        )
    {
        return CallNextHookEx(None, code, w, l);
    }
    let event = &*(l.0 as *const MSLLHOOKSTRUCT);
    if event.dwExtraInfo == SYNTHETIC_EXTRA_INFO {
        return CallNextHookEx(None, code, w, l);
    }
    if msg == WM_MOUSEWHEEL {
        let queued = LOCAL.with(|slot| {
            let mut local = slot.try_borrow_mut().ok()?;
            let local = local.as_mut()?;
            let scale = local.shared.state.try_lock().ok()?.scroll_multiplier();
            if scale <= 1 {
                return None;
            }
            let delta = i32::from((event.mouseData >> 16) as i16) * scale;
            PostThreadMessageW(GetCurrentThreadId(), EXECUTE, WPARAM(0), LPARAM(0)).ok()?;
            local.pending.push_back(Step::Vertical(delta));
            Some(())
        });
        return if queued.is_some() {
            LRESULT(1)
        } else {
            CallNextHookEx(None, code, w, l)
        };
    }
    let trigger = if matches!(msg, WM_MBUTTONDOWN | WM_MBUTTONUP) {
        LogicalTrigger::MouseMiddle
    } else {
        match event.mouseData >> 16 {
            1 => LogicalTrigger::MouseBack,
            2 => LogicalTrigger::MouseForward,
            _ => return CallNextHookEx(None, code, w, l),
        }
    };
    filter(
        code,
        w,
        l,
        trigger,
        matches!(msg, WM_MBUTTONDOWN | WM_XBUTTONDOWN),
        0,
    )
}

// Physical PC set-1 scan codes to USB keyboard page usages.
fn usage(scan: u32, extended: bool) -> u8 {
    if extended {
        return match scan {
            0x1c => 88,
            0x1d => 228,
            0x35 => 84,
            0x37 => 70,
            0x38 => 230,
            0x47 => 74,
            0x48 => 82,
            0x49 => 75,
            0x4b => 80,
            0x4d => 79,
            0x4f => 77,
            0x50 => 81,
            0x51 => 78,
            0x52 => 73,
            0x53 => 76,
            0x5b => 227,
            0x5c => 231,
            0x5d => 101,
            _ => 0,
        };
    }
    const SCANS: &[u8] = &[
        0, 41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 43, 20, 26, 8, 21, 23, 28, 24,
        12, 18, 19, 47, 48, 40, 224, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 53, 225, 49, 29, 27,
        6, 25, 5, 17, 16, 54, 55, 56, 229, 85, 226, 44, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67,
        83, 71, 95, 96, 97, 86, 92, 93, 94, 87, 89, 90, 91, 98, 99, 0, 0, 100, 68, 69,
    ];
    SCANS.get(scan as usize).copied().unwrap_or_default()
}
unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, w, l);
    }
    let e = &*(l.0 as *const KBDLLHOOKSTRUCT);
    if e.dwExtraInfo == SYNTHETIC_EXTRA_INFO || e.flags.contains(LLKHF_INJECTED) {
        return CallNextHookEx(None, code, w, l);
    }
    let key = match VIRTUAL_KEY(e.vkCode as u16) {
        key if (VK_F13.0..=VK_F24.0).contains(&key.0) => 104 + (key.0 - VK_F13.0) as u8,
        VK_PAUSE => 72,
        VK_NUMLOCK => 83,
        _ => usage(e.scanCode, e.flags.contains(LLKHF_EXTENDED)),
    };
    if key == 0 {
        return CallNextHookEx(None, code, w, l);
    }
    filter(
        code,
        w,
        l,
        LogicalTrigger::KeyboardKey(key),
        !e.flags.contains(LLKHF_UP),
        e.vkCode as u16,
    )
}
unsafe fn filter(
    code: i32,
    w: WPARAM,
    l: LPARAM,
    trigger: LogicalTrigger,
    down: bool,
    vk: u16,
) -> LRESULT {
    let consumed = LOCAL.with(|slot| {
        let Ok(mut local) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(local) = local.as_mut() else {
            return false;
        };
        let step = if down {
            if local.held.contains_key(&trigger) {
                return true;
            }
            let Ok(state) = local.shared.state.try_lock() else {
                return false;
            };
            let action = if let LogicalTrigger::KeyboardKey(key) = trigger {
                use super::KeyMod::*;
                let mut mods = [Ctrl; 4];
                let mut count = 0;
                for (modifier, keys) in [
                    (Ctrl, [VK_LCONTROL, VK_RCONTROL]),
                    (Shift, [VK_LSHIFT, VK_RSHIFT]),
                    (Alt, [VK_LMENU, VK_RMENU]),
                    (Win, [VK_LWIN, VK_RWIN]),
                ] {
                    if keys.iter().any(|k| GetAsyncKeyState(k.0.into()) < 0) {
                        mods[count] = modifier;
                        count += 1;
                    }
                }
                state.key_binding(key, vk, &mods[..count])
            } else {
                state.binding("", trigger)
            };
            let Some(binding) = action else {
                return false;
            };
            if binding == RemapAction::Passthrough {
                return false;
            }
            drop(state);
            let (held, step) = Held::press((String::new(), trigger), binding);
            local.held.insert(trigger, held);
            step
        } else {
            let Some(held) = local.held.remove(&trigger) else {
                return false;
            };
            Some(held.release())
        };
        // Keep process creation, callbacks and input synthesis outside the hook.
        if let Some(step) = step {
            if PostThreadMessageW(GetCurrentThreadId(), EXECUTE, WPARAM(0), LPARAM(0)).is_err() {
                local.held.remove(&trigger);
                return false;
            }
            local.pending.push_back(step);
        }
        true
    });
    if consumed {
        LRESULT(1)
    } else {
        CallNextHookEx(None, code, w, l)
    }
}

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let _ = PostThreadMessageW(GetCurrentThreadId(), FOREGROUND, WPARAM(0), LPARAM(0));
}

#[derive(Default)]
struct Hooks {
    keys: Option<HHOOK>,
    buttons: Option<HHOOK>,
    app: Option<HWINEVENTHOOK>,
}

impl Hooks {
    fn install(&mut self, buttons: bool, app: bool, keys: bool) {
        unsafe {
            if keys {
                if self.keys.is_none() {
                    self.keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0).ok();
                }
            } else if let Some(h) = self.keys.take() {
                let _ = UnhookWindowsHookEx(h);
            }
            if buttons {
                if self.buttons.is_none() {
                    self.buttons = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0).ok();
                }
            } else if let Some(h) = self.buttons.take() {
                let _ = UnhookWindowsHookEx(h);
            }
            if app {
                if self.app.is_none() {
                    let h = SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        None,
                        Some(changed),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );
                    self.app = (!h.is_invalid()).then_some(h);
                }
            } else if let Some(h) = self.app.take() {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        self.install(false, false, false)
    }
}

pub(super) struct Worker {
    id: u32,
    thread: thread::JoinHandle<()>,
}
impl Worker {
    pub fn start(shared: Arc<Shared>) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("remap".into())
            .stack_size(192 * 1024)
            .spawn(move || {
                let mut msg = MSG::default();
                let mut hooks = Hooks::default();
                let mut timer = 0;
                LOCAL.with(|s| {
                    *s.borrow_mut() = Some(Local {
                        shared: shared.clone(),
                        held: BTreeMap::new(),
                        pending: VecDeque::new(),
                    })
                });
                unsafe {
                    // Create the message queue before publishing the thread ID.
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let _ = shared.hook_thread.set(GetCurrentThreadId());
                    if tx.send(GetCurrentThreadId()).is_err() {
                        return;
                    }
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        if msg.message == RESCHEDULE
                            || msg.message == REFRESH
                            || (msg.message == WM_TIMER && timer != 0 && msg.wParam.0 == timer)
                        {
                            if timer != 0 {
                                let _ = KillTimer(None, timer);
                            }
                            if msg.message == WM_TIMER {
                                super::widgets::tick(&shared)
                            }
                            timer = shared
                                .widgets
                                .lock()
                                .unwrap()
                                .next_ms()
                                .map_or(0, |ms| SetTimer(None, 0, ms, None));
                            if msg.message != REFRESH {
                                continue;
                            }
                        }
                        match msg.message {
                            REFRESH | FOREGROUND | PROFILE => {
                                if msg.message != PROFILE {
                                    foreground::refresh(&shared, msg.message == REFRESH);
                                }
                                let (buttons, app, keys) = {
                                    let state = shared.state.lock().unwrap();
                                    (
                                        state.config.has_any_active_software_hook()
                                            || state.scroll_multiplier() > 1,
                                        state.watches_focus(),
                                        state.needs_keyboard(),
                                    )
                                };
                                hooks.install(buttons, app, keys);
                                let released = LOCAL.with(|s| {
                                    let mut slot = s.borrow_mut();
                                    let held = &mut slot.as_mut().unwrap().held;
                                    let lost: Vec<_> = held
                                        .keys()
                                        .copied()
                                        .filter(|t| {
                                            if matches!(t, LogicalTrigger::KeyboardKey(_)) {
                                                !keys
                                            } else {
                                                !buttons
                                            }
                                        })
                                        .collect();
                                    lost.into_iter()
                                        .filter_map(|t| held.remove(&t)?.abandon())
                                        .collect::<Vec<_>>()
                                });
                                for step in released {
                                    let output = shared.state.lock().unwrap().apply(step);
                                    if let Some(o) = output {
                                        dispatch(&shared, o)
                                    }
                                }
                            }
                            EXECUTE => {
                                let step =
                                    LOCAL.with(|s| s.borrow_mut().as_mut()?.pending.pop_front());
                                let output =
                                    step.and_then(|step| shared.state.lock().unwrap().apply(step));
                                if let Some(output) = output {
                                    dispatch(&shared, output)
                                }
                            }
                            _ => {
                                DispatchMessageW(&msg);
                            }
                        }
                    }
                }
            })
            .expect("start remapping thread");
        let worker = Self {
            id: rx.recv().unwrap(),
            thread,
        };
        worker.refresh();
        worker
    }
    fn post(&self, msg: u32) -> bool {
        unsafe { PostThreadMessageW(self.id, msg, WPARAM(0), LPARAM(0)).is_ok() }
    }
    pub fn refresh(&self) {
        self.post(REFRESH);
    }
    pub fn stop(self) {
        if self.post(WM_QUIT) && self.thread.thread().id() != thread::current().id() {
            let _ = self.thread.join();
        }
    }
}
