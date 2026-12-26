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
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

const REFRESH: u32 = WM_APP + 1;
const EXECUTE: u32 = WM_APP + 2;
const FOREGROUND: u32 = WM_APP + 3;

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
            WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP
        )
    {
        return CallNextHookEx(None, code, w, l);
    }
    let event = &*(l.0 as *const MSLLHOOKSTRUCT);
    if event.dwExtraInfo == SYNTHETIC_EXTRA_INFO {
        return CallNextHookEx(None, code, w, l);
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
    let consumed = LOCAL.with(|slot| {
        let Ok(mut local) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(local) = local.as_mut() else {
            return false;
        };
        let step = if matches!(msg, WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
            let Ok(state) = local.shared.state.try_lock() else {
                return false;
            };
            let Some(binding) = state.binding("", trigger) else {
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
    buttons: Option<HHOOK>,
    app: Option<HWINEVENTHOOK>,
}

impl Hooks {
    fn install(&mut self, buttons: bool, app: bool) {
        unsafe {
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
        self.install(false, false)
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
                    if tx.send(GetCurrentThreadId()).is_err() {
                        return;
                    }
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        match msg.message {
                            REFRESH => {
                                let (buttons, app) = {
                                    let state = shared.state.lock().unwrap();
                                    (
                                        state.config.has_any_active_software_hook(),
                                        state.config.general.enable_per_app_profiles,
                                    )
                                };
                                hooks.install(buttons, app);
                                if !buttons {
                                    LOCAL.with(|s| s.borrow_mut().as_mut().unwrap().held.clear())
                                }
                                foreground::refresh(&shared, true)
                            }
                            FOREGROUND => foreground::refresh(&shared, false),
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
