//! Button assignments on a drawing of the mouse, with a second G-Shift layer.

use super::editor::can_try;
use super::picker::{Picker, Target};
use super::*;
use crate::catalog;
use crate::config::{trigger_to_key, AppProfileRule, Bindings};
use crate::remap::gesture_preset_action;
use crate::types::{
    ControlHotspot, CustomAdjustmentConfig, DeviceSilhouette, GesturePreset, SilhouetteKind,
    ThumbwheelMode,
};
use crate::ui::art;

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

/// What the user asks for next to an action.
pub(super) enum Press {
    Change,
    Reset,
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

/// One of the three actions of a custom adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Turn {
    Clockwise,
    Counterclockwise,
    Press,
}

const TURNS: [(Turn, &str); 3] = [
    (Turn::Counterclockwise, "Counterclockwise"),
    (Turn::Press, "Press"),
    (Turn::Clockwise, "Clockwise"),
];

/// Menu of the custom adjustments. Returns the ID of the one that was chosen.
pub(super) fn adjustment_menu(
    ui: &mut Ui,
    card: &mut Card,
    id: Id,
    config: &AppConfig,
    current: Option<&str>,
) -> Option<String> {
    let all = &config.custom_adjustments;
    if all.is_empty() {
        ui.note(card, "Create a custom adjustment under the buttons of this device first.");
        return None;
    }
    let now = current.and_then(|id| all.iter().position(|a| a.id == id));
    let label = now.map_or("Choose one", |i| &all[i].name);
    let names = || all.iter().map(|a| a.name.clone()).collect();
    let title = ("Custom adjustment", "Its actions run when the wheel turns.");
    let chosen = ui.select_row(card, id, title, label, now, names)?;
    Some(all[chosen].id.clone())
}

impl Studio {
    pub(super) fn assignments_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let config = self.data.config.clone();
        if device.supports_keycontrol() {
            return self.keyboard_page(ui, &config, device, (x, y, w));
        }
        self.scope_menu(ui, &config, (x, y), true);
        let layers = RectF::xywh(x + w - 220.0, y, 220.0, 32.0);
        let options = [("Normal", !self.gshift), ("G-Shift", self.gshift)];
        if let Some(i) = ui.segmented(layers, &options) {
            self.gshift = i == 1;
        }
        let y = self.remapping_notice(ui, &config, (x, y + 32.0 + GAP, w));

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
        self.mouse_drawing(ui, &mut card, device, &shape);
        if self.gshift {
            ui.note(
                &mut card,
                "These actions run while a control assigned to G-Shift is held.",
            );
        }
        let y = ui.end_card(card);
        let hotspot = shape.hotspots.iter().find(|h| h.trigger == selected);
        let binding = self.binding(device, selected, self.gshift);
        let y = self.inspector(ui, device, hotspot.unwrap(), binding, (x, y, w));
        self.adjustments_card(ui, &config, (x, y, w))
    }

    pub(super) fn remapping_notice(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        (x, y, w): At,
    ) -> f32 {
        if config.general.enable_remapping {
            return y;
        }
        let mut card = ui.card(Id("remap-off", 0), x, y, w, "");
        let sub = "Every control works as it does without LogiFeather.";
        if ui.toggle(&mut card, "Assignments are turned off", sub, false) {
            self.edit(|c| c.general.enable_remapping = true);
        }
        ui.end_card(card)
    }

    /// Menu of the places where assignments can be stored.
    pub(super) fn scope_menu(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        (x, y): (f32, f32),
        with_global: bool,
    ) {
        let mut scopes = vec![(Scope::Device, "This device".to_owned())];
        if with_global {
            scopes.push((Scope::Global, "All devices".to_owned()));
        }
        let profiles = config.app_profiles.iter().enumerate();
        scopes.extend(profiles.map(|(i, p)| (Scope::Profile(i), p.name.clone())));
        let current = scopes.iter().position(|(scope, _)| *scope == self.scope);
        let label = RectF::xywh(x + 2.0, y, 76.0, 32.0);
        ui.text(label, "Applies to", F::Small, COLOR_TEXT_TERTIARY, Left);
        let menu = RectF::xywh(x + 74.0, y, 220.0, 32.0);
        let name = &scopes[current.unwrap_or(0)].1;
        let names = || scopes.iter().map(|(_, name)| name.clone()).collect();
        if let Some(i) = ui.select(Id("scope", 0), menu, name, current, names) {
            self.scope = scopes[i].0;
        }
    }

    pub(super) fn binding(
        &self,
        device: &DeviceSnapshot,
        trigger: LogicalTrigger,
        gshift: bool,
    ) -> Binding {
        Binding {
            device_id: device.id.clone(),
            scope: self.scope,
            gshift,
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
        let binding = self.binding(device, hotspot.trigger, self.gshift);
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
        let assigned = self.binding(device, hotspot.trigger, self.gshift);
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

    /// Shows an action with buttons to change it, reset it and try it.
    pub(super) fn action_row(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        action: &RemapAction,
        origin: &str,
        own: bool,
    ) -> Option<Press> {
        let title = action_label(&self.data.config, action);
        let control = ui.label(card, &title, origin, 312.0);
        let button = |i: f32, w: f32| RectF::xywh(control.right - i, control.top, w, 28.0);
        let mut press = None;
        if ui.button(button(110.0, 110.0), "Change", Style::Primary) {
            press = Some(Press::Change);
        }
        if own && ui.button(button(188.0, 72.0), "Reset", Style::Normal) {
            press = Some(Press::Reset);
        }
        let harmless = can_try(&self.data.config, action);
        if harmless && ui.button(button(266.0, 72.0), "Try it", Style::Normal) {
            self.outbox.push(DeckEvent::Run(action.clone()));
        }
        press
    }

    pub(super) fn inspector(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        hotspot: &ControlHotspot,
        binding: Binding,
        (x, y, w): At,
    ) -> f32 {
        let config = self.data.config.clone();
        let own = binding.own(&config).is_some();
        let action = binding.effective(&config);
        let mut card = ui.card(Id("inspector", 0), x, y, w, &hotspot.label);
        let origin = match (own, &action) {
            (true, _) => "Set here",
            (false, RemapAction::Passthrough) => "Not changed",
            (false, _) => "Inherited from a more general setting",
        };
        match self.action_row(ui, &mut card, &action, origin, own) {
            Some(Press::Change) => {
                let target = Target::Control(binding.clone());
                self.picker = Some(Picker::new(target, &hotspot.label, &action));
                self.scroll = 0.0;
            }
            Some(Press::Reset) => {
                let binding = binding.clone();
                self.edit(move |config| binding.store(config, None));
            }
            None => {}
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
        if mode != ThumbwheelMode::CustomAdjustment {
            return;
        }
        let profile = binding.profile(&config);
        let own = profile.and_then(|p| p.thumbwheel_adjustment_id.as_deref());
        let device = config.devices.get(&binding.device_id);
        let current = own.or_else(|| device?.thumbwheel_adjustment_id.as_deref());
        let id = Id("wheel-adjustment", 0);
        if let Some(chosen) = adjustment_menu(ui, card, id, &config, current) {
            let binding = binding.clone();
            self.edit(move |config| match binding.scope {
                Scope::Profile(i) => {
                    if let Some(profile) = config.app_profiles.get_mut(i) {
                        profile.thumbwheel_adjustment_id = Some(chosen);
                    }
                }
                _ => {
                    let device = config.devices.entry(binding.device_id).or_default();
                    device.thumbwheel_adjustment_id = Some(chosen);
                }
            });
        }
    }

    // --- Custom adjustments ----------------------------------------------------------------

    /// Adds an adjustment with a name of its own and returns it.
    pub(super) fn new_adjustment(&mut self) -> CustomAdjustmentConfig {
        let known = &self.data.config.custom_adjustments;
        let is_free = |n: &usize| {
            let id = format!("adjustment-{n}");
            known.iter().all(|a| a.id != id)
        };
        let n = (known.len() + 1..).find(is_free).unwrap();
        let adjustment = CustomAdjustmentConfig {
            id: format!("adjustment-{n}"),
            name: format!("Adjustment {n}"),
            ..Default::default()
        };
        let new = adjustment.clone();
        self.edit(move |config| config.custom_adjustments.push(new));
        adjustment
    }

    fn edit_adjustment(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut CustomAdjustmentConfig) + 'static,
    ) {
        let id = id.to_owned();
        self.edit(move |config| {
            if let Some(found) = config.custom_adjustments.iter_mut().find(|a| a.id == id) {
                change(found);
            }
        });
    }

    pub(super) fn set_adjustment_action(&mut self, id: &str, turn: Turn, action: RemapAction) {
        self.edit_adjustment(id, move |adjustment| match turn {
            Turn::Clockwise => *adjustment.cw_action = action,
            Turn::Counterclockwise => *adjustment.ccw_action = action,
            Turn::Press => {
                let action = Some(action).filter(|a| *a != RemapAction::Disabled);
                adjustment.press_action = action.map(Box::new);
            }
        });
    }

    pub(super) fn adjustments_card(&mut self, ui: &mut Ui, config: &AppConfig, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("adjustments", 0), x, y, w, "Custom adjustments");
        let text = "An adjustment has one action for each direction of a turn and one for a press. \
                    Use it for the thumbwheel, a dial on the ring, or single keys and buttons.";
        ui.note(&mut card, text);
        for (i, adjustment) in config.custom_adjustments.iter().enumerate() {
            let row = card.row(40.0);
            let name = RectF::xywh(row.left, row.top + 6.0, 260.0, 30.0);
            let id = Id("adjustment-name", i);
            if let Some(typed) = ui.field(id, name, &adjustment.name, "Name") {
                let typed = typed.trim().to_owned();
                if !typed.is_empty() {
                    self.edit_adjustment(&adjustment.id, move |a| a.name = typed);
                }
            }
            let delete = RectF::xywh(row.right - 100.0, name.top, 100.0, 30.0);
            if ui.confirm_button(Id("adjustment-delete", i), delete, "Delete") {
                let id = adjustment.id.clone();
                self.edit(move |config| remove_adjustment(config, &id));
            }
            let row = card.row(56.0);
            let cell_w = (row.width() - 16.0) / 3.0;
            for (column, (turn, title)) in TURNS.into_iter().enumerate() {
                let left = row.left + column as f32 * (cell_w + 8.0);
                let cell = RectF::xywh(left, row.top + 2.0, cell_w, 44.0);
                let action = match turn {
                    Turn::Clockwise => Some(&adjustment.cw_action),
                    Turn::Counterclockwise => Some(&adjustment.ccw_action),
                    Turn::Press => adjustment.press_action.as_ref(),
                };
                let action = action.map_or(RemapAction::Disabled, |a| (**a).clone());
                if action_cell(ui, cell, title, &short_title(config, &action)) {
                    let title = format!("{}, {}", adjustment.name, title.to_lowercase());
                    let target = Target::Adjustment(adjustment.id.clone(), turn);
                    self.picker = Some(Picker::new(target, &title, &action));
                    self.scroll = 0.0;
                }
            }
        }
        let row = card.row(38.0);
        let add = RectF::xywh(row.left, row.top + 6.0, 150.0, 30.0);
        if ui.button(add, "New adjustment", Style::Normal) {
            self.new_adjustment();
        }
        ui.end_card(card)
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
            if action_cell(ui, cell, DIRECTIONS[i], &short_title(&config, part)) {
                let title = format!("{label}, {}", DIRECTIONS[i].to_lowercase());
                let target = Target::Gesture(binding.clone(), i);
                self.picker = Some(Picker::new(target, &title, part));
                self.scroll = 0.0;
            }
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

/// Clickable box with the name of a direction above its action.
fn action_cell(ui: &mut Ui, cell: RectF, name: &str, action: &str) -> bool {
    let clicked = ui.clicked(cell);
    let fill = if ui.hovered(cell) {
        COLOR_SURFACE_HOVER
    } else {
        COLOR_SURFACE_RAISED
    };
    ui.cv.fill_rounded_rect(cell, 10.0, fill);
    ui.cv.stroke_rounded_rect(cell, 10.0, 1.0, COLOR_BORDER);
    let text = cell.inset(10.0, 0.0);
    let top = RectF::new(text.left, cell.top + 3.0, text.right, cell.top + 19.0);
    ui.text(top, name, F::Small, COLOR_TEXT_TERTIARY, Center);
    let bottom = RectF::new(text.left, cell.top + 18.0, text.right, cell.bottom - 3.0);
    ui.text(bottom, action, F::Small, COLOR_TEXT_PRIMARY, Center);
    clicked
}

/// Deletes an adjustment and everything that turns the thumbwheel into it.
fn remove_adjustment(config: &mut AppConfig, id: &str) {
    config.custom_adjustments.retain(|a| a.id != id);
    let devices = config.devices.values_mut().map(|d| &mut d.thumbwheel_adjustment_id);
    let profiles = config.app_profiles.iter_mut().map(|p| &mut p.thumbwheel_adjustment_id);
    for chosen in devices.chain(profiles) {
        if chosen.as_deref() == Some(id) {
            *chosen = None;
        }
    }
}
