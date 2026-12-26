//! Lighting effects, per-key colors and keyboard features.

use super::assignments::{draw_keyboard, silhouette_of};
use super::*;
use crate::types::{DisabledKeysState, LightingState, PerKeyLightingState, RgbEffectKind};
use crate::ui::{art, keys};

const EFFECTS: [RgbEffectKind; 8] = [
    RgbEffectKind::Static,
    RgbEffectKind::Breathing,
    RgbEffectKind::Cycle,
    RgbEffectKind::Wave,
    RgbEffectKind::Ripple,
    RgbEffectKind::PerKey,
    RgbEffectKind::ScreenSampler,
    RgbEffectKind::Off,
];

/// Groups of keys that are painted together, as ranges of usage IDs.
const ZONES: [(&str, &[(u8, u8)]); 7] = [
    ("All keys", &[(0x00, 0xFF)]),
    ("WASD", &[(0x04, 0x04), (0x07, 0x07), (0x16, 0x16), (0x1A, 0x1A)]),
    ("Arrows", &[(0x4F, 0x52)]),
    ("Numbers", &[(0x1E, 0x27)]),
    ("Function keys", &[(0x3A, 0x45)]),
    ("Modifiers", &[(0xE0, 0xE7)]),
    ("Numpad", &[(0x53, 0x63)]),
];

/// Offered for Game Mode when the keyboard accepts any key.
const GAME_MODE_KEYS: [u8; 8] = [0xE3, 0xE7, 0x65, 0x39, 0x2B, 0x29, 0xE2, 0xE6];

impl Studio {
    pub(super) fn lighting_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let has_keys = device.keyboard_features.is_some() || device.disabled_keys.is_some();
        if device.lighting.is_none() && !has_keys {
            let text = "This device has no lighting that LogiFeather can control.";
            return self.empty_page(ui, (x, y, w), "No lighting", text);
        }
        let mut y = self.device_notice(ui, device, (x, y, w));
        if let Some(lighting) = &device.lighting {
            y = self.effect_card(ui, device, lighting, (x, y, w));
            if let (RgbEffectKind::PerKey, Some(state)) = (lighting.effect, &device.per_key_lighting)
            {
                y = self.painter_card(ui, device, lighting, state, (x, y, w));
            }
        }
        if has_keys {
            y = self.keyboard_card(ui, device, (x, y, w));
        }
        y
    }

    fn effect_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        now: &LightingState,
        (x, y, w): At,
    ) -> f32 {
        use RgbEffectKind::*;
        let mut card = ui.card(Id("effect", 0), x, y, w, "Effect");
        let mut new = now.clone();
        let effects: Vec<_> = EFFECTS
            .into_iter()
            .filter(|e| *e != PerKey || device.per_key_lighting.is_some())
            .collect();
        let options: Vec<_> = effects.iter().map(|e| (e.label(), *e == now.effect)).collect();
        if let Some(i) = ui.pills(&mut card, &options) {
            new.effect = effects[i];
        }
        card.y += 4.0;
        match now.effect {
            Static | Breathing | Ripple => {
                let (rgb, done) = self.color_editor(ui, &mut card, 0, now.rgb);
                if done {
                    new.rgb = rgb;
                }
            }
            PerKey => {
                let (rgb, done) = self.color_editor(ui, &mut card, 1, self.paint_rgb);
                if done {
                    self.paint_rgb = rgb;
                }
            }
            ScreenSampler => {
                ui.note(
                    &mut card,
                    "The light follows the average color of the main screen.",
                );
            }
            Off | Cycle | Wave => {}
        }
        if now.effect != Off {
            let show = |v: f32| format!("{v:.0}%");
            let value = f32::from(now.brightness);
            let id = Id("brightness", 0);
            if let Some(v) = ui.slider_row(&mut card, id, "Brightness", value, (0.0, 100.0), show) {
                new.brightness = v.round() as u8;
            }
        }
        if matches!(now.effect, Breathing | Cycle | Wave | Ripple) {
            let show = |v: f32| format!("{v:.0}%");
            let value = f32::from(now.speed);
            let id = Id("speed", 0);
            if let Some(v) = ui.slider_row(&mut card, id, "Speed", value, (0.0, 100.0), show) {
                new.speed = v.round() as u8;
            }
        }
        let sync = self.data.config.general.lightsync_sync_all;
        let sub = "Every device with lighting shows the same effect.";
        let mut send = new != *now;
        if ui.toggle(&mut card, "Synchronize all devices", sub, sync) {
            self.edit(move |config| config.general.lightsync_sync_all = !sync);
            send |= !sync;
        }
        if send && new.effect == PerKey {
            let colors = self.key_colors(device);
            self.save_key_colors(device, &new, colors);
        } else if send {
            let command = HardwareCommand::SetLighting {
                device_id: device.id.clone(),
                effect: new.effect,
                rgb: new.rgb,
                brightness: new.brightness,
                speed: new.speed,
            };
            self.save(&device.id, command);
        }
        ui.end_card(card)
    }

    /// Color field with a hue bar, swatches and a hex box. Returns the color to show, and whether
    /// the user has settled on it.
    fn color_editor(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        id: usize,
        rgb: [u8; 3],
    ) -> ([u8; 3], bool) {
        const SIDE_W: f32 = 216.0;
        let row = card.row(168.0);
        let field = RectF::new(row.left, row.top, row.right - SIDE_W, row.top + 132.0);
        let bar = RectF::new(field.left, field.bottom + 10.0, field.right, field.bottom + 24.0);
        let (h, mut s, mut v) = rgb_to_hsv(rgb);
        if s > 0.0 && v > 0.0 {
            self.hue = h;
        }
        let mut hue = self.hue;
        let mut changed = false;
        let mut done = false;
        if let Some(drag) = ui.drag(Id("hue", id), bar.inset(-4.0, -4.0)) {
            hue = ((drag.x - bar.left) / bar.width()).clamp(0.0, 1.0) * 359.9;
            changed = true;
            done = drag.done;
        }
        if let Some(drag) = ui.drag(Id("shade", id), field) {
            s = ((drag.x - field.left) / field.width()).clamp(0.0, 1.0);
            v = 1.0 - ((drag.y - field.top) / field.height()).clamp(0.0, 1.0);
            changed = true;
            done = drag.done;
        }
        if done {
            self.hue = hue;
        }
        let mut shown = if changed { hsv_to_rgb(hue, s, v) } else { rgb };

        ui.cv.fill_with(field, |u, t| hsv_to_rgb(hue, u, 1.0 - t));
        ui.cv.fill_with(bar, |u, _| hsv_to_rgb(u * 359.9, 1.0, 1.0));
        let (cx, cy) = (
            field.left + s * field.width(),
            field.top + (1.0 - v) * field.height(),
        );
        ui.cv.fill_circle(cx, cy, 8.0, COLOR_TEXT_PRIMARY);
        ui.cv.fill_circle(cx, cy, 6.0, Rgba::from_rgb(shown, 255));
        let x = bar.left + hue / 360.0 * bar.width();
        let mark = RectF::xywh(x - 3.0, bar.top - 3.0, 6.0, bar.height() + 6.0);
        ui.cv.fill_rounded_rect(mark, 3.0, COLOR_TEXT_PRIMARY);

        let left = row.right - SIDE_W + 20.0;
        let preview = RectF::new(left, row.top, row.right, row.top + 40.0);
        for (i, (_, swatch)) in RGB_SWATCH_PRESETS.iter().enumerate() {
            let (column, line) = ((i % 4) as f32, (i / 4) as f32);
            let area = RectF::xywh(left + column * 50.0, row.top + 50.0 + line * 34.0, 46.0, 28.0);
            if ui.clicked(area) {
                shown = *swatch;
                done = true;
            }
            ui.cv
                .fill_rounded_rect(area, 7.0, Rgba::from_rgb(*swatch, 255));
            if ui.hovered(area) || shown == *swatch {
                ui.cv
                    .stroke_rounded_rect(area.inset(-2.0, -2.0), 9.0, 1.5, COLOR_TEXT_PRIMARY);
            }
        }
        let hex = RectF::new(left, row.top + 124.0, row.right, row.top + 156.0);
        if let Some(typed) = ui.field(Id("hex", id), hex, &hex_color(shown), "#RRGGBB") {
            if let Some(rgb) = parse_hex_color(&typed) {
                shown = rgb;
                done = true;
            }
        }
        ui.cv
            .fill_rounded_rect(preview, 9.0, Rgba::from_rgb(shown, 255));
        (shown, done && shown != rgb)
    }

    // --- Per-key painting ----------------------------------------------------------------

    fn key_colors(&self, device: &DeviceSnapshot) -> PerKeyColors {
        let shown = device.per_key_lighting.as_ref();
        let shown = shown.and_then(|state| state.colors.clone());
        shown.unwrap_or_else(|| self.saved(&device.id).per_key_colors)
    }

    fn save_key_colors(
        &mut self,
        device: &DeviceSnapshot,
        lighting: &LightingState,
        mut colors: PerKeyColors,
    ) {
        // The device rejects the whole set when it contains a key without its own light.
        if let Some(state) = &device.per_key_lighting {
            colors.retain(|key, _| state.supported_keys.contains(key));
        }
        let command = HardwareCommand::SetPerKeyLighting {
            device_id: device.id.clone(),
            colors,
            base_rgb: lighting.rgb,
            brightness: lighting.brightness,
        };
        self.save(&device.id, command);
    }

    fn painter_card(
        &mut self,
        ui: &mut Ui,
        device: &DeviceSnapshot,
        lighting: &LightingState,
        state: &PerKeyLightingState,
        (x, y, w): At,
    ) -> f32 {
        let mut card = ui.card(Id("painter", 0), x, y, w, "Paint keys");
        let paint = self.paint_rgb;
        let draft = self.paint_draft.take();
        let mut painting = draft.is_some();
        let mut done = false;
        let mut colors = draft.unwrap_or_else(|| self.key_colors(device));
        let mut kind = silhouette_of(device).kind;
        if !art::is_keyboard(kind) {
            kind = crate::types::SilhouetteKind::TklKeyboard;
        }
        let case = draw_keyboard(ui, kind, (card.x, card.y, card.w), |ui, key, rect| {
            if !state.supported_keys.contains(&key.usage) {
                return (Rgba::hex(0x17191D), COLOR_TEXT_TERTIARY);
            }
            // Dragging paints every key that the pointer crosses.
            if let Some(drag) = ui.drag(Id("paint", 0), rect) {
                painting = true;
                done |= drag.done;
                if rect.contains(drag.x, drag.y) {
                    colors.insert(key.usage, paint);
                }
            }
            let [r, g, b] = *colors.get(&key.usage).unwrap_or(&lighting.rgb);
            let luminance = 0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b);
            let text = if luminance > 140.0 {
                COLOR_BG
            } else {
                COLOR_TEXT_PRIMARY
            };
            (Rgba::from_rgb([r, g, b], 255), text)
        });
        card.y = case.bottom + 12.0;
        ui.note(&mut card, "Paint a group with the color above");
        let zones = ZONES.map(|(name, _)| (name, false));
        if let Some(i) = ui.pills(&mut card, &zones) {
            let inside = |key: &u8| ZONES[i].1.iter().any(|(a, b)| (a..=b).contains(&key));
            let keys = state.supported_keys.iter().copied().filter(inside);
            colors.extend(keys.map(|key| (key, paint)));
            done = true;
        }
        let row = card.row(36.0);
        let base = RectF::xywh(row.left, row.top + 4.0, 176.0, 28.0);
        let mut lighting = lighting.clone();
        if ui.button(base, "Use for unpainted keys", Style::Normal) {
            lighting.rgb = paint;
            done = true;
        }
        let clear = RectF::xywh(base.right + 8.0, base.top, 110.0, 28.0);
        if !colors.is_empty() && ui.button(clear, "Remove paint", Style::Normal) {
            colors.clear();
            done = true;
        }
        if done {
            self.save_key_colors(device, &lighting, colors);
        } else if painting {
            self.paint_draft = Some(colors);
        }
        ui.end_card(card)
    }

    // --- Keyboard features ---------------------------------------------------------------

    fn keyboard_card(&mut self, ui: &mut Ui, device: &DeviceSnapshot, (x, y, w): At) -> f32 {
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
            let sub = "Turns off the keys below so that they cannot interrupt a game.";
            if ui.toggle(&mut card, "Game Mode", sub, enabled) {
                let command = HardwareCommand::SetGameMode {
                    device_id: device.id.clone(),
                    enabled: !enabled,
                };
                self.save(&device.id, command);
            }
        }
        if let Some(state) = &device.disabled_keys {
            self.disabled_key_pills(ui, &mut card, device, state);
        }
        ui.end_card(card)
    }

    fn disabled_key_pills(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        device: &DeviceSnapshot,
        state: &DisabledKeysState,
    ) {
        let text = format!("Keys that Game Mode turns off, up to {}", state.max_keys);
        ui.note(card, &text);
        let mut usages = state.selectable.clone().unwrap_or(GAME_MODE_KEYS.to_vec());
        usages.extend(state.disabled.iter().filter(|key| !usages.contains(key)).copied().collect::<Vec<_>>());
        let names: Vec<_> = usages
            .iter()
            .map(|key| keys::usage_name(*key).map_or(format!("Key {key:#04x}"), str::to_owned))
            .collect();
        let options: Vec<_> = names
            .iter()
            .zip(&usages)
            .map(|(name, key)| (name.as_str(), state.disabled.contains(key)))
            .collect();
        let Some(i) = ui.pills(card, &options) else {
            return;
        };
        let mut disabled = state.disabled.clone();
        if disabled.contains(&usages[i]) {
            disabled.retain(|key| *key != usages[i]);
        } else if disabled.len() < usize::from(state.max_keys) {
            disabled.push(usages[i]);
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
}
