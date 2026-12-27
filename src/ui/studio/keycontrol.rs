//! KEYCONTROL: actions for every key of a keyboard on six layers, and the keys that Game Mode
//! turns off.

use super::assignments::silhouette_of;
use super::picker::{Picker, Target};
use super::*;
use crate::config::{trigger_to_key, AppProfileRule, Bindings};
use crate::types::{
    ControlHotspot, DeviceKind, DisabledKeysState, KeycontrolEntry, SilhouetteKind,
};
use crate::ui::{art, keys};

const KEY: Rgba = Rgba::hex(0x2C303A);
const KEY_HOVER: Rgba = Rgba::hex(0x4B5162);
const KEY_ASSIGNED: Rgba = Rgba::hex(0x16296B);
const KEY_DIM: Rgba = Rgba::hex(0x17191D);
const KEY_OFF: Rgba = Rgba::hex(0x8C2430);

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
    let index = usage.checked_sub(0x3A).filter(|i| *i < 12)?;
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
fn key_title(usage: u8, layer: KeycontrolLayer) -> String {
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
            "Applies while a button or key with the action G-Shift is held. Other keys keep their \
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
        self.picks_game_keys &= device.disabled_keys.is_some();
        if device.disabled_keys.is_some() {
            let modes = RectF::xywh(x + w - 240.0, y, 240.0, 32.0);
            let options = [
                ("Assign keys", !self.picks_game_keys),
                ("Game Mode keys", self.picks_game_keys),
            ];
            if let Some(i) = ui.segmented(modes, &options) {
                self.picks_game_keys = i == 1;
            }
        }
        let mut y = if let (true, Some(state)) = (self.picks_game_keys, &device.disabled_keys) {
            let title = RectF::xywh(x + 2.0, y, 300.0, 32.0);
            let text = "Keys that Game Mode turns off";
            ui.text(title, text, F::Heading, COLOR_TEXT_PRIMARY, Left);
            let y = self.device_notice(ui, device, (x, y + 32.0 + GAP, w));
            self.game_keys_card(ui, device, state, (x, y, w))
        } else {
            self.scope_menu(ui, config, (x, y), false);
            let y = self.remapping_notice(ui, config, (x, y + 32.0 + GAP, w));
            let y = self.keys_card(ui, config, device, (x, y, w));
            let y = self.key_inspector(ui, config, device, (x, y, w));
            self.device_notice(ui, device, (x, y, w))
        };
        let mut columns = Columns::new((x, y, w));
        if device.keyboard_features.is_some() {
            columns.place(|at| self.keyboard_card(ui, device, at));
        }
        if device.host_switch.is_some() {
            columns.place(|at| self.hosts_card(ui, device, at));
        }
        columns.place(|at| sensitivity::device_card(ui, device, at));
        y = columns.bottom();
        y
    }

    fn keys_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        device: &DeviceSnapshot,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("keys", 0), x, y, w, "");
        let layers = KeycontrolLayer::all();
        let options: Vec<_> = layers.iter().map(|l| (l.label(), *l == self.layer)).collect();
        let row = card.row(34.0);
        if let Some(i) = ui.segmented(row, &options) {
            self.layer = layers[i];
        }
        card.y += 8.0;
        ui.note(&mut card, layer_hint(self.layer));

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
                badge: match origin {
                    Origin::Here => Some(COLOR_ACCENT_TEXT),
                    Origin::Elsewhere => Some(COLOR_TEXT_TERTIARY),
                    Origin::Unchanged => None,
                },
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
                x += width + 36.0;
            };
            entry(COLOR_ACCENT_TEXT, "Set here");
            entry(COLOR_TEXT_TERTIARY, "Inherited");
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

    // --- Game Mode -----------------------------------------------------------------------

    fn game_keys_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        state: &DisabledKeysState,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("game-keys", 0), x, y, w, "");
        let text = format!(
            "Click the keys that should do nothing while Game Mode is on. {} of {} chosen.",
            state.disabled.len(),
            state.max_keys
        );
        ui.note(&mut card, &text);
        let accepted = |usage: &u8| state.selectable.as_ref().is_none_or(|s| s.contains(usage));
        let mut chosen = None;
        let shape = keyboard_shape(device);
        let case = draw_keyboard(ui, shape, (card.x, card.y, card.w), |ui, key, rect| {
            let is_off = state.disabled.contains(&key.usage);
            if !is_off && !accepted(&key.usage) {
                return KeyFace::plain(KEY_DIM, COLOR_TEXT_TERTIARY);
            }
            if ui.clicked(rect) {
                chosen = Some(key.usage);
            }
            let fill = match (is_off, ui.hovered(rect)) {
                (true, _) => KEY_OFF,
                (false, true) => KEY_HOVER,
                (false, false) => KEY,
            };
            KeyFace {
                edge: is_off.then_some(COLOR_ERROR),
                ..KeyFace::plain(fill, COLOR_TEXT_PRIMARY)
            }
        });
        card.y = case.bottom + 12.0;

        let mut others = state.selectable.clone().unwrap_or_default();
        others.extend(&state.disabled);
        others.sort_unstable();
        others.dedup();
        others.retain(|usage| !keys::layout(shape).any(|key| key.usage == *usage));
        if !others.is_empty() {
            ui.note(&mut card, "Keys without a place on the drawing");
            let title = |usage: &u8| key_title(*usage, KeycontrolLayer::Base);
            let names: Vec<_> = others.iter().map(title).collect();
            let options: Vec<_> = names
                .iter()
                .zip(&others)
                .map(|(name, usage)| (name.as_str(), state.disabled.contains(usage)))
                .collect();
            if let Some(i) = ui.pills(&mut card, &options) {
                chosen = Some(others[i]);
            }
        }
        if let Some(usage) = chosen {
            self.toggle_game_key(device, state, usage);
        }
        ui.end_card(card)
    }

    fn toggle_game_key(&mut self, device: &DeviceSnapshot, state: &DisabledKeysState, usage: u8) {
        let mut disabled = state.disabled.clone();
        if disabled.contains(&usage) {
            disabled.retain(|key| *key != usage);
        } else if disabled.len() < usize::from(state.max_keys) {
            disabled.push(usage);
        } else {
            let text = format!("This keyboard can turn off {} keys at most", state.max_keys);
            return self.notice(text);
        }
        let command = HardwareCommand::SetGameModeDisabledKeys {
            device_id: device.id.clone(),
            keys: disabled,
        };
        self.save(&device.id, command);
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
            let sub = "F1 to F12 work without holding Fn.";
            if ui.toggle(&mut card, "Standard function keys", sub, inverted) {
                let command = HardwareCommand::SetFnInversion {
                    device_id: device.id.clone(),
                    inverted: !inverted,
                };
                self.save(&device.id, command);
            }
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
    /// Dot in the upper right corner.
    pub badge: Option<Rgba>,
    pub edge: Option<Rgba>,
}

impl KeyFace {
    pub fn plain(fill: Rgba, text: Rgba) -> Self {
        Self {
            fill,
            text,
            badge: None,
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
        if let Some(color) = look.badge {
            ui.cv
                .fill_circle(rect.right - 5.5, rect.top + 5.5, 2.5, color);
        }
    }
    case
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remap::RemapEngine;
    use crate::types::ReprogControlInfo;

    const F1: u8 = 0x3A;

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
