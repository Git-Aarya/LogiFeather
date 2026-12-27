//! Profiles that apply while a certain program is in front.

use super::assignments::adjustment_menu;
use super::onboard::color_row;
use super::smart::list_row;
use super::*;
use crate::config::{AppProfileRule, ProfileLighting};
use crate::types::{GesturePreset, RgbEffectKind, SmartActionStep, ThumbwheelMode};
use crate::ui::system::running_programs;

const LIST_W: f32 = 210.0;

/// Programs offered with a thumbwheel function that suits them.
const POPULAR: [(&str, &[&str], ThumbwheelMode); 12] = [
    ("Photoshop", &["Photoshop.exe"], ThumbwheelMode::BrushSize),
    ("Illustrator", &["Illustrator.exe"], ThumbwheelMode::Zoom),
    ("Lightroom", &["Lightroom.exe"], ThumbwheelMode::Zoom),
    ("Figma", &["Figma.exe"], ThumbwheelMode::Zoom),
    ("Blender", &["blender.exe"], ThumbwheelMode::Zoom),
    ("Excel", &["EXCEL.EXE"], ThumbwheelMode::HorizontalScroll),
    ("Word", &["WINWORD.EXE"], ThumbwheelMode::Zoom),
    ("PowerPoint", &["POWERPNT.EXE"], ThumbwheelMode::Zoom),
    ("Browser", &["chrome.exe", "msedge.exe", "firefox.exe"], ThumbwheelMode::TabSwitch),
    ("Teams and Zoom", &["ms-teams.exe", "Zoom.exe"], ThumbwheelMode::Volume),
    ("Spotify", &["Spotify.exe"], ThumbwheelMode::Volume),
    ("Discord", &["Discord.exe"], ThumbwheelMode::Volume),
];

const EFFECTS: [RgbEffectKind; 6] = [
    RgbEffectKind::Static,
    RgbEffectKind::Breathing,
    RgbEffectKind::Cycle,
    RgbEffectKind::Wave,
    RgbEffectKind::Ripple,
    RgbEffectKind::Off,
];

/// `name`, with a number added when another profile already has it.
fn free_name(config: &AppConfig, name: &str) -> String {
    let taken = |name: &str| config.app_profiles.iter().any(|p| p.name == name);
    std::iter::once(name.to_owned())
        .chain((2..).map(|n| format!("{name} {n}")))
        .find(|candidate| !taken(candidate))
        .unwrap()
}

/// Renames a profile together with everything that refers to it by name.
fn rename(config: &mut AppConfig, index: usize, name: &str) {
    if config.app_profiles.get(index).is_none_or(|p| p.name == name) {
        return;
    }
    let name = free_name(config, name);
    let old = std::mem::replace(&mut config.app_profiles[index].name, name.clone());
    if let Some(ring) = config.app_rings.remove(&old) {
        config.app_rings.insert(name.clone(), ring);
    }
    for action in &mut config.smart_actions {
        for step in action.steps.iter_mut().chain(&mut action.on_release_steps) {
            match step {
                SmartActionStep::SwitchProfile { profile } if *profile == old => {
                    *profile = name.clone();
                }
                _ => {}
            }
        }
    }
}

fn program_title(exe: &str) -> String {
    let stem = exe.rsplit_once('.').map_or(exe, |(stem, _)| stem);
    let mut chars = stem.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

impl Studio {
    fn edit_profile(&mut self, change: impl FnOnce(&mut AppProfileRule) + 'static) {
        let index = self.profile;
        self.edit(move |config| {
            if let Some(profile) = config.app_profiles.get_mut(index) {
                change(profile);
            }
        });
    }

    fn add_profile(&mut self, name: &str, programs: Vec<String>, wheel: Option<ThumbwheelMode>) {
        self.profile = self.data.config.app_profiles.len();
        let name = name.to_owned();
        self.edit(move |config| {
            let profile = AppProfileRule {
                name: free_name(config, &name),
                executables: programs,
                enabled: true,
                thumbwheel_mode: wheel,
                ..Default::default()
            };
            config.app_profiles.push(profile);
        });
    }

    pub(super) fn add_profile_program(&mut self, profile: Option<usize>, exe: String) {
        let Some(index) = profile else {
            return self.add_profile(&program_title(&exe), vec![exe], None);
        };
        self.profile = index;
        self.edit_profile(move |p| {
            if !p.executables.iter().any(|e| e.eq_ignore_ascii_case(&exe)) {
                p.executables.push(exe);
            }
        });
    }

    /// Menu of the programs that are running now.
    pub(super) fn running_menu(&mut self, ui: &mut Ui, id: Id, rect: RectF) -> Option<String> {
        let mut listed = None;
        let choice = ui.select(id, rect, "Running program", None, || {
            let programs = running_programs();
            listed = Some(programs.clone());
            programs
        });
        if let Some(programs) = listed {
            self.programs = programs;
        }
        self.programs.get(choice?).cloned()
    }

    pub(super) fn profiles_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let config = self.data.config.clone();
        let mut list = ui.card(Id("profile-list", 0), x, y, LIST_W, "");
        let enabled = config.general.enable_per_app_profiles;
        if ui.toggle(&mut list, "Use app profiles", "", enabled) {
            self.edit(move |c| c.general.enable_per_app_profiles = !enabled);
        }
        list.y += 4.0;
        for (i, profile) in config.app_profiles.iter().enumerate() {
            let sub = match (profile.enabled, profile.executables.len()) {
                (false, _) => "Off".to_owned(),
                (true, 1) => "On, 1 program".to_owned(),
                (true, n) => format!("On, {n} programs"),
            };
            if list_row(ui, &mut list, &profile.name, &sub, i == self.profile) {
                self.profile = i;
            }
        }
        ui.note(&mut list, "Add a profile for");
        let mut row = || {
            let row = list.row(36.0);
            RectF::new(row.left, row.top, row.right, row.bottom - 6.0)
        };
        let (running, browse, popular) = (row(), row(), row());
        if let Some(exe) = self.running_menu(ui, Id("profile-running", 0), running) {
            self.add_profile_program(None, exe);
        }
        if ui.button(browse, "Browse", Style::Normal) {
            self.pick_file(
                FileKind::OpenProgram,
                "",
                FilePurpose::ProfileProgram(None),
            );
        }
        let names = || POPULAR.iter().map(|(name, ..)| (*name).to_owned()).collect();
        let id = Id("profile-popular", 0);
        if let Some(i) = ui.select(id, popular, "Popular program", None, names) {
            let (name, programs, wheel) = POPULAR[i];
            let programs = programs.iter().map(|exe| (*exe).to_owned()).collect();
            self.add_profile(name, programs, Some(wheel));
        }
        let list_bottom = ui.end_card(list);

        let at = (x + LIST_W + GAP, y, w - LIST_W - GAP);
        let bottom = match config.app_profiles.get(self.profile) {
            Some(profile) => self.profile_editor(ui, profile, at),
            None => {
                let text = "A profile changes buttons, pointer speed, lighting and the Actions \
                            Ring while one of its programs is in front.";
                self.empty_page(ui, at, "No profiles yet", text)
            }
        };
        bottom.max(list_bottom)
    }

    fn profile_editor(&mut self, ui: &mut Ui, profile: &AppProfileRule, (x, y, w): At) -> f32 {
        let index = self.profile;
        let mut card = ui.card(Id("profile", 0), x, y, w, "Profile");
        let id = Id("profile-name", index);
        if let Some(name) = ui.field_row(&mut card, id, "Name", &profile.name, "Name") {
            let name = name.trim().to_owned();
            if !name.is_empty() {
                self.edit(move |config| rename(config, index, &name));
            }
        }
        if ui.toggle(&mut card, "Turned on", "", profile.enabled) {
            self.edit_profile(|p| p.enabled = !p.enabled);
        }
        let row = card.row(40.0);
        let mut left = row.left;
        let links = [
            (Page::Assignments, "Edit assignments", 132.0),
            (Page::Ring, "Edit Actions Ring", 126.0),
        ];
        for (page, title, width) in links {
            // Not every device has these pages, so the link may lead to another one.
            let Some(device) = self.device_with(page) else {
                continue;
            };
            let link = RectF::xywh(left, row.top + 6.0, width, 30.0);
            left = link.right + 8.0;
            if ui.button(link, title, Style::Normal) {
                self.select_device(&device);
                self.open(page);
                match page {
                    Page::Ring => self.ring_scope = Some(index),
                    _ => self.scope = Scope::Profile(index),
                }
            }
        }
        let delete = RectF::xywh(row.right - 118.0, row.top + 6.0, 118.0, 30.0);
        if ui.confirm_button(Id("profile-delete", index), delete, "Delete profile") {
            self.edit(move |config| {
                if index < config.app_profiles.len() {
                    config.app_profiles.remove(index);
                }
            });
        }
        let y = ui.end_card(card);

        let mut card = ui.card(Id("profile-programs", 0), x, y, w, "Programs");
        if profile.executables.is_empty() {
            ui.note(&mut card, "Add at least one program, or the profile never applies.");
        }
        for (i, exe) in profile.executables.iter().enumerate() {
            let control = ui.label(&mut card, exe, "", 30.0);
            if ui.icon_button(control, icon::DELETE, Style::Quiet) {
                self.edit_profile(move |p| {
                    if i < p.executables.len() {
                        p.executables.remove(i);
                    }
                });
            }
        }
        let row = card.row(40.0);
        let running = RectF::xywh(row.left, row.top + 6.0, 170.0, 30.0);
        if let Some(exe) = self.running_menu(ui, Id("program-running", 0), running) {
            self.add_profile_program(Some(index), exe);
        }
        let browse = RectF::xywh(running.right + 8.0, running.top, 90.0, 30.0);
        if ui.button(browse, "Browse", Style::Normal) {
            let purpose = FilePurpose::ProfileProgram(Some(index));
            self.pick_file(FileKind::OpenProgram, "", purpose);
        }
        let y = ui.end_card(card);
        self.profile_overrides(ui, profile, (x, y, w))
    }

    fn profile_overrides(&mut self, ui: &mut Ui, profile: &AppProfileRule, (x, y, w): At) -> f32 {
        let index = self.profile;
        let mut card = ui.card(Id("profile-overrides", 0), x, y, w, "While it is active");
        let dpi = profile.dpi_override.map(|d| d.to_string());
        let id = Id("profile-dpi", index);
        let typed = ui.field_row(
            &mut card,
            id,
            "Pointer speed in DPI",
            dpi.as_deref().unwrap_or_default(),
            "Same as always",
        );
        if let Some(typed) = typed {
            // Clearing the box removes the override.
            match typed.trim().parse::<u16>() {
                Ok(dpi) => self.edit_profile(move |p| p.dpi_override = Some(dpi.max(100))),
                Err(_) if typed.trim().is_empty() => self.edit_profile(|p| p.dpi_override = None),
                Err(_) => self.notice("Enter the pointer speed as a number"),
            }
        }
        const SAME: &str = "Same as always";
        let modes = ThumbwheelMode::all();
        let now = profile.thumbwheel_mode;
        let chosen = ui.select_row(
            &mut card,
            Id("profile-wheel", 0),
            ("Thumbwheel", ""),
            now.map_or(SAME, ThumbwheelMode::label),
            Some(now.map_or(0, |m| modes.iter().position(|x| *x == m).unwrap_or(0) + 1)),
            || with_same(SAME, modes.iter().map(|m| m.label())),
        );
        if let Some(i) = chosen {
            let mode = i.checked_sub(1).map(|i| modes[i]);
            self.edit_profile(move |p| p.thumbwheel_mode = mode);
        }
        if now == Some(ThumbwheelMode::CustomAdjustment) {
            let config = self.data.config.clone();
            let id = Id("profile-adjustment", 0);
            let current = profile.thumbwheel_adjustment_id.as_deref();
            if let Some(chosen) = adjustment_menu(ui, &mut card, id, &config, current) {
                self.edit_profile(|p| p.thumbwheel_adjustment_id = Some(chosen));
            }
        }
        let control = ui.label(&mut card, "Game Mode", "", 220.0);
        let states = [("Inherit", None), ("On", Some(true)), ("Off", Some(false))];
        let options = states.map(|(name, state)| (name, state == profile.game_mode_override));
        if let Some(i) = ui.segmented(control, &options) {
            self.edit_profile(move |p| p.game_mode_override = states[i].1);
        }
        let presets = GesturePreset::all();
        let now = profile.gesture_preset;
        let chosen = ui.select_row(
            &mut card,
            Id("profile-gesture", 0),
            ("Gestures", ""),
            now.map_or(SAME, GesturePreset::label),
            Some(now.map_or(0, |m| presets.iter().position(|x| *x == m).unwrap_or(0) + 1)),
            || with_same(SAME, presets.iter().map(|p| p.label())),
        );
        if let Some(i) = chosen {
            let preset = i.checked_sub(1).map(|i| presets[i]);
            self.edit_profile(move |p| p.gesture_preset = preset);
        }
        let on = profile.lighting.is_some();
        if ui.toggle(&mut card, "Own lighting", "", on) {
            self.edit_profile(move |p| {
                p.lighting = (!on).then_some(ProfileLighting {
                    effect: RgbEffectKind::Static,
                    rgb: [0x00, 0x47, 0xFF],
                    brightness: 100,
                });
            });
        }
        if let Some(lighting) = profile.lighting {
            let mut new = lighting;
            let chosen = ui.select_row(
                &mut card,
                Id("profile-effect", 0),
                ("Effect", ""),
                lighting.effect.label(),
                EFFECTS.iter().position(|e| *e == lighting.effect),
                || EFFECTS.iter().map(|e| e.label().to_owned()).collect(),
            );
            if let Some(i) = chosen {
                new.effect = EFFECTS[i];
            }
            let id = Id("profile-color", index);
            if let Some(rgb) = color_row(ui, &mut card, id, lighting.rgb) {
                new.rgb = rgb;
            }
            let id = Id("profile-brightness", 0);
            let value = f32::from(lighting.brightness);
            let show = |v: f32| format!("{v:.0}%");
            if let Some(v) = ui.slider_row(&mut card, id, "Brightness", value, (0.0, 100.0), show) {
                new.brightness = v.round() as u8;
            }
            if new != lighting {
                self.edit_profile(move |p| p.lighting = Some(new));
            }
        }
        ui.end_card(card)
    }
}

fn with_same<'a>(same: &'a str, names: impl Iterator<Item = &'a str>) -> Vec<String> {
    [same].into_iter().chain(names).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SmartAction;

    #[test]
    fn renaming_keeps_references() {
        let mut config = AppConfig::default();
        let old = config.app_profiles[0].name.clone();
        let taken = config.app_profiles[1].name.clone();
        config.smart_actions.push(SmartAction {
            steps: vec![SmartActionStep::SwitchProfile {
                profile: old.clone(),
            }],
            ..Default::default()
        });
        rename(&mut config, 0, &taken);
        let name = config.app_profiles[0].name.clone();
        assert_eq!(name, format!("{taken} 2"));
        assert_eq!(
            config.smart_actions[0].steps[0],
            SmartActionStep::SwitchProfile { profile: name }
        );
        rename(&mut config, 99, "Other");
        assert_eq!(program_title("notepad.exe"), "Notepad");
    }
}
