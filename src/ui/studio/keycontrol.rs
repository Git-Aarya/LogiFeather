//! KEYCONTROL: actions for every key of a keyboard on six layers.

use super::assignments::silhouette_of;
use super::picker::{Picker, Target};
use super::*;
use crate::config::{trigger_to_key, AppProfileRule, Bindings};
use crate::types::{ControlHotspot, DeviceKind, KeycontrolEntry, SilhouetteKind};
use crate::ui::{art, keys};

pub(super) const KEY: Rgba = Rgba::hex(0x2C303A);
pub(super) const KEY_HOVER: Rgba = Rgba::hex(0x4B5162);
pub(super) const KEY_DIM: Rgba = Rgba::hex(0x17191D);
const KEY_ASSIGNED: Rgba = Rgba::hex(0x16296B);

const F1: u8 = 0x3A;
const GSHIFT_CARD_H: f32 = 84.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Keys,
    Functions,
    Macros,
}

impl Tab {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Keys, "All Keys"),
        (Self::Functions, "Function Keys"),
        (Self::Macros, "Macros"),
    ];
}

/// Keys that can activate G-Shift while they are held.
const GSHIFT_KEYS: [(&str, Option<u8>); 6] = [
    ("None", None),
    ("Caps Lock", Some(0x39)),
    ("Right Alt", Some(0xE6)),
    ("Menu", Some(0x65)),
    ("Right Ctrl", Some(0xE4)),
    ("Pause", Some(0x48)),
];

/// Dots on a key that show on which layers it has an action.
const BADGES: [(Rgba, &str, &[KeycontrolLayer]); 4] = [
    (COLOR_ACCENT_TEXT, "Base", &[KeycontrolLayer::Base]),
    (COLOR_WARNING, "G-Shift", &[KeycontrolLayer::GShift]),
    (COLOR_SUCCESS, "Layer 2", &[KeycontrolLayer::Layer2]),
    (
        Rgba::hex(0xB48CFF),
        "With Shift, Ctrl or Alt",
        &[
            KeycontrolLayer::ShiftMod,
            KeycontrolLayer::CtrlMod,
            KeycontrolLayer::AltMod,
        ],
    ),
];

fn layer_badges(key: &KeyBinding, config: &AppConfig) -> [Option<Rgba>; 4] {
    BADGES.map(|(color, _, layers)| {
        let mut key = key.clone();
        let assigned = layers.iter().any(|layer| {
            key.layer = *layer;
            key.is_assigned(config)
        });
        assigned.then_some(color)
    })
}

/// Where the action of a key is stored.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct KeyBinding {
    pub device_id: String,
    /// `None` stores the action for the device itself.
    pub profile: Option<usize>,
    pub layer: KeycontrolLayer,
    pub usage: u8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Origin {
    /// Stored in the place that is being edited.
    Here,
    /// From the base layer, or from the device while a profile is being edited.
    Elsewhere,
    Unchanged,
}

/// The control that older configurations use for a function key. The keyboard reports such a key
/// to this program instead of typing it, so KEYCONTROL never sees it.
fn old_trigger(usage: u8) -> Option<LogicalTrigger> {
    let index = usage.checked_sub(F1).filter(|i| *i < 12)?;
    Some(LogicalTrigger::HidppCid(0xE0 + u16::from(index)))
}

fn is_function_key(cid: u16) -> bool {
    (0xE0..=0xEB).contains(&cid)
}

impl KeyBinding {
    fn profile_in<'a>(&self, config: &'a AppConfig) -> Option<&'a AppProfileRule> {
        self.profile.and_then(|i| config.app_profiles.get(i))
    }

    /// The old binding of a function key on this layer. It wins over every KEYCONTROL entry.
    fn old<'a>(&self, config: &'a AppConfig) -> Option<&'a RemapAction> {
        let gshift = self.layer == KeycontrolLayer::GShift;
        let (profile, device) = (self.profile_in(config), Some(self.device_id.as_str()));
        config
            .resolve_binding_in(profile, device, old_trigger(self.usage)?, gshift)
            .filter(|action| **action != RemapAction::Passthrough)
    }

    fn is_stored_here(&self, config: &AppConfig) -> bool {
        let (entries, normal, shifted) = match self.profile {
            Some(_) => match self.profile_in(config) {
                Some(p) => (&p.keycontrol, &p.bindings, &p.gshift_bindings),
                None => return false,
            },
            None => match config.devices.get(&self.device_id) {
                Some(d) => (&d.keycontrol, &d.bindings, &d.gshift_bindings),
                None => return false,
            },
        };
        let old = match self.layer {
            KeycontrolLayer::Base => Some(normal),
            KeycontrolLayer::GShift => Some(shifted),
            _ => None,
        };
        let old_key = old_trigger(self.usage).map(trigger_to_key);
        entries.iter().any(|e| self.is_for(e, self.layer))
            || old.zip(old_key).is_some_and(|(old, key)| old.contains_key(&key))
    }

    /// Whether the key has an action of its own on this layer, here or in a more general place.
    fn is_assigned(&self, config: &AppConfig) -> bool {
        let profile = self.profile_in(config).map(|p| &p.keycontrol);
        let device = config.devices.get(&self.device_id).map(|d| &d.keycontrol);
        let mut entries = [profile, device].into_iter().flatten().flatten();
        let has_old_layer = matches!(self.layer, KeycontrolLayer::Base | KeycontrolLayer::GShift);
        entries.any(|e| self.is_for(e, self.layer)) || has_old_layer && self.old(config).is_some()
    }

    fn is_for(&self, entry: &KeycontrolEntry, layer: KeycontrolLayer) -> bool {
        entry.usage == self.usage && entry.layer == layer
    }

    /// The action that runs on this layer. Without one of its own, the base layer applies.
    pub fn effective(&self, config: &AppConfig) -> (RemapAction, Origin) {
        if !config.general.enable_remapping {
            return (RemapAction::Passthrough, Origin::Unchanged);
        }
        let profile = self.profile_in(config).map(|p| &p.keycontrol);
        let device = config.devices.get(&self.device_id).map(|d| &d.keycontrol);
        let find = |layer| {
            let mut entries = [profile, device].into_iter().flatten().flatten();
            entries.find(|e| self.is_for(e, layer)).map(|e| &e.action)
        };
        let found = self
            .old(config)
            .or_else(|| find(self.layer))
            .or_else(|| find(KeycontrolLayer::Base));
        let origin = match found {
            _ if self.is_stored_here(config) => Origin::Here,
            Some(_) => Origin::Elsewhere,
            None => Origin::Unchanged,
        };
        (found.cloned().unwrap_or_default(), origin)
    }

    /// Stores `action`, or removes it so that the key inherits one again.
    pub fn store(&self, config: &mut AppConfig, action: Option<RemapAction>) {
        if self.profile.is_some() && self.profile_in(config).is_none() {
            return;
        }
        self.move_old_bindings(config);
        let entries = match self.profile {
            Some(i) => &mut config.app_profiles[i].keycontrol,
            None => {
                let device = config.devices.entry(self.device_id.clone());
                &mut device.or_default().keycontrol
            }
        };
        entries.retain(|e| !self.is_for(e, self.layer));
        entries.extend(action.map(|action| KeycontrolEntry {
            usage: self.usage,
            layer: self.layer,
            action,
        }));
    }

    /// Turns every old binding of this function key into an entry with the same effect, because
    /// a single one that is left would hide all entries of the key.
    fn move_old_bindings(&self, config: &mut AppConfig) {
        let Some(trigger) = old_trigger(self.usage) else {
            return;
        };
        let key = trigger_to_key(trigger);
        let move_all = |normal: &mut Bindings,
                        shifted: &mut Bindings,
                        entries: &mut Vec<KeycontrolEntry>| {
            for (old, layer) in [
                (normal, KeycontrolLayer::Base),
                (shifted, KeycontrolLayer::GShift),
            ] {
                let Some(action) = old.remove(&key) else {
                    continue;
                };
                if !entries.iter().any(|e| self.is_for(e, layer)) {
                    entries.push(KeycontrolEntry {
                        usage: self.usage,
                        layer,
                        action,
                    });
                }
            }
        };
        for p in &mut config.app_profiles {
            move_all(&mut p.bindings, &mut p.gshift_bindings, &mut p.keycontrol);
        }
        let global = [&config.global_bindings, &config.global_gshift_bindings];
        let known = config.devices.contains_key(&self.device_id);
        if !known && !global.iter().any(|b| b.contains_key(&key)) {
            return;
        }
        let device = config.devices.entry(self.device_id.clone()).or_default();
        move_all(
            &mut device.bindings,
            &mut device.gshift_bindings,
            &mut device.keycontrol,
        );
        move_all(
            &mut config.global_bindings,
            &mut config.global_gshift_bindings,
            &mut device.keycontrol,
        );
    }
}

/// Name of a key together with what activates its layer.
pub(super) fn key_title(usage: u8, layer: KeycontrolLayer) -> String {
    let name = keys::usage_name(usage).map_or_else(|| format!("Key {usage:#04x}"), str::to_owned);
    match layer {
        KeycontrolLayer::Base => name,
        KeycontrolLayer::GShift => format!("G-Shift + {name}"),
        KeycontrolLayer::ShiftMod => format!("Shift + {name}"),
        KeycontrolLayer::CtrlMod => format!("Ctrl + {name}"),
        KeycontrolLayer::AltMod => format!("Alt + {name}"),
        KeycontrolLayer::Layer2 => format!("{name} on Layer 2"),
    }
}

fn layer_hint(layer: KeycontrolLayer) -> &'static str {
    match layer {
        KeycontrolLayer::Base => "Click a key to give it another action.",
        KeycontrolLayer::GShift => {
            "Applies while the G-Shift key or a button with that action is held. Other keys keep their \
             base action."
        }
        KeycontrolLayer::Layer2 => {
            "Applies after the action \"Key Layer 2\" until \"Key Layer: Base\" runs. Other keys \
             keep their base action."
        }
        KeycontrolLayer::ShiftMod => "Applies while Shift is held.",
        KeycontrolLayer::CtrlMod => "Applies while Ctrl is held.",
        KeycontrolLayer::AltMod => "Applies while Alt is held.",
    }
}

/// The drawing for a keyboard. Those of unknown shape get the common one without a number pad.
pub(super) fn keyboard_shape(device: &DeviceSnapshot) -> SilhouetteKind {
    match silhouette_of(device).kind {
        kind if art::is_keyboard(kind) => kind,
        _ if device.kind == DeviceKind::Numpad => SilhouetteKind::FullKeyboard,
        _ => SilhouetteKind::TklKeyboard,
    }
}

impl Studio {
    fn key_binding(&self, device: &DeviceSnapshot, usage: u8) -> KeyBinding {
        KeyBinding {
            device_id: device.id.clone(),
            profile: match self.scope {
                Scope::Profile(i) => Some(i),
                _ => None,
            },
            layer: self.layer,
            usage,
        }
    }

    pub(super) fn keyboard_page(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        // Keys are stored for a keyboard or an app profile, never for all devices.
        if self.scope == Scope::Global {
            self.scope = Scope::Device;
        }
        self.scope_menu(ui, config, (x, y), false);
        let tabs = RectF::xywh(x + w - 390.0, y, 390.0, 32.0);
        let options = Tab::ALL.map(|(tab, name)| (name, tab == self.key_tab));
        if let Some(i) = ui.segmented(tabs, &options) {
            self.key_tab = Tab::ALL[i].0;
        }
        let y = self.remapping_notice(ui, config, (x, y + 32.0 + GAP, w));
        let y = self.gshift_card(ui, device, (x, y, w));
        let y = match self.key_tab {
            Tab::Keys => {
                let y = self.keys_card(ui, config, device, (x, y, w));
                self.key_inspector(ui, config, device, (x, y, w))
            }
            Tab::Functions => {
                let y = self.device_notice(ui, device, (x, y, w));
                self.function_card(ui, config, device, (x, y, w))
            }
            Tab::Macros => {
                let y = self.macros_card(ui, config, device, (x, y, w));
                self.adjustments_card(ui, config, (x, y, w))
            }
        };
        let mut columns = Columns::new((x, y, w));
        if device.host_switch.is_some() {
            columns.place(|at| self.hosts_card(ui, device, at));
        }
        columns.place(|at| sensitivity::device_card(ui, device, at));
        columns.bottom()
    }

    /// The switch between the base layer and G-Shift, and the key that activates G-Shift.
    fn gshift_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let on = self.layer == KeycontrolLayer::GShift;
        if on {
            for (space, alpha) in [(6.0, 26), (3.0, 60)] {
                let area = RectF::xywh(x, y, w, GSHIFT_CARD_H).inset(-space, -space);
                ui.cv
                    .fill_rounded_rect(area, 14.0 + space, COLOR_WARNING.with_alpha(alpha));
            }
        }
        let mut card = ui.card(Id("gshift", 0), x, y, w, "");
        let row = card.row(GSHIFT_CARD_H - 32.0);
        let (_, cy) = row.center();
        let text = RectF::xywh(row.left, cy - 21.0, 330.0, 22.0);
        ui.text(text, "G-Shift Mode", F::Heading, COLOR_TEXT_PRIMARY, Left);
        let sub = RectF::xywh(row.left, cy + 1.0, 360.0, 20.0);
        let current = self.saved(&device.id).gshift_trigger_key;
        let hint = match (on, current) {
            (true, None) => "Choose a key that activates it, or give a button the action.",
            (true, Some(_)) => "Shows what keys do while the G-Shift key is held.",
            (false, _) => "Gives every key a second action.",
        };
        ui.text(sub, hint, F::Small, COLOR_TEXT_TERTIARY, Left);
        ui.switch(row.right, cy, on);
        if ui.clicked(RectF::new(row.right - 52.0, row.top, row.right, row.bottom)) {
            self.layer = if on {
                KeycontrolLayer::Base
            } else {
                KeycontrolLayer::GShift
            };
        }

        let index = GSHIFT_KEYS.iter().position(|(_, key)| *key == current);
        // A settings file may name any other key.
        let other = current.map(|key| key_title(key, KeycontrolLayer::Base));
        let label = index.map(|i| GSHIFT_KEYS[i].0).or(other.as_deref());
        let menu = RectF::xywh(row.right - 212.0, cy - 14.0, 150.0, 28.0);
        let title = RectF::new(menu.left - 100.0, menu.top, menu.left - 10.0, menu.bottom);
        ui.text(title, "G-Shift key", F::Small, COLOR_TEXT_SECONDARY, Right);
        let names = || GSHIFT_KEYS.iter().map(|(name, _)| (*name).to_owned()).collect();
        let id = Id("gshift-key", 0);
        if let Some(i) = ui.select(id, menu, label.unwrap_or_default(), index, names) {
            let key = GSHIFT_KEYS[i].1;
            self.edit_device(&device.id, move |d| d.gshift_trigger_key = key);
        }
        ui.end_card(card)
    }

    fn layer_row(&mut self, ui: &mut Ui, card: &mut Card) {
        let layers = KeycontrolLayer::all();
        let options: Vec<_> = layers.iter().map(|l| (l.label(), *l == self.layer)).collect();
        let row = card.row(34.0);
        if let Some(i) = ui.segmented(row, &options) {
            self.layer = layers[i];
        }
        card.y += 8.0;
        ui.note(card, layer_hint(self.layer));
    }

    fn keys_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("keys", 0), x, y, w, "");
        self.layer_row(ui, &mut card);

        let off = device.disabled_keys.as_ref();
        let off = off.map_or(&[][..], |state| state.disabled.as_slice());
        let mut binding = self.key_binding(device, 0);
        let mut pointed = None;
        let (shape, at) = (keyboard_shape(device), (card.x, card.y, card.w));
        let case = draw_keyboard(ui, shape, at, |ui, key, rect| {
            if ui.clicked(rect) {
                self.key = Some(key.usage);
                self.control = None;
            }
            binding.usage = key.usage;
            let (action, origin) = binding.effective(config);
            let hovered = ui.hovered(rect);
            if hovered {
                let title = key_title(key.usage, binding.layer);
                pointed = Some(format!("{title}: {}", action_label(config, &action)));
            }
            KeyFace {
                fill: match origin {
                    _ if self.key == Some(key.usage) => COLOR_ACCENT,
                    _ if hovered => KEY_HOVER,
                    Origin::Here => KEY_ASSIGNED,
                    _ => KEY,
                },
                text: COLOR_TEXT_PRIMARY,
                badges: layer_badges(&binding, config),
                edge: off.contains(&key.usage).then_some(COLOR_ERROR),
            }
        });
        card.y = case.bottom + 8.0;

        let row = card.row(22.0);
        if let Some(text) = pointed {
            ui.text(row, &text, F::Small, COLOR_TEXT_PRIMARY, Left);
        } else {
            let mut x = row.left;
            let mut entry = |color: Rgba, text: &str| {
                ui.cv.fill_circle(x + 4.0, row.center().1, 3.5, color);
                let width = ui.text_width(text, F::Small);
                let area = RectF::xywh(x + 14.0, row.top, width + 6.0, row.height());
                ui.text(area, text, F::Small, COLOR_TEXT_TERTIARY, Left);
                x += width + 32.0;
            };
            for (color, text, _) in BADGES {
                entry(color, text);
            }
            if !off.is_empty() {
                entry(COLOR_ERROR, "Off in Game Mode");
            }
        }
        // The keyboard hook sees every keyboard without being told which one it was.
        let keyboards = self.data.snapshots.iter();
        if keyboards.filter(|d| d.online && d.is_keyboard()).count() > 1 {
            let text = "Windows does not tell which keyboard a key belongs to, so these actions \
                        also apply to your other keyboards.";
            ui.note(&mut card, text);
        }

        // G-keys and media keys have no place on the drawing.
        let shape = silhouette_of(device);
        let others: Vec<_> = shape
            .hotspots
            .iter()
            .filter(|h| !is_function_key(h.cid))
            .collect();
        if !others.is_empty() {
            ui.note(&mut card, "Other keys, on the layers Base and G-Shift");
            let options: Vec<_> = others
                .iter()
                .map(|h| (h.label.as_str(), self.control == Some(h.trigger)))
                .collect();
            if let Some(i) = ui.pills(&mut card, &options) {
                self.control = Some(others[i].trigger);
                self.key = None;
            }
        }
        ui.end_card(card)
    }

    // --- Function keys ---------------------------------------------------------------------

    fn function_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        const COLUMNS: usize = 4;
        const SPACE: f32 = 8.0;
        let mut card = ui.card(Id("functions", 0), x, y, w, "Function keys");
        let features = device.keyboard_features.as_ref();
        if let Some(inverted) = features.and_then(|f| f.fn_inverted) {
            self.fn_row(ui, &mut card, device, inverted);
        }
        self.layer_row(ui, &mut card);
        let cell_w = (card.w - SPACE * (COLUMNS - 1) as f32) / COLUMNS as f32;
        for line in 0..12 / COLUMNS {
            let row = card.row(56.0);
            for column in 0..COLUMNS {
                let binding = self.key_binding(device, F1 + (line * COLUMNS + column) as u8);
                let (action, origin) = binding.effective(config);
                let left = row.left + column as f32 * (cell_w + SPACE);
                let cell = RectF::xywh(left, row.top, cell_w, 48.0);
                let own = origin == Origin::Here;
                let reset = RectF::xywh(cell.right - 28.0, cell.top + 4.0, 24.0, 24.0);
                if own && ui.icon_button(reset, icon::CLOSE, Style::Quiet) {
                    let binding = binding.clone();
                    self.edit(move |config| binding.store(config, None));
                }
                // The part with the button for resetting is not part of the cell.
                let press = RectF {
                    right: if own { reset.left } else { cell.right },
                    ..cell
                };
                let title = key_title(binding.usage, self.layer);
                if ui.clicked(press) {
                    let target = Target::Key(binding.clone());
                    self.picker = Some(Picker::new(target, &title, &action));
                    self.scroll = 0.0;
                }
                let fill = match (ui.hovered(press), own) {
                    (true, _) => COLOR_SURFACE_HOVER,
                    (false, true) => KEY_ASSIGNED,
                    (false, false) => COLOR_SURFACE_RAISED,
                };
                ui.cv.fill_rounded_rect(cell, 10.0, fill);
                ui.cv.stroke_rounded_rect(cell, 10.0, 1.0, COLOR_BORDER);
                if own {
                    ui.icon(reset, icon::CLOSE, COLOR_TEXT_TERTIARY);
                }
                let text = cell.inset(11.0, 0.0);
                let name = RectF::xywh(text.left, cell.top + 4.0, text.width() - 20.0, 20.0);
                ui.text(name, &title, F::Small, COLOR_TEXT_TERTIARY, Left);
                let label = RectF::xywh(text.left, cell.top + 23.0, text.width(), 20.0);
                let action = short_title(config, &action);
                ui.text(label, &action, F::Small, COLOR_TEXT_PRIMARY, Left);
            }
        }
        ui.end_card(card)
    }

    fn fn_row(&mut self, ui: &mut Ui, card: &mut Card, device: &DeviceSnapshot, inverted: bool) {
        let sub = "F1 to F12 work without holding Fn.";
        if ui.toggle(card, "Standard function keys", sub, inverted) {
            let command = HardwareCommand::SetFnInversion {
                device_id: device.id.clone(),
                inverted: !inverted,
            };
            self.save(&device.id, command);
        }
    }

    // --- Macros ------------------------------------------------------------------------------

    fn macros_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("macros", 0), x, y, w, "Macros");
        let all = &config.smart_actions;
        let wanted = self.macro_id.as_deref();
        let current = all.iter().position(|a| Some(a.id.as_str()) == wanted);
        let current = current.or((!all.is_empty()).then_some(0));
        let row = card.row(38.0);
        let menu = RectF::xywh(row.left, row.top, 260.0, 30.0);
        if let Some(i) = current {
            let names = || all.iter().map(|a| a.name.clone()).collect();
            if let Some(i) = ui.select(Id("macro", 0), menu, &all[i].name, Some(i), names) {
                self.macro_id = Some(all[i].id.clone());
            }
            let edit = RectF::xywh(menu.right + 8.0, menu.top, 110.0, 30.0);
            if ui.button(edit, "Edit steps", Style::Normal) {
                self.open(Page::Smart);
                self.smart_id = Some(all[i].id.clone());
                self.smart_release = false;
            }
        }
        let record = RectF::xywh(row.right - 150.0, menu.top, 150.0, 30.0);
        if ui.button(record, "Record a new one", Style::Primary) {
            let id = self.new_smart_action("Macro");
            self.open(Page::Smart);
            self.start_recording(&id, false);
            self.macro_id = Some(id);
        }
        let Some(chosen) = current.map(|i| &all[i]) else {
            ui.note(&mut card, "Record your first macro, then assign it here with one click.");
            return ui.end_card(card);
        };
        self.layer_row(ui, &mut card);
        let text = format!("Click a key to assign \"{}\" to it. Click it again to undo.", chosen.name);
        ui.note(&mut card, &text);

        let wanted = RemapAction::SmartAction {
            id: chosen.id.clone(),
        };
        let mut binding = self.key_binding(device, 0);
        let mut pressed = None;
        let (shape, at) = (keyboard_shape(device), (card.x, card.y, card.w));
        let case = draw_keyboard(ui, shape, at, |ui, key, rect| {
            binding.usage = key.usage;
            let (action, origin) = binding.effective(config);
            let own = origin == Origin::Here;
            if ui.clicked(rect) {
                pressed = Some((binding.clone(), own && action == wanted));
            }
            let is_macro = matches!(action, RemapAction::SmartAction { .. });
            KeyFace {
                fill: match (own, ui.hovered(rect)) {
                    (true, _) if action == wanted => COLOR_ACCENT,
                    (_, true) => KEY_HOVER,
                    (true, _) if is_macro => KEY_ASSIGNED,
                    _ => KEY,
                },
                badges: layer_badges(&binding, config),
                ..KeyFace::plain(KEY, COLOR_TEXT_PRIMARY)
            }
        });
        card.y = case.bottom + 12.0;
        if let Some((binding, assigned)) = pressed {
            let action = (!assigned).then(|| wanted.clone());
            self.edit(move |config| binding.store(config, action));
        }

        // Every key that runs a macro, on whichever layer.
        let mut binding = self.key_binding(device, 0);
        for layer in KeycontrolLayer::all() {
            binding.layer = *layer;
            for key in keys::layout(shape) {
                binding.usage = key.usage;
                let (action, origin) = binding.effective(config);
                if origin != Origin::Here || !matches!(action, RemapAction::SmartAction { .. }) {
                    continue;
                }
                let title = key_title(key.usage, *layer);
                let label = action_label(config, &action);
                let control = ui.label(&mut card, &title, &label, 90.0);
                if ui.button(control, "Remove", Style::Normal) {
                    let binding = binding.clone();
                    self.edit(move |config| binding.store(config, None));
                }
            }
        }
        ui.end_card(card)
    }

    fn key_inspector(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        let shape = silhouette_of(device);
        let on_page = |h: &&ControlHotspot| {
            self.control == Some(h.trigger) && !is_function_key(h.cid)
        };
        if let Some(hotspot) = shape.hotspots.iter().find(on_page) {
            let gshift = self.layer == KeycontrolLayer::GShift;
            let binding = self.binding(device, hotspot.trigger, gshift);
            return self.inspector(ui, device, hotspot, binding, (x, y, w));
        }
        let Some(usage) = self.key else {
            return y;
        };
        let binding = self.key_binding(device, usage);
        let (action, origin) = binding.effective(config);
        let title = key_title(usage, self.layer);
        let mut card = ui.card(Id("key", 0), x, y, w, &title);
        let origin_text = match origin {
            Origin::Here => "Set here",
            Origin::Elsewhere => "Inherited from the base layer or the device",
            Origin::Unchanged => "Not changed",
        };
        let own = origin == Origin::Here;
        match self.action_row(ui, &mut card, &action, origin_text, own) {
            Some(assignments::Press::Change) => {
                self.picker = Some(Picker::new(Target::Key(binding), &title, &action));
                self.scroll = 0.0;
            }
            Some(assignments::Press::Reset) => {
                self.edit(move |config| binding.store(config, None));
            }
            None => {}
        }
        ui.end_card(card)
    }

    pub(super) fn keyboard_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("keyboard", 0), x, y, w, "Keyboard");
        let features = device.keyboard_features.clone().unwrap_or_default();
        if let Some(inverted) = features.fn_inverted {
            self.fn_row(ui, &mut card, device, inverted);
        }
        if let Some(enabled) = features.game_mode_enabled {
            let sub = "Turns off keys that could interrupt a game.";
            if ui.toggle(&mut card, "Game Mode", sub, enabled) {
                let command = HardwareCommand::SetGameMode {
                    device_id: device.id.clone(),
                    enabled: !enabled,
                };
                self.save(&device.id, command);
            }
        }
        ui.end_card(card)
    }
}

/// Look of one key on the drawing.
pub(super) struct KeyFace {
    pub fill: Rgba,
    pub text: Rgba,
    /// Dots in the upper right corner.
    pub badges: [Option<Rgba>; 4],
    pub edge: Option<Rgba>,
}

impl KeyFace {
    pub fn plain(fill: Rgba, text: Rgba) -> Self {
        Self {
            fill,
            text,
            badges: [None; 4],
            edge: None,
        }
    }
}

/// Draws a keyboard. `face` handles input on a key and returns how it looks.
pub(super) fn draw_keyboard(
    ui: &mut Ui,
    kind: SilhouetteKind,
    (x, y, w): At,
    mut face: impl FnMut(&mut Ui, &keys::Key, RectF) -> KeyFace,
) -> RectF {
    let (unit, left, top, case) = art::draw_case(&mut ui.cv, kind, x, y, w);
    for key in keys::layout(kind) {
        let rect = RectF::xywh(
            left + key.rect.left * unit + 1.0,
            top + key.rect.top * unit + 1.0,
            key.rect.width() * unit - 2.0,
            key.rect.height() * unit - 2.0,
        );
        let look = face(ui, &key, rect);
        ui.cv.fill_rounded_rect(rect, 4.0, look.fill);
        if let Some(color) = look.edge {
            ui.cv.stroke_rounded_rect(rect, 4.0, 1.4, color);
        }
        ui.text(rect, keys::cap(key.name), F::Mono, look.text, Center);
        for (i, color) in look.badges.into_iter().flatten().enumerate() {
            let x = rect.right - 5.5 - i as f32 * 6.5;
            ui.cv.fill_circle(x, rect.top + 5.5, 2.5, color);
        }
    }
    case
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remap::RemapEngine;
    use crate::types::ReprogControlInfo;

    fn copy() -> RemapAction {
        RemapAction::System {
            action: SysAction::Copy,
        }
    }

    fn paste() -> RemapAction {
        RemapAction::System {
            action: SysAction::Paste,
        }
    }

    fn at(profile: Option<usize>, layer: KeycontrolLayer, usage: u8) -> KeyBinding {
        KeyBinding {
            device_id: "keyboard".into(),
            profile,
            layer,
            usage,
        }
    }

    #[test]
    fn layers_fall_back_to_the_base_layer() {
        use KeycontrolLayer::*;
        let mut config = AppConfig::default();
        let (base, ctrl) = (at(None, Base, 0x04), at(None, CtrlMod, 0x04));
        assert_eq!(base.effective(&config).1, Origin::Unchanged);
        base.store(&mut config, Some(copy()));
        assert_eq!(base.effective(&config), (copy(), Origin::Here));
        assert_eq!(ctrl.effective(&config), (copy(), Origin::Elsewhere));
        // Only the device has an entry, so a profile inherits it.
        let in_profile = at(Some(0), CtrlMod, 0x04);
        ctrl.store(&mut config, Some(paste()));
        assert_eq!(in_profile.effective(&config), (paste(), Origin::Elsewhere));
        in_profile.store(&mut config, Some(RemapAction::Passthrough));
        let (action, origin) = in_profile.effective(&config);
        assert_eq!((action, origin), (RemapAction::Passthrough, Origin::Here));
        // A second assignment replaces the first one.
        ctrl.store(&mut config, Some(copy()));
        assert_eq!(config.devices["keyboard"].keycontrol.len(), 2);
        ctrl.store(&mut config, None);
        base.store(&mut config, None);
        assert_eq!(base.effective(&config).1, Origin::Unchanged);
        at(Some(99), Base, 0x04).store(&mut config, Some(copy()));
        assert!(config.devices["keyboard"].keycontrol.is_empty());
    }

    #[test]
    fn old_function_key_bindings_keep_working_as_entries() {
        use KeycontrolLayer::*;
        let mut config = AppConfig::default();
        let key = trigger_to_key(old_trigger(F1).unwrap());
        let device = config.devices.entry("keyboard".into()).or_default();
        device.bindings.insert(key.clone(), copy());
        config.global_gshift_bindings.insert(key.clone(), paste());
        config.app_profiles[1].bindings.insert(key.clone(), paste());
        let snapshot = DeviceSnapshot {
            id: "keyboard".into(),
            controls: vec![ReprogControlInfo {
                cid: 0xE0,
                tid: 0,
                name: "F1".into(),
                flags: 0,
                divertable: true,
                persist_divertable: false,
                raw_xy_capable: false,
                diverted: false,
            }],
            ..Default::default()
        };
        let diverted =
            |config: &AppConfig| RemapEngine::required_divert_cids(config, std::slice::from_ref(&snapshot));
        config.app_profiles[1].enabled = true;
        assert_eq!(diverted(&config), [0xE0]);
        assert_eq!(at(None, Base, F1).effective(&config), (copy(), Origin::Here));

        // Assigning one layer moves all of them, so that the hook sees the key again.
        at(None, CtrlMod, F1).store(&mut config, Some(RemapAction::ToggleMicMute));
        assert!(diverted(&config).is_empty());
        assert_eq!(at(None, Base, F1).effective(&config), (copy(), Origin::Here));
        assert_eq!(at(None, GShift, F1).effective(&config).0, paste());
        assert_eq!(at(Some(1), Base, F1).effective(&config), (paste(), Origin::Here));
        let ctrl = at(None, CtrlMod, F1).effective(&config);
        assert_eq!(ctrl, (RemapAction::ToggleMicMute, Origin::Here));

        // Resetting an old binding leaves nothing behind.
        let other = trigger_to_key(old_trigger(F1 + 1).unwrap());
        let device = config.devices.get_mut("keyboard").unwrap();
        device.bindings.insert(other, copy());
        at(None, Base, F1 + 1).store(&mut config, None);
        assert_eq!(at(None, Base, F1 + 1).effective(&config).1, Origin::Unchanged);
    }

    #[test]
    fn only_function_keys_have_an_old_control() {
        assert_eq!(old_trigger(0x45), Some(LogicalTrigger::HidppCid(0xEB)));
        assert_eq!(old_trigger(0x46), None);
        assert_eq!(old_trigger(0x04), None);
    }
}
