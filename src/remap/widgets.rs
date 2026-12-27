use super::{executor, hook, smart, Shared};
use crate::types::{HapticEvent, RemapAction, SmartActionTrigger, WidgetAction};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::{System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::*};

#[derive(Default)]
pub(super) struct Widgets {
    elapsed: Duration,
    started: Option<Instant>,
    taps: VecDeque<Instant>,
    toggles: BTreeMap<String, usize>,
    jobs: Vec<Job>,
}
#[derive(Clone, PartialEq)]
enum JobKind {
    Alarm(String),
    Interval(String),
    Delayed(RemapAction, u8),
}
struct Job {
    at: Instant,
    period: Option<Duration>,
    kind: JobKind,
}
impl Widgets {
    fn tap(&mut self, now: Instant) -> Option<f64> {
        if self
            .taps
            .back()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(3))
        {
            self.taps.clear()
        }
        self.taps.push_back(now);
        if self.taps.len() > 9 {
            self.taps.pop_front();
        }
        let seconds = now.duration_since(*self.taps.front()?).as_secs_f64();
        (seconds > 0.).then(|| 60. * (self.taps.len() - 1) as f64 / seconds)
    }
    fn stopwatch(&mut self, now: Instant, action: &WidgetAction) -> String {
        match action {
            WidgetAction::StopwatchReset => {
                self.started = None;
                self.elapsed = Duration::ZERO;
            }
            WidgetAction::StopwatchToggle => {
                if let Some(start) = self.started.take() {
                    self.elapsed += now - start
                } else {
                    self.started = Some(now)
                }
            }
            _ => {}
        }
        let tenths = (self.elapsed + self.started.map_or(Duration::ZERO, |start| now - start))
            .as_millis()
            / 100;
        format!(
            "{:02}:{:02}.{}",
            tenths / 600,
            tenths / 10 % 60,
            tenths % 10
        )
    }
    pub fn next(&mut self, id: &str, n: usize) -> Option<usize> {
        if n == 0 {
            return None;
        }
        let entry = self.toggles.entry(id.into()).or_default();
        let current = *entry % n;
        *entry = (current + 1) % n;
        Some(current)
    }
    fn cancel_alarm(&mut self) {
        self.jobs.retain(|j| !matches!(j.kind, JobKind::Alarm(_)))
    }
    fn schedule(&mut self, kind: JobKind, seconds: u32, repeat: bool) {
        let duration = Duration::from_secs(seconds.max(u32::from(repeat)).into());
        self.jobs.push(Job {
            kind,
            at: Instant::now() + duration,
            period: repeat.then_some(duration),
        });
    }
    pub fn next_ms(&self) -> Option<u32> {
        let wait = self
            .jobs
            .iter()
            .map(|j| j.at)
            .min()?
            .saturating_duration_since(Instant::now());
        Some(wait.as_millis().clamp(10, i32::MAX as u128) as u32)
    }
}

pub fn bell(tone: u8) {
    unsafe {
        let _ = MessageBeep(match tone {
            1 => MB_ICONWARNING,
            2 => MB_ICONQUESTION,
            _ => MB_ICONINFORMATION,
        });
    }
}
pub(super) fn run(shared: &Shared, action: &WidgetAction) {
    use WidgetAction::*;
    let mut w = shared.widgets.lock().unwrap();
    let now = Instant::now();
    let status = match action {
        StopwatchToggle | StopwatchReset | StopwatchLap => w.stopwatch(now, action),
        BpmTap => w
            .tap(now)
            .map_or_else(|| "Tap again".into(), |bpm| format!("{bpm:.1} BPM")),
        Bell { tone } => {
            drop(w);
            bell(*tone);
            return;
        }
        TimerCancel => {
            w.cancel_alarm();
            "Timer cancelled".into()
        }
        TimerStart { seconds, label } => {
            w.cancel_alarm();
            w.schedule(JobKind::Alarm(label.clone()), *seconds, false);
            format!("{label} {seconds}s")
        }
    };
    drop(w);
    if matches!(action, TimerStart { .. } | TimerCancel) {
        hook::reschedule(shared)
    }
    shared.banner(status);
}
pub(super) fn delay(shared: &Shared, action: &RemapAction, secs: u32, repeat: bool, depth: u8) {
    let mut w = shared.widgets.lock().unwrap();
    if let Some(i) = w.jobs.iter().position(|j| {
        repeat
            && j.period == Some(Duration::from_secs(secs.max(1).into()))
            && matches!(&j.kind,JobKind::Delayed(a,_) if a==action)
    }) {
        w.jobs.swap_remove(i);
    } else if w.jobs.len() < 256 {
        w.schedule(JobKind::Delayed(action.clone(), depth), secs, repeat);
    }
    drop(w);
    hook::reschedule(shared);
}
pub(super) fn intervals(shared: &Shared) {
    let state = shared.state.lock().unwrap();
    let mut w = shared.widgets.lock().unwrap();
    w.jobs.retain(|j| match &j.kind {
 JobKind::Interval(id)=>state.config.general.enable_remapping && state.config.smart_actions.iter().any(|a|{
 a.id==*id && matches!(a.trigger,SmartActionTrigger::IntervalSecs{seconds} if j.period==Some(Duration::from_secs(seconds.into())))
 }),
 JobKind::Delayed(..)=>state.config.general.enable_remapping,
 JobKind::Alarm(_)=>true,
 });
    if state.config.general.enable_remapping {
        for a in &state.config.smart_actions {
            if let SmartActionTrigger::IntervalSecs { seconds } = a.trigger {
                if seconds > 0
                    && !w
                        .jobs
                        .iter()
                        .any(|j| matches!(&j.kind, JobKind::Interval(id) if *id==a.id))
                {
                    w.schedule(JobKind::Interval(a.id.clone()), seconds, true);
                }
            }
        }
    }
}
pub(super) fn tick(shared: &Arc<Shared>) {
    let mut due = Vec::new();
    let now = Instant::now();
    shared.widgets.lock().unwrap().jobs.retain_mut(|j| {
        if j.at > now {
            return true;
        }
        due.push(j.kind.clone());
        if let Some(period) = j.period {
            j.at = now + period;
            true
        } else {
            false
        }
    });
    for job in due {
        match job {
            JobKind::Alarm(label) => {
                bell(0);
                executor::haptic(shared, HapticEvent::TimerAlarm);
                shared.toast("Timer complete".into(), label);
            }
            JobKind::Delayed(action, depth) => executor::nested(shared, &action, depth),
            JobKind::Interval(id) => {
                if let Some(action) = shared.smart_action(&id) {
                    smart::start(shared, None, action)
                }
            }
        }
    }
}
#[test]
fn timings_and_cycles() {
    let mut w = Widgets::default();
    let t = Instant::now();
    assert!(w.tap(t).is_none());
    for i in 1..12 {
        assert_eq!(w.tap(t + Duration::from_millis(500 * i)), Some(120.))
    }
    assert_eq!(w.taps.len(), 9);
    assert!(w.tap(t + Duration::from_secs(9)).is_none());
    w.stopwatch(t, &WidgetAction::StopwatchToggle);
    assert_eq!(
        w.stopwatch(
            t + Duration::from_millis(61234),
            &WidgetAction::StopwatchToggle
        ),
        "01:01.2"
    );
    assert_eq!(
        w.stopwatch(t + Duration::from_secs(80), &WidgetAction::StopwatchLap),
        "01:01.2"
    );
    assert_eq!(w.stopwatch(t, &WidgetAction::StopwatchReset), "00:00.0");
    assert_eq!(
        [
            w.next("a", 2),
            w.next("a", 2),
            w.next("b", 2),
            w.next("a", 2),
            w.next("b", 0)
        ],
        [Some(0), Some(1), Some(0), Some(0), None]
    );
    w.schedule(JobKind::Alarm(String::new()), 1, false);
    assert!(w.next_ms().is_some());
    w.cancel_alarm();
    assert!(w.next_ms().is_none());
}
