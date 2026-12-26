mod executor;
mod foreground;
mod hook;

use crate::{
    catalog::cid_to_logical_trigger,
    config::{trigger_to_key, AppConfig},
    types::{DeviceSnapshot, HardwareCommand, LightingState, LogicalTrigger, RemapAction},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

pub const SYNTHETIC_EXTRA_INFO: usize = 0x4C46_5448;

#[derive(Debug, Clone)]
pub enum RemapUiEvent {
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
    HardwareAction(HardwareCommand),
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

struct Held {
    action: RemapAction,
    start: (i32, i32),
    delta: (i32, i32),
}

impl Held {
    fn press(action: RemapAction) -> (Self, Option<RemapAction>) {
        let gesture = matches!(action, RemapAction::Gesture { .. });
        let immediate = (!gesture).then(|| action.clone());
        (
            Self {
                action,
                start: if gesture { cursor() } else { (0, 0) },
                delta: (0, 0),
            },
            immediate,
        )
    }
    fn release(self) -> Option<RemapAction> {
        let RemapAction::Gesture {
            click,
            up,
            down,
            left,
            right,
            threshold_px,
        } = self.action
        else {
            return None;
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
        Some(*match direction(dx, dy, threshold_px) {
            Direction::Click => click,
            Direction::Left => left,
            Direction::Right => right,
            Direction::Up => up,
            Direction::Down => down,
        })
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

#[derive(Default)]
struct Targets {
    dpi: Option<String>,
    lighting: Option<(String, LightingState)>,
}

#[derive(Default)]
struct State {
    config: AppConfig,
    exe: Option<String>,
    hid: BTreeMap<(String, u16), Held>,
    targets: Targets,
}

#[derive(Debug, PartialEq)]
enum Output {
    Action(RemapAction),
    Mouse(LogicalTrigger, bool),
}

impl State {
    fn reset_buttons(&mut self) {
        for ((_, id), held) in std::mem::take(&mut self.hid) {
            if held.action == RemapAction::Passthrough {
                if let Some(t) = cid_to_logical_trigger(id) {
                    executor::mouse(t, false);
                }
            }
        }
    }
    fn binding(&self, t: LogicalTrigger) -> Option<RemapAction> {
        self.config.resolve_binding(t, self.exe.as_deref()).cloned()
    }
    fn hid_event(&mut self, dev_id: &str, cids: &[u16], raw: Option<(i16, i16)>) -> Vec<Output> {
        let mut actions = Vec::new();
        if !self.config.general.enable_remapping {
            return actions;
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
                let held = self.hid.remove(&key).unwrap();
                if held.action == RemapAction::Passthrough {
                    if let Some(t) = cid_to_logical_trigger(key.1) {
                        actions.push(Output::Mouse(t, false));
                    }
                } else if let Some(action) = held.release() {
                    actions.push(Output::Action(action))
                }
            }
            for &id in cids {
                let key = (dev_id.to_owned(), id);
                if self.hid.contains_key(&key) {
                    continue;
                }
                let Some(t) = cid_to_logical_trigger(id) else {
                    continue;
                };
                let action = self.binding(t).unwrap_or(RemapAction::Passthrough);
                let (held, immediate) = Held::press(action);
                self.hid.insert(key, held);
                if let Some(a) = immediate {
                    actions.push(if a == RemapAction::Passthrough {
                        Output::Mouse(t, true)
                    } else {
                        Output::Action(a)
                    })
                }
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
        actions
    }
}

struct Shared {
    state: Mutex<State>,
    callback: Box<dyn Fn(RemapUiEvent) + Send + Sync>,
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
            state: Mutex::new(State {
                config: initial_config,
                ..Default::default()
            }),
            callback: Box::new(callback),
        });
        let worker = hook::Worker::start(shared.clone());
        Self {
            shared,
            worker: Some(worker),
        }
    }
    pub fn update_config(&self, config: AppConfig) {
        {
            let mut state = self.shared.state.lock().unwrap();
            state.config = config;
            state.reset_buttons();
        }
        if let Some(w) = &self.worker {
            w.refresh()
        }
    }
    pub fn current_foreground_exe(&self) -> Option<String> {
        self.shared.state.lock().unwrap().exe.clone()
    }
    pub fn update_snapshots(&self, snapshots: &[DeviceSnapshot]) {
        let online = || snapshots.iter().filter(|s| s.online);
        self.shared.state.lock().unwrap().targets = Targets {
            dpi: online().find(|s| s.dpi.is_some()).map(|s| s.id.clone()),
            lighting: online().find_map(|s| s.lighting.clone().map(|l| (s.id.clone(), l))),
        };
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
        let actions = self
            .shared
            .state
            .lock()
            .unwrap()
            .hid_event(device_id, pressed_cids, raw_xy);
        for action in actions {
            match action {
                Output::Action(a) => self.execute_action(&a),
                Output::Mouse(t, down) => executor::mouse(t, down),
            }
        }
    }
    pub fn handle_thumbwheel_event(&self, rotation: i16) {
        let trigger = match rotation.cmp(&0) {
            std::cmp::Ordering::Equal => return,
            std::cmp::Ordering::Less => LogicalTrigger::ThumbwheelLeft,
            std::cmp::Ordering::Greater => LogicalTrigger::ThumbwheelRight,
        };
        let a = self.shared.state.lock().unwrap().binding(trigger);
        if let Some(a) = a {
            self.execute_action(&a)
        }
    }
    pub fn required_divert_cids(config: &AppConfig, snapshots: &[DeviceSnapshot]) -> Vec<u16> {
        if !config.general.enable_remapping {
            return vec![];
        }
        snapshots
            .iter()
            .flat_map(|s| &s.controls)
            .filter(|c| c.divertable)
            .filter_map(|c| {
                let key = trigger_to_key(cid_to_logical_trigger(c.cid)?);
                let active =
                    |a: Option<&RemapAction>| !matches!(a, None | Some(RemapAction::Passthrough));
                (active(config.global_bindings.get(&key))
                    || config.general.enable_per_app_profiles
                        && config
                            .app_profiles
                            .iter()
                            .any(|p| p.enabled && active(p.bindings.get(&key))))
                .then_some(c.cid)
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn shutdown(&mut self) {
        self.shared.state.lock().unwrap().reset_buttons();
        if let Some(w) = self.worker.take() {
            w.stop()
        }
    }
}
impl Drop for RemapEngine {
    fn drop(&mut self) {
        self.shutdown()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ReprogControlInfo, SysAction};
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
        c.general.enable_remapping = false;
        assert!(ids(&c).is_empty());
    }
}
