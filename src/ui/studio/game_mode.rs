//! Game Mode: its switch, the keys that it turns off, and presets of such keys.

use super::keycontrol::{draw_keyboard, key_title, keyboard_shape, KeyFace, KEY, KEY_DIM, KEY_HOVER};
use super::*;
use crate::types::{DisabledKeysState, GameModePreset};
use crate::ui::keys;

const KEY_OFF: Rgba = Rgba::hex(0x8C2430);

const LEFT_WIN: u8 = 0xE3;
const RIGHT_WIN: u8 = 0xE7;
const MENU: u8 = 0x65;
const LEFT_ALT: u8 = 0xE2;
const CAPS_LOCK: u8 = 0x39;

/// Names, explanations and keys. A keyboard can only turn off whole keys, so shortcuts are blocked
/// through the key that they start with.
const QUICK: [(&str, &str, &[u8]); 3] = [
    (
        "Win + Menu + Alt+Tab",
        "Also turns off the left Alt key, which Alt+Tab needs.",
        &[LEFT_WIN, MENU, LEFT_ALT, RIGHT_WIN],
    ),
    (
        "Competitive",
        "Win, Menu, Caps Lock and left Alt, which blocks Alt+Tab and Alt+F4.",
        &[LEFT_WIN, MENU, LEFT_ALT, CAPS_LOCK, RIGHT_WIN],
    ),
    (
        "Reset Defaults",
        "Only the Windows and Menu keys, as delivered.",
        &[LEFT_WIN, MENU, RIGHT_WIN],
    ),
];

fn is_on(device: &DeviceSnapshot) -> bool {
    let reported = device.keyboard_features.as_ref();
    let reported = reported.and_then(|features| features.game_mode_enabled);
    reported.unwrap_or_else(|| {
        let state = device.disabled_keys.as_ref();
        state.is_some_and(|state| !state.disabled.is_empty())
    })
}

/// The keys of a preset that this keyboard can turn off, or `None` when they are too many.
fn fitting(state: &DisabledKeysState, preset: &[u8]) -> Option<Vec<u8>> {
    let accepted = |key: &u8| state.selectable.as_ref().is_none_or(|s| s.contains(key));
    let mut keys: Vec<_> = preset.iter().copied().filter(accepted).collect();
    let limit = usize::from(state.max_keys);
    if keys.len() > limit {
        // Many keyboards do not have this one at all.
        keys.retain(|key| *key != RIGHT_WIN);
    }
    (keys.len() <= limit).then_some(keys)
}

fn is_same(a: &[u8], b: &[u8]) -> bool {
    let set = |keys: &[u8]| keys.iter().copied().collect::<BTreeSet<_>>();
    set(a) == set(b)
}

fn names(keys: &[u8]) -> String {
    let names: Vec<_> = keys.iter().map(|key| key_title(*key, KeycontrolLayer::Base)).collect();
    names.join(", ")
}

impl Studio {
    pub(super) fn game_mode_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        if !device.supports_game_mode() {
            let text = "This device has no Game Mode.";
            return self.empty_page(ui, (x, y, w), "No Game Mode", text);
        }
        let y = self.device_notice(ui, device, (x, y, w));
        let y = self.game_switch_card(ui, device, (x, y, w));
        let Some(state) = &device.disabled_keys else {
            let text = "This keyboard decides by itself which keys Game Mode turns off.";
            return self.empty_page(ui, (x, y, w), "Keys", text);
        };
        let y = self.game_keys_card(ui, device, state, (x, y, w));
        self.game_presets_card(ui, device, state, (x, y, w))
    }

    fn game_switch_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
        let mut card = ui.card(Id("game-mode", 0), x, y, w, "");
        let on = is_on(device);
        let top = card.y;
        let sub = "Turns off keys that could interrupt a game.";
        if ui.toggle(&mut card, "Game Mode", sub, on) {
            let command = HardwareCommand::SetGameMode {
                device_id: device.id.clone(),
                enabled: !on,
            };
            self.save(&device.id, command);
        }
        let (label, color) = match (device.online, on) {
            (false, _) => ("Keyboard is asleep", COLOR_WARNING),
            (true, true) => ("On in the keyboard", COLOR_SUCCESS),
            (true, false) => ("Off in the keyboard", COLOR_TEXT_TERTIARY),
        };
        let line = RectF::new(card.x, top, card.right() - 54.0, card.y);
        status_badge(ui, line, label, color);

        let auto = self.saved(&device.id).game_mode_auto_fullscreen;
        let sub = "Game Mode is on while a game fills the screen. App profiles can differ from this.";
        if ui.toggle(&mut card, "Turn on by itself in fullscreen games", sub, auto) {
            self.edit_device(&device.id, move |d| d.game_mode_auto_fullscreen = !auto);
        }
        if let Some(state) = &device.disabled_keys {
            let row = card.row(34.0);
            let mut left = row.left;
            for (key, name) in [(LEFT_WIN, "Windows key"), (MENU, "Menu key")] {
                let locked = state.disabled.contains(&key);
                let (text, color) = match (locked, on) {
                    (true, true) => (format!("{name}: locked"), COLOR_ERROR),
                    (true, false) => (format!("{name}: locked in Game Mode"), COLOR_TEXT_TERTIARY),
                    (false, _) => (format!("{name}: works"), COLOR_SUCCESS),
                };
                let width = ui.text_width(&text, F::Small) + 34.0;
                let area = RectF::xywh(left, row.top + 2.0, width, 26.0);
                status_badge(ui, area, &text, color);
                left = area.right + 8.0;
            }
        }
        ui.end_card(card)
    }

    fn game_keys_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        state: &DisabledKeysState,
        (x, y, w): At,
    ) -> f32 {
        let title = "Keys that Game Mode turns off";
        let mut card = ui.card(Id("game-keys", 0), x, y, w, title);
        let on = is_on(device);
        let text = format!(
            "Click a key to turn it off or on again. {} of {} chosen.{}",
            state.disabled.len(),
            state.max_keys,
            if on { "" } else { " Choosing a key turns Game Mode on." }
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
            let fill = match (is_off && on, ui.hovered(rect)) {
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
            let mut keys = state.disabled.clone();
            match keys.iter().position(|key| *key == usage) {
                Some(i) => drop(keys.remove(i)),
                None => keys.push(usage),
            }
            self.save_game_keys(device, state, Some(keys));
        }
        ui.end_card(card)
    }

    /// Sends a new selection, or explains why it does not fit.
    fn save_game_keys(
        &mut self,
        device: &DeviceSnapshot,
        state: &DisabledKeysState,
        keys: Option<Vec<u8>>,
    ) {
        let limit = usize::from(state.max_keys);
        let Some(keys) = keys.filter(|keys| keys.len() <= limit) else {
            return self.notice(format!("This keyboard can turn off {limit} keys at most"));
        };
        let command = HardwareCommand::SetGameModeDisabledKeys {
            device_id: device.id.clone(),
            keys,
        };
        self.save(&device.id, command);
    }

    fn game_presets_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        state: &DisabledKeysState,
        (x, y, w): At,
    ) -> f32 {
        const APPLY_W: f32 = 90.0;
        let mut card = ui.card(Id("game-presets", 0), x, y, w, "Presets");
        for (title, sub, preset) in QUICK {
            let keys = fitting(state, preset);
            let active = keys.as_ref().is_some_and(|keys| is_same(keys, &state.disabled));
            let control = ui.label(&mut card, title, sub, APPLY_W);
            if preset_button(ui, control, active) {
                self.save_game_keys(device, state, keys);
            }
        }
        let saved = self.saved(&device.id).game_mode_presets;
        for (i, preset) in saved.iter().enumerate() {
            let sub = match preset.disabled_keys.as_slice() {
                [] => "No keys".to_owned(),
                keys => names(keys),
            };
            let control = ui.label(&mut card, &preset.name, &sub, 2.0 * APPLY_W + 8.0);
            let apply = RectF {
                left: control.right - APPLY_W,
                ..control
            };
            let delete = RectF::xywh(control.left, control.top, APPLY_W, control.height());
            if preset_button(ui, apply, is_same(&preset.disabled_keys, &state.disabled)) {
                self.save_game_keys(device, state, fitting(state, &preset.disabled_keys));
            }
            if ui.confirm_button(Id("game-preset-delete", i), delete, "Delete") {
                let name = preset.name.clone();
                self.edit_device(&device.id, move |d| {
                    d.game_mode_presets.retain(|p| p.name != name);
                });
            }
        }
        if let Some(name) = self.name_row(ui, &mut card, "Name for the chosen keys", "Save preset") {
            let preset = GameModePreset {
                name,
                disabled_keys: state.disabled.clone(),
            };
            self.edit_device(&device.id, move |d| {
                let presets = &mut d.game_mode_presets;
                match presets.iter_mut().find(|p| p.name == preset.name) {
                    Some(known) => *known = preset,
                    None => presets.push(preset),
                }
            });
        }
        ui.end_card(card)
    }

    /// Field for the name of something new. Returns the name once the button is clicked.
    pub(super) fn name_row(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        hint: &str,
        button: &str,
    ) -> Option<String> {
        let row = card.row(40.0);
        let save = RectF::xywh(row.right - 120.0, row.top + 8.0, 120.0, 30.0);
        let field = RectF::new(row.left, save.top, save.left - 8.0, save.bottom);
        if let Some(typed) = ui.field(Id("new-name", 0), field, &self.new_name, hint) {
            self.new_name = typed.trim().to_owned();
        }
        if !ui.button(save, button, Style::Normal) {
            return None;
        }
        if self.new_name.is_empty() {
            self.notice("Enter a name first");
            return None;
        }
        Some(std::mem::take(&mut self.new_name))
    }
}

fn preset_button(ui: &mut Ui, area: RectF, active: bool) -> bool {
    if active {
        ui.text(area, "In use", F::Small, COLOR_SUCCESS, Right);
        return false;
    }
    ui.button(area, "Apply", Style::Normal)
}

/// Text with a dot in the color of the state, at the right end of `area`.
fn status_badge(ui: &mut Ui, area: RectF, text: &str, color: Rgba) {
    let width = ui.text_width(text, F::Small) + 32.0;
    let (_, cy) = area.center();
    let badge = RectF::xywh(area.right - width, cy - 12.0, width, 24.0);
    ui.cv.fill_rounded_rect(badge, 12.0, COLOR_BG);
    ui.cv.stroke_rounded_rect(badge, 12.0, 1.0, COLOR_BORDER);
    ui.cv.fill_circle(badge.left + 12.0, cy, 3.5, color);
    let label = RectF {
        left: badge.left + 21.0,
        ..badge
    };
    ui.text(label, text, F::Small, COLOR_TEXT_SECONDARY, Left);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_respect_what_the_keyboard_can_do() {
        let mut state = DisabledKeysState {
            selectable: None,
            max_keys: 8,
            disabled: Vec::new(),
        };
        let [alt_tab, competitive, defaults] = QUICK.map(|(.., keys)| keys);
        assert_eq!(fitting(&state, competitive).unwrap(), competitive);
        // Only the right Windows key may be left out.
        state.max_keys = 4;
        let keys = fitting(&state, competitive).unwrap();
        assert_eq!(keys, [LEFT_WIN, MENU, LEFT_ALT, CAPS_LOCK]);
        assert_eq!(fitting(&state, alt_tab).unwrap().len(), 4);
        state.max_keys = 2;
        assert_eq!(fitting(&state, defaults).unwrap(), [LEFT_WIN, MENU]);
        assert_eq!(fitting(&state, competitive), None);
        // Older keyboards accept only a few keys.
        state.selectable = Some(vec![CAPS_LOCK, LEFT_WIN]);
        assert_eq!(fitting(&state, competitive).unwrap(), [LEFT_WIN, CAPS_LOCK]);
        assert!(is_same(&[1, 2], &[2, 1]) && !is_same(&[1], &[1, 2]));
    }
}
