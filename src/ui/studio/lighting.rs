//! Lighting effects, per-key colors, animations and the audio visualizer.

use super::keycontrol::{draw_keyboard, keyboard_shape, KeyFace};
use super::*;
use crate::types::{
    AudioVisualizerConfig, AudioVizMode, LightingProtocol, LightingState, PerKeyLightingState,
    RgbAnimation, RgbAnimationFrame, RgbEffectKind,
};

const MAX_FRAMES: usize = 16;

/// Groups of keys that are painted together, as ranges of usage IDs.
const ZONES: [(&str, &[(u8, u8)]); 7] = [
    ("All", &[(0x00, 0xFF)]),
    ("WASD", &[(0x04, 0x04), (0x07, 0x07), (0x16, 0x16), (0x1A, 0x1A)]),
    ("Arrows", &[(0x4F, 0x52)]),
    ("F-Row", &[(0x3A, 0x45)]),
    ("Modifiers", &[(0xE0, 0xE7)]),
    ("Numbers", &[(0x1E, 0x27)]),
    ("Numpad", &[(0x53, 0x63)]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Presets,
    Freestyle,
    Animations,
    Screen,
    Audio,
}

impl Tab {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Presets, "Presets"),
        (Self::Freestyle, "Freestyle"),
        (Self::Animations, "Animations"),
        (Self::Screen, "Screen Sampler"),
        (Self::Audio, "Audio Visualizer"),
    ];

    fn of(effect: RgbEffectKind) -> Self {
        match effect {
            RgbEffectKind::PerKey => Self::Freestyle,
            RgbEffectKind::CustomAnimation => Self::Animations,
            RgbEffectKind::ScreenSampler => Self::Screen,
            RgbEffectKind::AudioVisualizer => Self::Audio,
            _ => Self::Presets,
        }
    }

    /// The effect that starts with the tab. Presets have several, so none starts by itself.
    fn effect(self) -> Option<RgbEffectKind> {
        match self {
            Self::Presets => None,
            Self::Freestyle => Some(RgbEffectKind::PerKey),
            Self::Animations => Some(RgbEffectKind::CustomAnimation),
            Self::Screen => Some(RgbEffectKind::ScreenSampler),
            Self::Audio => Some(RgbEffectKind::AudioVisualizer),
        }
    }

    fn works_on(self, device: &DeviceSnapshot) -> bool {
        let protocol = device.lighting.as_ref().map(|l| l.protocol);
        match self {
            Self::Presets => device.lighting.is_some(),
            Self::Freestyle => device.per_key_lighting.is_some(),
            // Backlights have one color.
            _ => protocol != Some(LightingProtocol::Backlight1982),
        }
    }
}

impl Studio {
    /// What the device shows. Without a report from the device, what was last chosen here.
    fn lighting_of(&self, device: &DeviceSnapshot) -> Option<LightingState> {
        if let Some(lighting) = &device.lighting {
            return Some(lighting.clone());
        }
        device.per_key_lighting.as_ref()?;
        let saved = self.saved(&device.id);
        Some(LightingState {
            protocol: LightingProtocol::RgbEffects8071,
            effect: saved.lighting_effect.unwrap_or(RgbEffectKind::PerKey),
            rgb: saved.lighting_rgb.unwrap_or([0x00, 0x47, 0xFF]),
            brightness: saved.lighting_brightness.unwrap_or(100),
            speed: saved.lighting_speed.unwrap_or(50),
            software_control: true,
        })
    }

    pub(super) fn lighting_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let devices = self.data.snapshots.clone();
        let Some(device) = devices.get(self.device_index()) else {
            return self.no_device(ui, (x, y, w));
        };
        let Some(now) = self.lighting_of(device) else {
            let text = "This device has no lighting that LogiFeather can control.";
            return self.empty_page(ui, (x, y, w), "No lighting", text);
        };
        let y = self.device_notice(ui, device, (x, y, w));
        let tabs = Tab::ALL.into_iter().filter(|(tab, _)| tab.works_on(device));
        let tabs: Vec<_> = tabs.collect();
        let wanted = self.lighting_tab.unwrap_or(Tab::of(now.effect));
        let tab = if wanted.works_on(device) {
            wanted
        } else {
            tabs[0].0
        };
        let mut new = now.clone();
        let mut y = y;
        if tabs.len() > 1 {
            let row = RectF::xywh(x, y, w, 34.0);
            let options: Vec<_> = tabs.iter().map(|(t, name)| (*name, *t == tab)).collect();
            if let Some(i) = ui.segmented(row, &options) {
                let effect = tabs[i].0.effect();
                // The presets stay open while another kind of effect is still running.
                self.lighting_tab = effect.is_none().then_some(Tab::Presets);
                self.paint_draft = None;
                new.effect = effect.unwrap_or(now.effect);
            }
            y = row.bottom + GAP;
        }

        let title = match tab {
            Tab::Presets => "Effect",
            Tab::Freestyle => "Color",
            Tab::Animations => "Animation",
            Tab::Screen => "Screen Sampler",
            Tab::Audio => "Audio Visualizer",
        };
        let mut card = ui.card(Id("effect", tab as usize), x, y, w, title);
        let mut animation = self.animation_of(device);
        let drawn = animation.clone();
        match tab {
            Tab::Presets => self.preset_rows(ui, &mut card, &mut new),
            Tab::Freestyle => {
                let (rgb, done) = self.color_editor(ui, &mut card, 1, self.paint_rgb);
                if done {
                    self.paint_rgb = rgb;
                }
            }
            Tab::Animations => self.animation_rows(ui, &mut card, device, &now, &mut animation),
            Tab::Screen => {
                let text = "The light follows the average color of the main screen.";
                ui.note(&mut card, text);
            }
            Tab::Audio => self.visualizer_rows(ui, &mut card, device, &now),
        }
        if now.effect != RgbEffectKind::Off {
            let show = |v: f32| format!("{v:.0}%");
            let value = f32::from(now.brightness);
            let id = Id("brightness", 0);
            if let Some(v) = ui.slider_row(&mut card, id, "Brightness", value, (0.0, 100.0), show) {
                new.brightness = v.round() as u8;
            }
        }
        let sync = self.data.config.general.lightsync_sync_all;
        let sub = "Every device with lighting shows the same effect.";
        let mut send = new != now;
        if ui.toggle(&mut card, "Synchronize all devices", sub, sync) {
            self.edit(move |config| config.general.lightsync_sync_all = !sync);
            send |= !sync;
        }
        if send {
            self.apply_lighting(device, &new);
        }
        let y = ui.end_card(card);

        let Some(state) = &device.per_key_lighting else {
            self.save_animation_if_new(device, &now, drawn, animation);
            return y;
        };
        match tab {
            Tab::Freestyle => {
                let colors = self.key_colors(device);
                let mut card = ui.card(Id("painter", 0), x, y, w, "Paint keys");
                let painted = self.paint_keys(ui, &mut card, device, state, colors, now.rgb);
                if let Some((colors, rgb)) = painted {
                    self.save_key_colors(device, &LightingState { rgb, ..now }, colors);
                }
                ui.end_card(card)
            }
            Tab::Animations => {
                let title = format!("Frame {}", self.frame + 1);
                let mut card = ui.card(Id("painter", 0), x, y, w, &title);
                let frame = &mut animation.frames[self.frame];
                let (colors, base) = (frame.keys.clone(), frame.base_rgb);
                let painted = self.paint_keys(ui, &mut card, device, state, colors, base);
                if let Some((colors, base)) = painted {
                    (frame.keys, frame.base_rgb) = (colors, base);
                }
                let y = ui.end_card(card);
                self.save_animation_if_new(device, &now, drawn, animation);
                y
            }
            _ => y,
        }
    }

    /// Starts an effect with everything that is stored for it.
    fn apply_lighting(&mut self, device: &DeviceSnapshot, new: &LightingState) {
        match new.effect {
            RgbEffectKind::PerKey => {
                let colors = self.key_colors(device);
                self.save_key_colors(device, new, colors);
            }
            RgbEffectKind::AudioVisualizer => {
                let config = self.saved(&device.id).audio_visualizer;
                self.save_visualizer(device, new, config);
            }
            RgbEffectKind::CustomAnimation => {
                let animation = self.animation_of(device);
                self.save_animation(device, new, animation);
            }
            _ => {
                let command = HardwareCommand::SetLighting {
                    device_id: device.id.clone(),
                    effect: new.effect,
                    rgb: new.rgb,
                    brightness: new.brightness,
                    speed: new.speed,
                };
                self.save(&device.id, command);
            }
        }
    }

    fn preset_rows(&mut self, ui: &mut Ui, card: &mut Card, new: &mut LightingState) {
        use RgbEffectKind::*;
        let now = new.clone();
        let effects = RgbEffectKind::all();
        let options: Vec<_> = effects.iter().map(|e| (e.label(), *e == now.effect)).collect();
        if let Some(i) = ui.pills(card, &options) {
            new.effect = effects[i];
        }
        card.y += 4.0;
        if matches!(now.effect, Static | Breathing | Ripple | Starlight | EchoPress) {
            let (rgb, done) = self.color_editor(ui, card, 0, now.rgb);
            if done {
                new.rgb = rgb;
            }
        }
        if matches!(now.effect, Breathing | Cycle | Wave | Ripple) {
            let show = |v: f32| format!("{v:.0}%");
            let value = f32::from(now.speed);
            let id = Id("speed", 0);
            if let Some(v) = ui.slider_row(card, id, "Speed", value, (0.0, 100.0), show) {
                new.speed = v.round() as u8;
            }
        }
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

    // --- Audio visualizer ----------------------------------------------------------------

    fn save_visualizer(
        &mut self,
        device: &DeviceSnapshot,
        lighting: &LightingState,
        config: AudioVisualizerConfig,
    ) {
        let command = HardwareCommand::SetAudioVisualizer {
            device_id: device.id.clone(),
            config,
            brightness: lighting.brightness,
        };
        self.save(&device.id, command);
    }

    fn visualizer_rows(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        device: &DeviceSnapshot,
        now: &LightingState,
    ) {
        let before = self.saved(&device.id).audio_visualizer;
        let mut config = before.clone();
        let text = if device.per_key_lighting.is_some() {
            "The keys follow the sound that this computer plays."
        } else {
            "The light follows the loudness of the sound that this computer plays."
        };
        ui.note(card, text);
        let modes = AudioVizMode::all();
        let row = card.row(34.0);
        let options: Vec<_> = modes.iter().map(|m| (m.label(), *m == before.mode)).collect();
        if let Some(i) = ui.segmented(row, &options) {
            config.mode = modes[i];
        }
        card.y += 8.0;
        let second = self.second_color;
        let row = card.row(34.0);
        let options = [("Main color", !second), ("Second color", second)];
        if let Some(i) = ui.segmented(row, &options) {
            self.second_color = i == 1;
        }
        card.y += 8.0;
        let color = if second {
            &mut config.secondary_rgb
        } else {
            &mut config.primary_rgb
        };
        let (rgb, done) = self.color_editor(ui, card, 2 + usize::from(second), *color);
        if done {
            *color = rgb;
        }
        let show = |v: f32| format!("{v:.0}%");
        let value = f32::from(before.sensitivity.clamp(10, 200));
        let id = Id("audio-sensitivity", 0);
        if let Some(v) = ui.slider_row(card, id, "Sensitivity", value, (10.0, 200.0), show) {
            config.sensitivity = v.round() as u8;
        }
        if config != before {
            self.save_visualizer(device, now, config);
        }
    }

    // --- Animations ----------------------------------------------------------------------

    /// The stored animation, which always has a frame to edit.
    fn animation_of(&mut self, device: &DeviceSnapshot) -> RgbAnimation {
        let mut animation = self.saved(&device.id).custom_animation;
        if animation.frames.is_empty() {
            animation.frames.push(RgbAnimationFrame::default());
        }
        self.frame = self.frame.min(animation.frames.len() - 1);
        animation
    }

    fn save_animation(
        &mut self,
        device: &DeviceSnapshot,
        lighting: &LightingState,
        mut animation: RgbAnimation,
    ) {
        if let Some(state) = &device.per_key_lighting {
            for frame in &mut animation.frames {
                frame.keys.retain(|key, _| state.supported_keys.contains(key));
            }
        }
        let command = HardwareCommand::SetCustomAnimation {
            device_id: device.id.clone(),
            animation,
            brightness: lighting.brightness,
        };
        self.save(&device.id, command);
    }

    fn save_animation_if_new(
        &mut self,
        device: &DeviceSnapshot,
        lighting: &LightingState,
        before: RgbAnimation,
        animation: RgbAnimation,
    ) {
        if animation != before {
            self.save_animation(device, lighting, animation);
        }
    }

    fn animation_rows(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        device: &DeviceSnapshot,
        now: &LightingState,
        animation: &mut RgbAnimation,
    ) {
        let count = animation.frames.len();
        let names: Vec<_> = (1..=count).map(|n| n.to_string()).collect();
        let options: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, name)| (name.as_str(), i == self.frame))
            .collect();
        ui.note(card, "Frames, shown one after the other");
        if let Some(i) = ui.pills(card, &options) {
            self.frame = i;
            self.paint_draft = None;
        }
        let row = card.row(38.0);
        let button = |i: f32| RectF::xywh(row.left + i * 104.0, row.top, 98.0, 28.0);
        let frame = self.frame;
        if count < MAX_FRAMES {
            if ui.button(button(0.0), "Add", Style::Normal) {
                animation.frames.insert(frame + 1, RgbAnimationFrame::default());
                self.frame += 1;
            }
            if ui.button(button(1.0), "Duplicate", Style::Normal) {
                let copy = animation.frames[frame].clone();
                animation.frames.insert(frame + 1, copy);
                self.frame += 1;
            }
        }
        if count > 1 && ui.button(button(2.0), "Remove", Style::Normal) {
            animation.frames.remove(frame);
            self.frame = frame.min(count - 2);
        }
        let play = RectF::xywh(row.right - 98.0, row.top, 98.0, 28.0);
        if ui.button(play, "Play", Style::Primary) {
            self.save_animation(device, now, animation.clone());
        }
        let shown = &mut animation.frames[self.frame];
        let show = |v: f32| format!("{:.0} ms", (v / 10.0).round() * 10.0);
        let value = f32::from(shown.duration_ms.clamp(50, 3000));
        let id = Id("frame-duration", self.frame);
        if let Some(v) = ui.slider_row(card, id, "Duration", value, (50.0, 3000.0), show) {
            shown.duration_ms = (v / 10.0).round() as u16 * 10;
        }
        // Without lights for single keys, a frame is one color.
        if device.per_key_lighting.is_some() {
            let (rgb, done) = self.color_editor(ui, card, 1, self.paint_rgb);
            if done {
                self.paint_rgb = rgb;
            }
        } else {
            let (rgb, done) = self.color_editor(ui, card, 4, shown.base_rgb);
            if done {
                shown.base_rgb = rgb;
            }
        }
        let sub = "Starts again after the last frame.";
        if ui.toggle(card, "Repeat", sub, animation.loop_frames) {
            animation.loop_frames = !animation.loop_frames;
        }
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

    /// Lets the user paint `colors` over `base`. Returns both after every finished change.
    fn paint_keys(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        device: &DeviceSnapshot,
        state: &PerKeyLightingState,
        colors: PerKeyColors,
        mut base: [u8; 3],
    ) -> Option<(PerKeyColors, [u8; 3])> {
        let paint = self.paint_rgb;
        let draft = self.paint_draft.take();
        let mut painting = draft.is_some();
        let mut done = false;
        let mut colors = draft.unwrap_or(colors);
        if device.is_keyboard() {
            let at = (card.x, card.y, card.w);
            let case = draw_keyboard(ui, keyboard_shape(device), at, |ui, key, rect| {
                if !state.supported_keys.contains(&key.usage) {
                    return KeyFace::plain(Rgba::hex(0x17191D), COLOR_TEXT_TERTIARY);
                }
                // Dragging paints every key that the pointer crosses.
                if let Some(drag) = ui.drag(Id("paint", 0), rect) {
                    painting = true;
                    done |= drag.done;
                    if rect.contains(drag.x, drag.y) {
                        colors.insert(key.usage, paint);
                    }
                }
                let [r, g, b] = *colors.get(&key.usage).unwrap_or(&base);
                let luminance = 0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b);
                let text = if luminance > 140.0 {
                    COLOR_BG
                } else {
                    COLOR_TEXT_PRIMARY
                };
                KeyFace::plain(Rgba::from_rgb([r, g, b], 255), text)
            });
            card.y = case.bottom + 12.0;
            ui.note(card, "Paint a group with the color above");
            let zones = ZONES.map(|(name, _)| (name, false));
            if let Some(i) = ui.pills(card, &zones) {
                let inside = |key: &u8| ZONES[i].1.iter().any(|(a, b)| (a..=b).contains(&key));
                let keys = state.supported_keys.iter().copied().filter(inside);
                colors.extend(keys.map(|key| (key, paint)));
                done = true;
            }
        } else {
            // The lights of a mouse are numbered and have no place on a keyboard.
            ui.note(card, "Click a light to give it the color above");
            let lights = 1..=state.supported_keys.len();
            let names: Vec<_> = lights.map(|n| format!("Light {n}")).collect();
            let painted = |key: &u8| colors.contains_key(key);
            let options: Vec<_> = names
                .iter()
                .zip(&state.supported_keys)
                .map(|(name, key)| (name.as_str(), painted(key)))
                .collect();
            if let Some(i) = ui.pills(card, &options) {
                colors.insert(state.supported_keys[i], paint);
                done = true;
            }
        }
        let row = card.row(36.0);
        let rest = RectF::xywh(row.left, row.top + 4.0, 176.0, 28.0);
        if ui.button(rest, "Use for unpainted keys", Style::Normal) {
            base = paint;
            done = true;
        }
        let clear = RectF::xywh(rest.right + 8.0, rest.top, 110.0, 28.0);
        if !colors.is_empty() && ui.button(clear, "Remove paint", Style::Normal) {
            colors.clear();
            done = true;
        }
        if done {
            return Some((colors, base));
        }
        self.paint_draft = painting.then_some(colors);
        None
    }
}
