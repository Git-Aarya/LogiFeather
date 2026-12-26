//! Button assignments on a drawing of the device, with a second G-Shift layer.

use super::picker::{Picker, Target};
use super::*;
use crate::catalog;
use crate::config::{trigger_to_key, AppProfileRule, Bindings};
use crate::remap::gesture_preset_action;
use crate::types::{ControlHotspot, DeviceSilhouette, GesturePreset, SilhouetteKind, ThumbwheelMode};
use crate::ui::{art, keys};

/// Where the action of a control is stored.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Binding {
    pub device_id: String,
    pub scope: Scope,
    pub gshift: bool,
    pub trigger: LogicalTrigger,
}

impl Binding {
    fn profile<'a>(&self, config: &'a AppConfig) -> Option<&'a AppProfileRule> {
        match self.scope {
            Scope::Profile(i) => config.app_profiles.get(i),
            _ => None,
        }
    }

    fn device(&self) -> Option<&str> {
        (self.scope != Scope::Global).then_some(self.device_id.as_str())
    }

    /// The action stored in exactly this place.
    fn own<'a>(&self, config: &'a AppConfig) -> Option<&'a RemapAction> {
        let layers: (&Bindings, &Bindings) = match self.scope {
            Scope::Global => (&config.global_bindings, &config.global_gshift_bindings),
            Scope::Device => {
                let device = config.devices.get(&self.device_id)?;
                (&device.bindings, &device.gshift_bindings)
            }
            Scope::Profile(i) => {
                let profile = config.app_profiles.get(i)?;
                (&profile.bindings, &profile.gshift_bindings)
            }
        };
        let layer = if self.gshift { layers.1 } else { layers.0 };
        layer.get(&trigger_to_key(self.trigger))
    }

    /// The action that runs, whether it is stored here or inherited.
    pub fn effective(&self, config: &AppConfig) -> RemapAction {
        let profile = self.profile(config);
        let found = config.resolve_binding_in(profile, self.device(), self.trigger, self.gshift);
        let action = found.cloned().unwrap_or_default();
        let RemapAction::Gesture { threshold_px, .. } = action else {
            return action;
        };
        let preset = config.gesture_preset_in(profile, self.device());
        gesture_preset_action(preset, threshold_px).unwrap_or(action)
    }

    /// Stores `action`, or removes it so that the control inherits one again.
    pub fn store(&self, config: &mut AppConfig, action: Option<RemapAction>) {
        let (normal, shifted, modes) = match self.scope {
            Scope::Global => (
                &mut config.global_bindings,
                &mut config.global_gshift_bindings,
                None,
            ),
            Scope::Device => {
                let device = config.devices.entry(self.device_id.clone()).or_default();
                let modes = (&mut device.thumbwheel_mode, &mut device.gesture_preset);
                (
                    &mut device.bindings,
                    &mut device.gshift_bindings,
                    Some(modes),
                )
            }
            Scope::Profile(i) => {
                let Some(profile) = config.app_profiles.get_mut(i) else {
                    return;
                };
                let modes = (&mut profile.thumbwheel_mode, &mut profile.gesture_preset);
                (
                    &mut profile.bindings,
                    &mut profile.gshift_bindings,
                    Some(modes),
                )
            }
        };
        if let (Some((wheel, gesture)), Some(action)) = (modes, &action) {
            // A fixed wheel mode or gesture preset would hide the new action.
            if is_thumbwheel(self.trigger) {
                *wheel = Some(ThumbwheelMode::Custom);
            }
            if matches!(action, RemapAction::Gesture { .. }) {
                *gesture = Some(GesturePreset::Custom);
            }
        }
        let layer = if self.gshift { shifted } else { normal };
        let key = trigger_to_key(self.trigger);
        match action {
            Some(action) => layer.insert(key, action),
            None => layer.remove(&key),
        };
    }
}

fn is_thumbwheel(trigger: LogicalTrigger) -> bool {
    matches!(
        trigger,
        LogicalTrigger::ThumbwheelLeft | LogicalTrigger::ThumbwheelRight
    )
}

/// Whether the device reports the control, so that an assignment can work.
fn is_reported(device: &DeviceSnapshot, trigger: LogicalTrigger) -> bool {
    match trigger {
        LogicalTrigger::MouseBack | LogicalTrigger::MouseForward | LogicalTrigger::MouseMiddle => {
            true
        }
        _ if is_thumbwheel(trigger) => device.thumbwheel.is_some(),
        _ => device
            .controls
            .iter()
            .any(|c| c.divertable && catalog::cid_to_logical_trigger(c.cid) == Some(trigger)),
    }
}

pub(super) fn silhouette_of(device: &DeviceSnapshot) -> DeviceSilhouette {
    let known = device.silhouette.clone();
    known.unwrap_or_else(|| catalog::silhouette(device.kind, &device.name, &device.controls))
}

/// HID usage of the function key behind a control ID.
fn function_key(cid: u16) -> Option<u8> {
    (0xE0..=0xEB)
        .contains(&cid)
        .then(|| 0x3A + (cid - 0xE0) as u8)
}

/// The five directions of a gesture, click first.
pub(super) fn gesture_parts(action: &mut RemapAction) -> Option<[&mut RemapAction; 5]> {
    match action {
        RemapAction::Gesture {
            click,
            up,
            down,
            left,
            right,
            ..
        } => Some([click, up, down, left, right].map(|part| &mut **part)),
        _ => None,
    }
}

const DIRECTIONS: [&str; 5] = ["Click", "Up", "Down", "Left", "Right"];

impl Studio {
    pub(super) fn assignments_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let config = self.data.config.clone();
        let mut y = self.scope_row(ui, &config, (x, y, w));
        if !config.general.enable_remapping {
            let mut card = ui.card(Id("remap-off", 0), x, y, w, "");
            let sub = "Every control works as it does without LogiFeather.";
            if ui.toggle(&mut card, "Assignments are turned off", sub, false) {
                self.edit(|c| c.general.enable_remapping = true);
            }
            y = ui.end_card(card);
        }

        let mut shape = silhouette_of(device);
        shape.hotspots.sort_by(|a, b| a.y.total_cmp(&b.y));
        if shape.hotspots.is_empty() {
            let text = "This device has no buttons that can be assigned.";
            return self.empty_page(ui, (x, y, w), "No assignable controls", text);
        }
        let known = |t: &LogicalTrigger| shape.hotspots.iter().any(|h| h.trigger == *t);
        let first = shape.hotspots[0].trigger;
        let selected = self.control.filter(known).unwrap_or(first);
        self.control = Some(selected);

        let mut card = ui.card(Id("drawing", 0), x, y, w, "");
        if art::is_keyboard(shape.kind) {
            self.keyboard_drawing(ui, &mut card, device, &shape);
        } else {
            self.mouse_drawing(ui, &mut card, device, &shape);
        }
        if self.gshift {
            ui.note(
                &mut card,
                "These actions run while a control assigned to G-Shift is held.",
            );
        }
        let y = ui.end_card(card);
        let hotspot = shape.hotspots.iter().find(|h| h.trigger == selected);
        self.inspector(ui, device, hotspot.unwrap(), (x, y, w))
    }

    fn scope_row(&mut self, ui: &mut Ui, config: &AppConfig, (x, y, w): At) -> f32 {
        let mut names = vec!["This device".to_owned(), "All devices".to_owned()];
        names.extend(config.app_profiles.iter().map(|p| p.name.clone()));
        let current = match self.scope {
            Scope::Device => 0,
            Scope::Global => 1,
            Scope::Profile(i) => i + 2,
        };
        let label = RectF::xywh(x + 2.0, y, 76.0, 32.0);
        ui.text(label, "Applies to", F::Small, COLOR_TEXT_TERTIARY, Left);
        let menu = RectF::xywh(x + 74.0, y, 220.0, 32.0);
        let name = names[current].clone();
        if let Some(i) = ui.select(Id("scope", 0), menu, &name, Some(current), || names) {
            self.scope = match i {
                0 => Scope::Device,
                1 => Scope::Global,
                _ => Scope::Profile(i - 2),
            };
        }
        let layers = RectF::xywh(x + w - 220.0, y, 220.0, 32.0);
        let options = [("Normal", !self.gshift), ("G-Shift", self.gshift)];
        if let Some(i) = ui.segmented(layers, &options) {
            self.gshift = i == 1;
        }
        y + 32.0 + GAP
    }

    fn binding(&self, device: &DeviceSnapshot, trigger: LogicalTrigger) -> Binding {
        Binding {
            device_id: device.id.clone(),
            scope: self.scope,
            gshift: self.gshift,
            trigger,
        }
    }

    fn mouse_drawing(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        device: &DeviceSnapshot,
        shape: &DeviceSilhouette,
    ) {
        const CHIP: (f32, f32) = (202.0, 44.0);
        const PER_SIDE: usize = 5;
        let row = card.row(312.0);
        let drawing = RectF::xywh(row.center().0 - 95.0, row.top + 4.0, 190.0, 300.0);
        if shape.kind != SilhouetteKind::Generic {
            art::draw_mouse(&mut ui.cv, shape.kind, drawing);
        }
        // Chips go to the nearer side unless it is full.
        let mut by_x: Vec<usize> = (0..shape.hotspots.len()).collect();
        by_x.sort_by(|a, b| shape.hotspots[*a].x.total_cmp(&shape.hotspots[*b].x));
        let near = by_x.iter().filter(|i| shape.hotspots[**i].x < 0.35).count();
        let left = near
            .min(PER_SIDE)
            .max(by_x.len().saturating_sub(PER_SIDE).min(PER_SIDE));
        let (left_side, right_side) = by_x.split_at(left);
        let mut dots = Vec::new();
        for (side, on_left) in [(left_side, true), (right_side, false)] {
            let mut side = side.to_vec();
            side.sort_unstable();
            let space = row.height() / side.len().max(PER_SIDE) as f32;
            let top = row.center().1 - space * side.len() as f32 * 0.5;
            for (line, index) in side.into_iter().enumerate() {
                let hotspot = &shape.hotspots[index];
                let cy = top + (line as f32 + 0.5) * space;
                let (chip_x, edge, bend) = if on_left {
                    (row.left, row.left + CHIP.0, 16.0)
                } else {
                    (row.right - CHIP.0, row.right - CHIP.0, -16.0)
                };
                let h = CHIP.1.min(space - 4.0);
                let chip = RectF::xywh(chip_x, cy - h * 0.5, CHIP.0, h);
                let spot = (
                    drawing.left + hotspot.x * drawing.width(),
                    drawing.top + hotspot.y * drawing.height(),
                );
                let color = if self.control == Some(hotspot.trigger) {
                    COLOR_ACCENT_TEXT
                } else {
                    COLOR_TEXT_TERTIARY.with_alpha(120)
                };
                ui.cv
                    .stroke_path(&[(edge, cy), (edge + bend, cy), spot], 1.2, color);
                self.control_chip(ui, chip, device, hotspot);
                dots.push((spot, hotspot));
            }
        }
        // On top of every line.
        for (spot, hotspot) in dots {
            self.control_dot(ui, spot, device, hotspot);
        }
    }

    fn control_chip(
        &mut self,
        ui: &mut Ui,
        chip: RectF,
        device: &DeviceSnapshot,
        hotspot: &ControlHotspot,
    ) {
        if ui.clicked(chip) {
            self.control = Some(hotspot.trigger);
        }
        let selected = self.control == Some(hotspot.trigger);
        let fill = if selected || ui.hovered(chip) {
            COLOR_SURFACE_HOVER
        } else {
            COLOR_SURFACE_RAISED
        };
        ui.cv.fill_rounded_rect(chip, 10.0, fill);
        let border = if selected { COLOR_ACCENT } else { COLOR_BORDER };
        ui.cv.stroke_rounded_rect(chip, 10.0, 1.2, border);
        let binding = self.binding(device, hotspot.trigger);
        let config = &self.data.config;
        let title = action_label(config, &binding.effective(config));
        let color = if is_reported(device, hotspot.trigger) {
            COLOR_TEXT_PRIMARY
        } else {
            COLOR_TEXT_TERTIARY
        };
        let (_, cy) = chip.center();
        let text = chip.inset(11.0, 0.0);
        let name = RectF::new(text.left, cy - 18.0, text.right, cy - 1.0);
        ui.text(name, &hotspot.label, F::Small, COLOR_TEXT_TERTIARY, Left);
        let action = RectF::new(text.left, cy - 1.0, text.right, cy + 18.0);
        ui.text(action, &title, F::Body, color, Left);
    }

    fn control_dot(
        &mut self,
        ui: &mut Ui,
        (x, y): (f32, f32),
        device: &DeviceSnapshot,
        hotspot: &ControlHotspot,
    ) {
        if ui.clicked(RectF::xywh(x - 9.0, y - 9.0, 18.0, 18.0)) {
            self.control = Some(hotspot.trigger);
        }
        let assigned = self.binding(device, hotspot.trigger);
        let assigned = assigned.effective(&self.data.config) != RemapAction::Passthrough;
        let selected = self.control == Some(hotspot.trigger);
        if selected {
            ui.cv.fill_circle(x, y, 10.0, COLOR_ACCENT.with_alpha(110));
        }
        ui.cv.fill_circle(x, y, 6.0, COLOR_TEXT_PRIMARY);
        let color = if assigned || selected {
            COLOR_ACCENT
        } else {
            COLOR_TEXT_TERTIARY
        };
        ui.cv.fill_circle(x, y, 4.2, color);
    }

    fn keyboard_drawing(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        device: &DeviceSnapshot,
        shape: &DeviceSilhouette,
    ) {
        let on_key = |usage: u8| {
            let mut spots = shape.hotspots.iter();
            spots.find(|h| function_key(h.cid) == Some(usage))
        };
        let case = draw_keyboard(ui, shape.kind, (card.x, card.y, card.w), |ui, key, rect| {
            let Some(hotspot) = on_key(key.usage) else {
                return (Rgba::hex(0x24272F), COLOR_TEXT_TERTIARY);
            };
            if ui.clicked(rect) {
                self.control = Some(hotspot.trigger);
            }
            let binding = self.binding(device, hotspot.trigger);
            let action = binding.effective(&self.data.config);
            if self.control == Some(hotspot.trigger) {
                (COLOR_ACCENT, COLOR_TEXT_PRIMARY)
            } else if ui.hovered(rect) {
                (Rgba::hex(0x4B5162), COLOR_TEXT_PRIMARY)
            } else if action != RemapAction::Passthrough {
                (Rgba::hex(0x16296B), COLOR_TEXT_PRIMARY)
            } else {
                (Rgba::hex(0x343844), COLOR_TEXT_PRIMARY)
            }
        });
        card.y = case.bottom + 10.0;
        // Controls without a key on the drawing.
        let drawn = |h: &&ControlHotspot| function_key(h.cid).is_none();
        let others: Vec<_> = shape.hotspots.iter().filter(drawn).collect();
        let options: Vec<_> = others
            .iter()
            .map(|h| (h.label.as_str(), self.control == Some(h.trigger)))
            .collect();
        if options.is_empty() {
            return;
        }
        if let Some(i) = ui.pills(card, &options) {
            self.control = Some(others[i].trigger);
        }
    }

    fn inspector(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        hotspot: &ControlHotspot,
        (x, y, w): At,
    ) -> f32 {
        let config = self.data.config.clone();
        let binding = self.binding(device, hotspot.trigger);
        let own = binding.own(&config).is_some();
        let action = binding.effective(&config);
        let mut card = ui.card(Id("inspector", 0), x, y, w, &hotspot.label);
        let origin = match (own, &action) {
            (true, _) => "Set here",
            (false, RemapAction::Passthrough) => "Not changed",
            (false, _) => "Inherited from a more general setting",
        };
        let title = action_label(&config, &action);
        let control = ui.label(&mut card, &title, origin, 312.0);
        let button = |i: f32, w: f32| RectF::xywh(control.right - i, control.top, w, 28.0);
        if ui.button(button(110.0, 110.0), "Change", Style::Primary) {
            let target = Target::Control(binding.clone());
            self.picker = Some(Picker::new(target, &hotspot.label, &action));
            self.scroll = 0.0;
        }
        if own && ui.button(button(188.0, 72.0), "Reset", Style::Normal) {
            let binding = binding.clone();
            self.edit(move |config| binding.store(config, None));
        }
        let held = matches!(
            action,
            RemapAction::Passthrough
                | RemapAction::Disabled
                | RemapAction::Gesture { .. }
                | RemapAction::GShiftHold
                | RemapAction::DpiShiftHold
        );
        if !held && ui.button(button(266.0, 72.0), "Try it", Style::Normal) {
            self.outbox.push(DeckEvent::Run(action.clone()));
        }
        if !is_reported(device, hotspot.trigger) {
            let text = "This device does not report the control, so an assignment may not respond.";
            ui.note(&mut card, text);
        }
        if matches!(action, RemapAction::Gesture { .. }) {
            self.gesture_editor(ui, &mut card, &binding, action, &hotspot.label);
        }
        if is_thumbwheel(hotspot.trigger) {
            self.wheel_mode_row(ui, &mut card, &binding);
        }
        ui.end_card(card)
    }

    fn wheel_mode_row(&mut self, ui: &mut Ui, card: &mut Card, binding: &Binding) {
        let config = self.data.config.clone();
        let mode = config.thumbwheel_mode_in(binding.profile(&config), binding.device());
        let mode = mode.unwrap_or_default();
        if self.scope == Scope::Global {
            return;
        }
        let modes = ThumbwheelMode::all();
        let chosen = ui.select_row(
            card,
            Id("wheel-mode", 0),
            ("Thumbwheel function", "Custom runs the action of each direction."),
            mode.label(),
            modes.iter().position(|m| *m == mode),
            || modes.iter().map(|m| m.label().to_owned()).collect(),
        );
        if let Some(i) = chosen {
            let (mode, binding) = (Some(modes[i]), binding.clone());
            self.edit(move |config| match binding.scope {
                Scope::Profile(i) => {
                    if let Some(profile) = config.app_profiles.get_mut(i) {
                        profile.thumbwheel_mode = mode;
                    }
                }
                _ => {
                    let device = config.devices.entry(binding.device_id).or_default();
                    device.thumbwheel_mode = mode;
                }
            });
        }
    }

    fn gesture_editor(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        binding: &Binding,
        mut action: RemapAction,
        label: &str,
    ) {
        let RemapAction::Gesture { threshold_px, .. } = action else {
            return;
        };
        let presets: Vec<_> = GesturePreset::all()
            .iter()
            .filter_map(|p| Some((p.label(), gesture_preset_action(*p, threshold_px)?)))
            .collect();
        let options: Vec<_> = presets.iter().map(|(l, a)| (*l, *a == action)).collect();
        if let Some(i) = ui.pills(card, &options) {
            let (binding, preset) = (binding.clone(), presets[i].1.clone());
            self.edit(move |config| binding.store(config, Some(preset)));
        }

        let pad = card.row(150.0);
        let config = self.data.config.clone();
        let (cx, cy) = (pad.center().0, pad.top + 70.0);
        let spots = [(0.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)];
        let parts = gesture_parts(&mut action).unwrap();
        for (i, part) in parts.into_iter().enumerate() {
            let (dx, dy) = spots[i];
            let cell = RectF::xywh(cx + dx * 222.0 - 105.0, cy + dy * 48.0 - 21.0, 210.0, 42.0);
            if ui.clicked(cell) {
                let title = format!("{label}, {}", DIRECTIONS[i].to_lowercase());
                let target = Target::Gesture(binding.clone(), i);
                self.picker = Some(Picker::new(target, &title, part));
                self.scroll = 0.0;
            }
            let fill = if ui.hovered(cell) {
                COLOR_SURFACE_HOVER
            } else {
                COLOR_SURFACE_RAISED
            };
            ui.cv.fill_rounded_rect(cell, 10.0, fill);
            ui.cv.stroke_rounded_rect(cell, 10.0, 1.0, COLOR_BORDER);
            let text = cell.inset(10.0, 0.0);
            let name = RectF::new(text.left, cell.top + 3.0, text.right, cell.top + 19.0);
            ui.text(name, DIRECTIONS[i], F::Small, COLOR_TEXT_TERTIARY, Center);
            let title = RectF::new(text.left, cell.top + 18.0, text.right, cell.bottom - 3.0);
            let action = short_title(&config, part);
            ui.text(title, &action, F::Small, COLOR_TEXT_PRIMARY, Center);
        }
        let value = threshold_px as f32;
        let id = Id("gesture-distance", 0);
        let show = |v: f32| format!("{v:.0} px");
        if let Some(v) = ui.slider_row(card, id, "Distance", value, (10.0, 150.0), show) {
            if let RemapAction::Gesture { threshold_px, .. } = &mut action {
                *threshold_px = v.round() as i32;
            }
            let binding = binding.clone();
            self.edit(move |config| binding.store(config, Some(action)));
        }
    }
}

/// Draws a keyboard. `face` handles input on a key and returns its color and that of its text.
pub(super) fn draw_keyboard(
    ui: &mut Ui,
    kind: SilhouetteKind,
    (x, y, w): At,
    mut face: impl FnMut(&mut Ui, &keys::Key, RectF) -> (Rgba, Rgba),
) -> RectF {
    let (unit, left, top, case) = art::draw_case(&mut ui.cv, kind, x, y, w);
    for key in keys::layout(kind) {
        let rect = RectF::xywh(
            left + key.rect.left * unit + 1.0,
            top + key.rect.top * unit + 1.0,
            key.rect.width() * unit - 2.0,
            key.rect.height() * unit - 2.0,
        );
        let (fill, text) = face(ui, &key, rect);
        ui.cv.fill_rounded_rect(rect, 4.0, fill);
        ui.text(rect, keys::cap(key.name), F::Mono, text, Center);
    }
    case
}
