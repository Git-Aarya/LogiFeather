//! Editor for the profiles stored in the device itself.

use std::path::Path;

use super::picker::chord_text;
use super::*;
use crate::types::{
    MouseButtonKind, OnboardButtonAction, OnboardButtonSlot, OnboardFunction, OnboardMode,
    RgbEffectKind, MAX_DPI_STAGES,
};
use crate::ui::keys;

const MAX_NAME: usize = 24;
const RATES: [u16; 4] = [125, 250, 500, 1000];
const EFFECTS: [RgbEffectKind; 6] = [
    RgbEffectKind::Off,
    RgbEffectKind::Static,
    RgbEffectKind::Breathing,
    RgbEffectKind::Cycle,
    RgbEffectKind::Wave,
    RgbEffectKind::Ripple,
];
const CONSUMER_KEYS: [(u16, &str); 8] = [
    (0xCD, "Play / Pause"),
    (0xB5, "Next Track"),
    (0xB6, "Previous Track"),
    (0xB7, "Stop Media"),
    (0xE9, "Volume Up"),
    (0xEA, "Volume Down"),
    (0xE2, "Mute Audio"),
    (0x192, "Calculator"),
];

/// Assignments that a menu can offer. Keys are recorded instead.
fn button_choices() -> Vec<OnboardButtonAction> {
    use MouseButtonKind::*;
    let mouse = [Left, Right, Middle, Back, Forward];
    let mut choices = vec![OnboardButtonAction::Disabled];
    choices.extend(mouse.map(|button| OnboardButtonAction::Mouse { button }));
    let functions = OnboardFunction::all().iter();
    choices.extend(functions.map(|f| OnboardButtonAction::Function { function: *f }));
    choices.extend(CONSUMER_KEYS.map(|(usage, _)| OnboardButtonAction::Consumer { usage }));
    choices
}

fn button_label(action: &OnboardButtonAction) -> String {
    match action {
        OnboardButtonAction::Disabled => "Disabled".to_owned(),
        OnboardButtonAction::Mouse { button } => button.label().to_owned(),
        OnboardButtonAction::Key { modifiers, usage } => {
            let key = keys::usage_name(*usage)
                .map_or_else(|| format!("Key {usage:#04x}"), |name| name.to_owned());
            chord_text(modifiers, &key)
        }
        OnboardButtonAction::Consumer { usage } => {
            let known = CONSUMER_KEYS.iter().find(|(u, _)| u == usage);
            known.map_or_else(
                || format!("Media key {usage:#06x}"),
                |(_, name)| (*name).to_owned(),
            )
        }
        OnboardButtonAction::Function { function } => function.label().to_owned(),
        OnboardButtonAction::Raw { .. } => "Stored macro".to_owned(),
    }
}

/// Takes the settings of `source` that `slot` can hold. Stored macros refer to memory of the
/// device they came from, so they stay where they are.
fn merge_slot(slot: &mut OnboardSlotProfile, source: OnboardSlotProfile) {
    for button in &mut slot.button_mappings {
        let same = |b: &&OnboardButtonSlot| {
            (b.button_index, b.gshift) == (button.button_index, button.gshift)
        };
        let new = source.button_mappings.iter().find(same);
        let is_raw = |a: &OnboardButtonAction| matches!(a, OnboardButtonAction::Raw { .. });
        if let Some(new) = new.filter(|new| !is_raw(&new.action) && !is_raw(&button.action)) {
            button.action = new.action.clone();
        }
    }
    let mut stages = source.dpi_stages;
    stages.truncate(MAX_DPI_STAGES);
    if !stages.is_empty() {
        let last = stages.len() as u8 - 1;
        slot.default_dpi_idx = source.default_dpi_idx.min(last);
        slot.shift_dpi_idx = source.shift_dpi_idx.filter(|i| *i <= last);
        slot.dpi_stages = stages;
    }
    slot.name = short_name(&source.name);
    if RATES.contains(&source.report_rate_hz) {
        slot.report_rate_hz = source.report_rate_hz;
    }
    if EFFECTS.contains(&source.lighting_effect) {
        slot.lighting_effect = source.lighting_effect;
    }
    slot.lighting_rgb = source.lighting_rgb;
    slot.lighting_brightness = source.lighting_brightness.min(100);
}

/// Shortens a name to what the firmware can store.
fn short_name(name: &str) -> String {
    let mut units = 0;
    let fits = |c: &char| {
        units += c.len_utf16();
        units <= MAX_NAME
    };
    name.trim().chars().take_while(fits).collect()
}

impl Studio {
    /// Slots of a device, with local copies of those that cannot be written.
    fn slots(&self, device: &DeviceSnapshot) -> Vec<OnboardSlotProfile> {
        let Some(memory) = &device.onboard_memory else {
            return Vec::new();
        };
        let saved = self.saved(&device.id).onboard_slots;
        let local = |slot: &OnboardSlotProfile| {
            let mut copies = saved.iter().filter(|_| !slot.hardware_writable);
            copies.find(|s| s.slot_index == slot.slot_index).cloned()
        };
        let slots = memory.slots.iter();
        slots.map(|s| local(s).unwrap_or_else(|| s.clone())).collect()
    }

    /// The slot being edited as it is stored, and with the edits.
    fn edited_slot(&self) -> Option<(String, OnboardSlotProfile, OnboardSlotProfile)> {
        let device = self.data.snapshots.get(self.device_index())?;
        let active = device.onboard_profiles.as_ref()?.active_slot;
        let index = self.onboard_slot.unwrap_or(active);
        let slots = self.slots(device);
        let wanted = slots.iter().find(|s| s.slot_index == index);
        let stored = wanted.or(slots.first())?.clone();
        let key = (device.id.clone(), stored.slot_index);
        let mut draft = self.drafts.get(&key).unwrap_or(&stored).clone();
        draft.enabled = stored.enabled;
        draft.hardware_writable = stored.hardware_writable;
        Some((key.0, stored, draft))
    }

    fn keep_draft(&mut self, id: String, stored: &OnboardSlotProfile, draft: OnboardSlotProfile) {
        let key = (id, draft.slot_index);
        if draft == *stored {
            self.drafts.remove(&key);
        } else {
            self.drafts.insert(key, draft);
        }
    }

    pub(super) fn set_onboard_key(&mut self, index: usize, modifiers: Vec<KeyMod>, key: &str) {
        let Some((id, stored, mut draft)) = self.edited_slot() else {
            return;
        };
        match (keys::usage_of(key), draft.button_mappings.get_mut(index)) {
            (Some(usage), Some(button)) => {
                button.action = OnboardButtonAction::Key { modifiers, usage };
            }
            _ => self.notice(format!("The device cannot store the key \"{key}\"")),
        }
        self.keep_draft(id, &stored, draft);
    }

    pub(super) fn import_slot(&mut self, path: &Path) {
        let read = || -> Result<OnboardSlotProfile, String> {
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            toml::from_str(&text).map_err(|e| e.message().to_owned())
        };
        let Some((id, stored, mut draft)) = self.edited_slot() else {
            return;
        };
        match read() {
            Ok(source) => {
                merge_slot(&mut draft, source);
                self.keep_draft(id, &stored, draft);
                self.notice("Profile imported. Write it to the device to use it.");
            }
            Err(error) => self.notice(format!("The profile could not be imported: {error}")),
        }
    }

    pub(super) fn export_slot(&mut self, path: &Path) {
        let Some((_, _, draft)) = self.edited_slot() else {
            return;
        };
        let written = toml::to_string_pretty(&draft)
            .map_err(|e| e.to_string())
            .and_then(|text| std::fs::write(path, text).map_err(|e| e.to_string()));
        match written {
            Ok(()) => self.notice("Profile exported"),
            Err(error) => self.notice(format!("The profile could not be exported: {error}")),
        }
    }

    pub(super) fn onboard_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let Some(onboard) = &device.onboard_profiles else {
            let text = "This device keeps no profiles of its own. LogiFeather applies its \
                        settings whenever the device connects.";
            return self.empty_page(ui, (x, y, w), "No onboard profiles", text);
        };
        if device.online
            && device.onboard_memory.is_none()
            && self.memory_requested.insert(device.id.clone())
        {
            self.outbox
                .push(DeckEvent::Hardware(HardwareCommand::ReadOnboardMemory {
                    device_id: device.id.clone(),
                }));
        }
        let y = self.device_notice(ui, device, (x, y, w));

        let mut card = ui.card(Id("onboard-mode", 0), x, y, w, "Who controls the device");
        let modes = [OnboardMode::SoftwareControl, OnboardMode::OnboardMemory];
        let row = card.row(36.0);
        let options = modes.map(|m| (m.label(), m == onboard.mode));
        if let Some(i) = ui.segmented(row, &options) {
            let command = HardwareCommand::SetOnboardMode {
                device_id: device.id.clone(),
                mode: modes[i],
                slot: onboard.active_slot,
            };
            self.save(&device.id, command);
        }
        card.y += 8.0;
        let text = match onboard.mode {
            OnboardMode::SoftwareControl => {
                "LogiFeather applies its own settings while it runs. The slots below take over on \
                 other computers."
            }
            OnboardMode::OnboardMemory => {
                "The device uses the active slot below, also without LogiFeather."
            }
        };
        ui.note(&mut card, text);
        let y = ui.end_card(card);

        let slots = self.slots(device);
        let Some((id, stored, mut draft)) = self.edited_slot() else {
            let text = "The profiles are being read from the device. If this takes longer than a \
                        few seconds, choose refresh at the top.";
            return self.empty_page(ui, (x, y, w), "Reading onboard memory", text);
        };
        let y = self.slot_strip(ui, device, &slots, (onboard.active_slot, draft.slot_index), (x, y, w));
        let y = self.slot_actions(ui, device, &stored, &mut draft, (x, y, w));

        let mut columns = Columns::new((x, y, w));
        columns.place(|at| slot_dpi_card(ui, device, &mut draft, at));
        columns.place(|at| self.slot_buttons_card(ui, &mut draft, at));
        if device.lighting.is_some() {
            columns.place(|at| slot_lighting_card(ui, &mut draft, at));
        }
        self.keep_draft(id, &stored, draft);
        columns.bottom()
    }

    fn slot_strip(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        slots: &[OnboardSlotProfile],
        (active, selected): (u8, u8),
        (x, y, w): At,
    ) -> f32 {
        let cell_w = (w - GAP * 4.0) / 5.0;
        for (i, slot) in slots.iter().enumerate() {
            let cell = RectF::xywh(x + i as f32 * (cell_w + GAP), y, cell_w, 62.0);
            if ui.clicked(cell) {
                self.onboard_slot = Some(slot.slot_index);
                self.capture = None;
            }
            let fill = if ui.hovered(cell) {
                COLOR_SURFACE_HOVER
            } else {
                COLOR_SURFACE
            };
            ui.cv.fill_rounded_rect(cell, 12.0, fill);
            let border = if slot.slot_index == selected {
                COLOR_ACCENT
            } else {
                COLOR_BORDER
            };
            ui.cv.stroke_rounded_rect(cell, 12.0, 1.3, border);
            let text = cell.inset(12.0, 0.0);
            let title = RectF::new(text.left, cell.top + 9.0, text.right, cell.top + 31.0);
            let fallback = format!("Slot {}", slot.slot_index);
            let name = if slot.name.is_empty() {
                &fallback
            } else {
                &slot.name
            };
            ui.text(title, name, F::Body, COLOR_TEXT_PRIMARY, Left);
            let key = (device.id.clone(), slot.slot_index);
            let (state, color) = if self.drafts.contains_key(&key) {
                ("Edited", COLOR_WARNING)
            } else if slot.slot_index == active {
                ("Active", COLOR_SUCCESS)
            } else if slot.enabled {
                ("Enabled", COLOR_TEXT_SECONDARY)
            } else {
                ("Disabled", COLOR_TEXT_TERTIARY)
            };
            let line = RectF::new(text.left, cell.top + 31.0, text.right, cell.bottom - 8.0);
            ui.text(line, state, F::Small, color, Left);
        }
        y + 62.0 + GAP
    }

    fn slot_actions(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        stored: &OnboardSlotProfile,
        draft: &mut OnboardSlotProfile,
        (x, y, w): At,
    ) -> f32 {
        let slot = draft.slot_index;
        let title = format!("Slot {slot}");
        let mut card = ui.card(Id("slot", 0), x, y, w, &title);
        let id = Id("slot-name", slot.into());
        if let Some(name) = ui.field_row(&mut card, id, "Name", &draft.name, "Unnamed") {
            draft.name = short_name(&name);
        }
        let device_id = device.id.clone();
        if stored.hardware_writable {
            let sub = "The profile button of the device skips disabled slots.";
            if ui.toggle(&mut card, "Slot enabled", sub, stored.enabled) {
                let command = HardwareCommand::SetOnboardSlotEnabled {
                    device_id: device_id.clone(),
                    slot,
                    enabled: !stored.enabled,
                };
                self.outbox.push(DeckEvent::Hardware(command));
            }
        } else {
            let text = "This device does not let LogiFeather write its slots. Edits are kept on \
                        this computer.";
            ui.note(&mut card, text);
        }
        let changed = draft != stored;
        let row = card.row(40.0);
        let mut x = row.left;
        let mut place = |w: f32| {
            let rect = RectF::xywh(x, row.top + 6.0, w, 30.0);
            x += w + 8.0;
            rect
        };
        let write = if stored.hardware_writable {
            "Write to device"
        } else {
            "Save"
        };
        let area = place(122.0);
        if changed {
            if ui.button(area, write, Style::Primary) {
                let profile = draft.clone();
                if stored.hardware_writable {
                    self.outbox
                        .push(DeckEvent::Hardware(HardwareCommand::WriteOnboardSlot {
                            device_id: device_id.clone(),
                            profile,
                        }));
                } else {
                    self.edit_device(&device_id, move |d| {
                        d.onboard_slots.retain(|s| s.slot_index != slot);
                        d.onboard_slots.push(profile);
                    });
                }
            }
            if ui.button(place(76.0), "Discard", Style::Normal) {
                *draft = stored.clone();
            }
        } else {
            ui.text(area, "No changes", F::Small, COLOR_TEXT_TERTIARY, Left);
        }
        let active = device.onboard_profiles.as_ref().map(|o| o.active_slot);
        if stored.enabled && active != Some(slot) && ui.button(place(84.0), "Activate", Style::Normal)
        {
            let command = HardwareCommand::SetOnboardMode {
                device_id: device_id.clone(),
                mode: OnboardMode::OnboardMemory,
                slot,
            };
            self.save(&device_id, command);
        }
        if stored.hardware_writable {
            let count = device.onboard_memory.as_ref().map_or(0, |m| m.slots.len()) as u8;
            let others: Vec<u8> = (1..=count).filter(|s| *s != slot).collect();
            let names = || others.iter().map(|s| format!("Replace slot {s}")).collect();
            if let Some(i) = ui.select(Id("slot-copy", 0), place(104.0), "Copy to", None, names) {
                let command = HardwareCommand::CopyOnboardSlot {
                    device_id: device_id.clone(),
                    from_slot: slot,
                    to_slot: others[i],
                };
                self.outbox.push(DeckEvent::Hardware(command));
            }
            let id = Id("slot-reset", slot.into());
            if ui.confirm_button(id, place(118.0), "Factory reset") {
                self.outbox
                    .push(DeckEvent::Hardware(HardwareCommand::ResetOnboardSlot {
                        device_id,
                        slot,
                    }));
            }
        }
        let right = RectF::xywh(row.right - 72.0, row.top + 6.0, 72.0, 30.0);
        if ui.button(right, "Export", Style::Normal) {
            let name = format!("{} slot {slot}.toml", device.name);
            self.pick_file(FileKind::SaveToml, &name, FilePurpose::ExportSlot);
        }
        let left = RectF::xywh(right.left - 80.0, right.top, 72.0, 30.0);
        if ui.button(left, "Import", Style::Normal) {
            self.pick_file(FileKind::OpenToml, "", FilePurpose::ImportSlot);
        }
        ui.end_card(card)
    }

    fn slot_buttons_card(
        &mut self,
        ui: &mut Ui,
        slot: &mut OnboardSlotProfile,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("slot-buttons", 0), x, y, w, "Buttons");
        if slot.button_mappings.iter().any(|b| b.gshift) {
            let row = card.row(34.0);
            let options = [("Normal", !self.gshift), ("G-Shift", self.gshift)];
            if let Some(i) = ui.segmented(row, &options) {
                self.gshift = i == 1;
                self.capture = None;
            }
            card.y += 6.0;
        } else {
            self.gshift = false;
        }
        let gshift = self.gshift;
        let buttons = slot.button_mappings.iter_mut().enumerate();
        for (i, button) in buttons.filter(|(_, b)| b.gshift == gshift) {
            let title = format!("Button {}", button.button_index + 1);
            let control = ui.label(&mut card, &title, "", 176.0);
            if let OnboardButtonAction::Raw { .. } = button.action {
                ui.text(control, "Stored macro", F::Small, COLOR_TEXT_TERTIARY, Right);
                continue;
            }
            if self.capture == Some(Capture::OnboardButton(i)) {
                if ui.button(control, "Press a key, or Esc", Style::Primary) {
                    self.capture = None;
                }
                continue;
            }
            let choices = button_choices();
            let current = choices.iter().position(|c| *c == button.action);
            let items = || {
                let names = choices.iter().map(button_label);
                ["Press a key".to_owned()].into_iter().chain(names).collect()
            };
            let label = button_label(&button.action);
            let id = Id("slot-button", i);
            match ui.select(id, control, &label, current.map(|c| c + 1), items) {
                Some(0) => self.capture = Some(Capture::OnboardButton(i)),
                Some(choice) => button.action = choices[choice - 1].clone(),
                None => {}
            }
        }
        ui.end_card(card)
    }
}

fn slot_dpi_card(
    ui: &mut Ui,
    device: &DeviceSnapshot,
    slot: &mut OnboardSlotProfile,
    (x, y, w): At,
) -> f32 {
    let title = if device.dpi.is_some() {
        "Pointer speed"
    } else {
        "Speed"
    };
    let mut card = ui.card(Id("slot-dpi", 0), x, y, w, title);
    if let Some(dpi) = &device.dpi {
        slot_stages(ui, &mut card, slot, (dpi.min_dpi, dpi.max_dpi.max(dpi.min_dpi)));
    }
    ui.note(&mut card, "Report rate in hertz");
    let labels = RATES.map(|r| r.to_string());
    let options: Vec<_> = labels
        .iter()
        .zip(RATES)
        .map(|(label, rate)| (label.as_str(), rate == slot.report_rate_hz))
        .collect();
    if let Some(i) = ui.pills(&mut card, &options) {
        slot.report_rate_hz = RATES[i];
    }
    ui.end_card(card)
}

fn slot_stages(ui: &mut Ui, card: &mut Card, slot: &mut OnboardSlotProfile, (min, max): (u16, u16)) {
    let mut remove = None;
    for (i, dpi) in slot.dpi_stages.iter_mut().enumerate() {
        let row = card.row(36.0);
        let field = RectF::xywh(row.left, row.top + 3.0, 84.0, 30.0);
        let id = Id("slot-dpi", usize::from(slot.slot_index) * 8 + i);
        if let Some(typed) = ui.field(id, field, &dpi.to_string(), "DPI") {
            if let Ok(value) = typed.trim().parse::<u16>() {
                *dpi = value.clamp(min, max);
            }
        }
        let index = i as u8;
        let default = RectF::xywh(row.left + 94.0, row.top + 4.0, 72.0, 28.0);
        if ui.pill(default, "Default", slot.default_dpi_idx == index) {
            slot.default_dpi_idx = index;
        }
        let shift = RectF::xywh(row.left + 172.0, row.top + 4.0, 60.0, 28.0);
        let is_shift = slot.shift_dpi_idx == Some(index);
        if ui.pill(shift, "Shift", is_shift) {
            slot.shift_dpi_idx = (!is_shift).then_some(index);
        }
        let delete = RectF::xywh(row.right - 30.0, row.top + 4.0, 30.0, 28.0);
        if i > 0 && ui.icon_button(delete, icon::DELETE, Style::Quiet) {
            remove = Some(index);
        }
    }
    if let Some(removed) = remove {
        slot.dpi_stages.remove(removed.into());
        let moved = |i: u8| i - u8::from(i >= removed && i > 0);
        let shift = slot.shift_dpi_idx.filter(|i| *i != removed);
        slot.shift_dpi_idx = shift.map(moved);
        slot.default_dpi_idx = moved(slot.default_dpi_idx);
    }
    if slot.dpi_stages.len() < MAX_DPI_STAGES {
        let row = card.row(38.0);
        let add = RectF::xywh(row.left, row.top + 4.0, 100.0, 28.0);
        if ui.button(add, "Add stage", Style::Normal) {
            let last = slot.dpi_stages.last().copied().unwrap_or(400);
            slot.dpi_stages.push(last.saturating_mul(2).clamp(min, max));
        }
    }
}

fn slot_lighting_card(ui: &mut Ui, slot: &mut OnboardSlotProfile, (x, y, w): At) -> f32 {
    let mut card = ui.card(Id("slot-lighting", 0), x, y, w, "Lighting");
    let chosen = ui.select_row(
        &mut card,
        Id("slot-effect", 0),
        ("Effect", ""),
        slot.lighting_effect.label(),
        EFFECTS.iter().position(|e| *e == slot.lighting_effect),
        || EFFECTS.iter().map(|e| e.label().to_owned()).collect(),
    );
    if let Some(i) = chosen {
        slot.lighting_effect = EFFECTS[i];
    }
    if let Some(rgb) = color_row(ui, &mut card, Id("slot-color", 0), slot.lighting_rgb) {
        slot.lighting_rgb = rgb;
    }
    let id = Id("slot-brightness", 0);
    let value = f32::from(slot.lighting_brightness);
    let show = |v: f32| format!("{v:.0}%");
    if let Some(v) = ui.slider_row(&mut card, id, "Brightness", value, (0.0, 100.0), show) {
        slot.lighting_brightness = v.round() as u8;
    }
    ui.end_card(card)
}

/// Swatches and a hex field. Returns a newly chosen color.
pub(super) fn color_row(ui: &mut Ui, card: &mut Card, id: Id, rgb: [u8; 3]) -> Option<[u8; 3]> {
    let mut chosen = None;
    let row = card.row(36.0);
    for (i, (_, swatch)) in RGB_SWATCH_PRESETS.iter().enumerate() {
        let area = RectF::xywh(row.left + i as f32 * 25.0, row.top + 5.0, 24.0, 26.0);
        if ui.clicked(area) {
            chosen = Some(*swatch);
        }
        let (cx, cy) = area.center();
        if *swatch == rgb {
            ui.cv.stroke_circle(cx, cy, 10.5, 1.5, COLOR_TEXT_PRIMARY);
        }
        ui.cv.fill_circle(cx, cy, 7.5, Rgba::from_rgb(*swatch, 255));
    }
    let field = RectF::xywh(row.right - 84.0, row.top + 3.0, 84.0, 30.0);
    if let Some(typed) = ui.field(id, field, &hex_color(rgb), "#RRGGBB") {
        chosen = parse_hex_color(&typed).or(chosen);
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_slots_keep_what_belongs_to_the_device() {
        let button = |button_index, gshift, action| OnboardButtonSlot {
            button_index,
            gshift,
            action,
        };
        let raw = OnboardButtonAction::Raw { bytes: [1, 2, 3, 4] };
        let key = OnboardButtonAction::Key {
            modifiers: vec![],
            usage: 4,
        };
        let mut slot = OnboardSlotProfile {
            slot_index: 2,
            enabled: true,
            hardware_writable: true,
            dpi_stages: vec![800],
            button_mappings: vec![
                button(0, false, raw.clone()),
                button(1, false, OnboardButtonAction::Disabled),
                button(1, true, OnboardButtonAction::Disabled),
            ],
            ..Default::default()
        };
        let source = OnboardSlotProfile {
            name: "A name that is longer than the firmware".into(),
            dpi_stages: vec![400; 9],
            default_dpi_idx: 8,
            shift_dpi_idx: Some(7),
            report_rate_hz: 8000,
            lighting_effect: RgbEffectKind::ScreenSampler,
            button_mappings: vec![
                button(0, false, key.clone()),
                button(1, false, key.clone()),
                button(1, true, raw.clone()),
                button(9, false, key.clone()),
            ],
            ..Default::default()
        };
        merge_slot(&mut slot, source);
        assert_eq!((slot.slot_index, slot.enabled), (2, true));
        assert!(slot.hardware_writable);
        let actions: Vec<_> = slot.button_mappings.into_iter().map(|b| b.action).collect();
        assert_eq!(actions, [raw, key, OnboardButtonAction::Disabled]);
        assert_eq!(slot.dpi_stages.len(), MAX_DPI_STAGES);
        assert_eq!((slot.default_dpi_idx, slot.shift_dpi_idx), (4, None));
        assert_eq!(slot.report_rate_hz, 1000);
        assert_eq!(slot.lighting_effect, RgbEffectKind::Static);
        assert_eq!(slot.name.encode_utf16().count(), MAX_NAME);
    }
}
