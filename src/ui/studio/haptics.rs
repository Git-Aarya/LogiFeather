//! Strength of the haptic feedback, its waveforms and the occasions on which it plays.

use super::assignments::Binding;
use super::*;
use crate::types::{HapticState, HapticTrigger, HapticTriggerConfig, HapticWaveform};

pub(super) const WAVEFORMS: [HapticWaveform; 16] = [
    HapticWaveform::SubtleCollision,
    HapticWaveform::WhisperCollision,
    HapticWaveform::SharpStateChange,
    HapticWaveform::DampStateChange,
    HapticWaveform::SharpCollision,
    HapticWaveform::DampCollision,
    HapticWaveform::Knock,
    HapticWaveform::Square,
    HapticWaveform::Wave,
    HapticWaveform::Completed,
    HapticWaveform::HappyAlert,
    HapticWaveform::AngryAlert,
    HapticWaveform::Jingle,
    HapticWaveform::Ringing,
    HapticWaveform::Firework,
    HapticWaveform::Mad,
];

const STRENGTHS: [(&str, u8); 4] = [("Subtle", 25), ("Low", 50), ("Medium", 75), ("High", 100)];

type TriggerField = fn(&mut HapticTriggerConfig) -> &mut HapticTrigger;

/// Occasions in the Actions Ring come first, see [`RING_TRIGGERS`].
const TRIGGERS: [(&str, &str, TriggerField); 14] = [
    ("Ring Hover", "Pointing at a bubble", |t| &mut t.ring_hover),
    ("Ring Select", "Choosing a bubble", |t| &mut t.ring_select),
    ("Folder Open", "Opening a folder in the ring", |t| &mut t.folder_open),
    ("Dial Notch", "Every step of a dial in the ring", |t| &mut t.dial_notch),
    ("DPI Stage Change", "Switching the pointer speed", |t| &mut t.dpi_change),
    ("SmartShift Toggle", "Changing the wheel mode", |t| &mut t.smartshift_toggle),
    ("Easy-Switch Host Change", "Moving to another computer", |t| &mut t.host_switch),
    ("Smart Action Completed", "The last step has run", |t| &mut t.smart_action_done),
    ("Low Battery", "The charge falls below the warning level", |t| &mut t.low_battery),
    ("App Switch", "Another program comes to the front", |t| &mut t.app_switch),
    ("Desktop Switch", "Moving to another virtual desktop", |t| &mut t.desktop_switch),
    ("Timer Alarm", "A countdown has ended", |t| &mut t.timer_alarm),
    ("Toggle State Changed", "A Multi-Toggle goes on to its next state", |t| {
        &mut t.toggle_state_changed
    }),
    ("Copy & Paste", "An action uses the clipboard", |t| &mut t.copy_paste),
];
const RING_TRIGGERS: usize = 4;

/// Battery levels in percent below which nothing vibrates.
const SAVER_LEVELS: [u8; 5] = [0, 5, 10, 15, 20];

/// Touch controls that usually open the ring: control ID, trigger and name.
const TOUCH_CONTROLS: [(u16, LogicalTrigger, &str); 2] = [
    (0x01A0, LogicalTrigger::HapticPanel, "Haptic Sense Panel"),
    (0x00D7, LogicalTrigger::ActionButton, "Thumb Action Button"),
];

impl Studio {
    pub(super) fn haptics_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let Some(haptic) = device.haptic.as_ref().filter(|h| h.supported) else {
            let text = "This device cannot give haptic feedback.";
            return self.empty_page(ui, (x, y, w), "No haptic feedback", text);
        };
        let y = self.device_notice(ui, device, (x, y, w));
        let y = self.strength_card(ui, device, haptic, (x, y, w));
        let y = self.waveform_card(ui, device, (x, y, w));
        let y = self.trigger_card(ui, device, (x, y, w));
        self.touch_card(ui, device, (x, y, w))
    }

    fn strength_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        haptic: &HapticState,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("haptics", 0), x, y, w, "Haptic feedback");
        let (mut enabled, mut level) = (haptic.enabled, haptic.level);
        let sub = "Lets you feel actions in the palm of your hand.";
        if ui.toggle(&mut card, "Vibration", sub, enabled) {
            enabled = !enabled;
        }
        let row = card.row(34.0);
        let options = STRENGTHS.map(|(name, value)| (name, value == level));
        if let Some(i) = ui.segmented(row, &options) {
            level = STRENGTHS[i].1;
        }
        card.y += 4.0;
        let show = |v: f32| format!("{v:.0}%");
        let value = f32::from(level);
        let id = Id("haptic-level", 0);
        if let Some(v) = ui.slider_row(&mut card, id, "Strength", value, (0.0, 100.0), show) {
            level = v.round() as u8;
        }
        if (enabled, level) != (haptic.enabled, haptic.level) {
            let command = HardwareCommand::SetHaptic {
                device_id: device.id.clone(),
                enabled,
                level,
            };
            self.save(&device.id, command);
        }
        let saver = self.saved(&device.id).haptic_battery_saver_pct;
        let label = |level: u8| match level {
            0 => "Off".to_owned(),
            level => format!("At {level}% or less"),
        };
        let chosen = ui.select_row(
            &mut card,
            Id("haptic-saver", 0),
            ("Battery Saver", "Stops all vibration when the battery is low."),
            &label(saver),
            SAVER_LEVELS.iter().position(|level| *level == saver),
            || SAVER_LEVELS.map(label).to_vec(),
        );
        if let Some(i) = chosen {
            let level = SAVER_LEVELS[i];
            self.edit_device(&device.id, move |d| d.haptic_battery_saver_pct = level);
        }
        ui.end_card(card)
    }

    fn play(&mut self, device: &DeviceSnapshot, waveform: HapticWaveform) {
        self.outbox
            .push(DeckEvent::Hardware(HardwareCommand::PlayHapticWaveform {
                device_id: Some(device.id.clone()),
                waveform,
            }));
    }

    fn waveform_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        const COLUMNS: usize = 4;
        const SPACE: f32 = 8.0;
        let mut card = ui.card(Id("waveforms", 0), x, y, w, "Waveforms");
        ui.note(&mut card, "Keep your hand on the mouse and click one to feel it.");
        let cell_w = (card.w - SPACE * (COLUMNS - 1) as f32) / COLUMNS as f32;
        for line in WAVEFORMS.chunks(COLUMNS) {
            let row = card.row(40.0);
            for (i, waveform) in line.iter().enumerate() {
                let left = row.left + i as f32 * (cell_w + SPACE);
                let cell = RectF::xywh(left, row.top, cell_w, 34.0);
                if ui.button(cell, waveform.label(), Style::Normal) {
                    self.play(device, *waveform);
                }
            }
        }
        ui.end_card(card)
    }

    fn trigger_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("haptic-triggers", 0), x, y, w, "Vibrate when");
        let ring_haptic = self.data.config.general.actions_ring_haptic;
        if !ring_haptic {
            let sub = "The first four occasions below stay silent until you turn it on.";
            if ui.toggle(&mut card, "The Actions Ring does not vibrate", sub, false) {
                self.edit(|c| c.general.actions_ring_haptic = true);
            }
        }
        let before = self.saved(&device.id).haptic_triggers;
        let mut triggers = before.clone();
        for (i, (title, sub, field)) in TRIGGERS.into_iter().enumerate() {
            let trigger = field(&mut triggers);
            let control = ui.label(&mut card, title, sub, 300.0);
            let test = RectF::xywh(control.right - 110.0, control.top, 54.0, control.height());
            if ui.button(test, "Test", Style::Normal) {
                self.play(device, trigger.waveform);
            }
            let menu = RectF {
                right: test.left - 8.0,
                ..control
            };
            let current = WAVEFORMS.iter().position(|w| *w == trigger.waveform);
            let names = || WAVEFORMS.iter().map(|w| w.label().to_owned()).collect();
            let label = trigger.waveform.label();
            if let Some(chosen) = ui.select(Id("haptic-trigger", i), menu, label, current, names) {
                trigger.waveform = WAVEFORMS[chosen];
                self.play(device, trigger.waveform);
            }
            let area = RectF {
                left: control.right - 44.0,
                ..control
            };
            let silenced = !ring_haptic && i < RING_TRIGGERS;
            ui.switch(control.right, control.center().1, trigger.enabled && !silenced);
            if ui.clicked(area) {
                trigger.enabled = silenced || !trigger.enabled;
                if silenced {
                    self.edit(|c| c.general.actions_ring_haptic = true);
                }
            }
        }
        if triggers != before {
            self.edit_device(&device.id, move |d| d.haptic_triggers = triggers);
        }
        ui.end_card(card)
    }

    /// Shortcuts to the assignments of the controls that react to touch.
    fn touch_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let has = |cid: u16| device.controls.iter().any(|c| c.cid == cid);
        let controls: Vec<_> = TOUCH_CONTROLS.into_iter().filter(|c| has(c.0)).collect();
        if controls.is_empty() {
            return y;
        }
        let config = self.data.config.clone();
        let mut card = ui.card(Id("touch-controls", 0), x, y, w, "Panel and thumb button");
        for (_, trigger, name) in controls {
            let binding = Binding {
                device_id: device.id.clone(),
                scope: Scope::Device,
                gshift: false,
                trigger,
            };
            let action = action_label(&config, &binding.effective(&config));
            let control = ui.label(&mut card, name, &action, 150.0);
            if ui.button(control, "Change action", Style::Normal) {
                self.open(Page::Assignments);
                self.scope = Scope::Device;
                self.gshift = false;
                self.control = Some(trigger);
            }
        }
        if self.shows(Page::Ring) {
            let control = ui.label(&mut card, "Actions Ring", "Bubbles, folders and dials", 150.0);
            if ui.button(control, "Edit ring", Style::Normal) {
                self.open(Page::Ring);
            }
        }
        ui.end_card(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::HapticEvent;

    #[test]
    fn every_waveform_and_trigger_is_offered_once() {
        for (i, waveform) in WAVEFORMS.iter().enumerate() {
            assert!(!WAVEFORMS[..i].contains(waveform), "{waveform:?}");
        }
        assert!(HapticWaveform::all_presets().iter().all(|w| WAVEFORMS.contains(w)));
        // Each field turns off a different trigger.
        let mut triggers = HapticTriggerConfig::default();
        for (.., field) in TRIGGERS {
            field(&mut triggers).enabled = true;
        }
        // One for each event that the program reports.
        for event in EVENTS {
            assert!(triggers.waveform_for(event).is_some(), "{event:?}");
        }
        for (title, _, field) in TRIGGERS {
            assert!(field(&mut triggers).enabled, "{title}");
            field(&mut triggers).enabled = false;
        }
        for event in EVENTS {
            assert!(triggers.waveform_for(event).is_none(), "{event:?}");
        }
    }

    const EVENTS: [HapticEvent; 14] = [
        HapticEvent::RingHover,
        HapticEvent::RingSelect,
        HapticEvent::FolderOpen,
        HapticEvent::DialNotch,
        HapticEvent::DpiChange,
        HapticEvent::HostSwitch,
        HapticEvent::SmartShiftToggle,
        HapticEvent::SmartActionDone,
        HapticEvent::LowBattery,
        HapticEvent::AppSwitch,
        HapticEvent::DesktopSwitch,
        HapticEvent::TimerAlarm,
        HapticEvent::ToggleStateChanged,
        HapticEvent::CopyPaste,
    ];
}
