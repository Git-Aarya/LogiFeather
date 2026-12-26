//! Editor for the Actions Ring.

use super::picker::{Picker, Target};
use super::smart::list_row;
use super::*;

pub(super) const MAX_CHILDREN: usize = 8;

/// The ring that a profile shows, or the global one.
fn ring_of(config: &AppConfig, profile: Option<usize>) -> &[ActionsRingSlice] {
    let profile = profile.and_then(|i| config.app_profiles.get(i));
    let own = profile.and_then(|p| {
        let named = || config.app_rings.get(&p.name).map(|ring| &ring.slices);
        p.actions_ring_override.as_ref().or_else(named)
    });
    own.unwrap_or(&config.actions_ring)
}

/// Whether the profile has a ring of its own.
fn has_own_ring(config: &AppConfig, profile: Option<usize>) -> bool {
    profile
        .and_then(|i| config.app_profiles.get(i))
        .is_some_and(|p| {
            p.actions_ring_override.is_some() || config.app_rings.contains_key(&p.name)
        })
}

/// Bubble or folder entry to edit. A profile gets its own copy of the ring on the first change.
fn bubble_mut(
    config: &mut AppConfig,
    profile: Option<usize>,
    slot: usize,
    child: Option<usize>,
) -> Option<&mut ActionsRingSlice> {
    let ring = match profile {
        None => &mut config.actions_ring,
        Some(i) => {
            let current = ring_of(config, profile).to_vec();
            let profile = config.app_profiles.get_mut(i)?;
            profile.actions_ring_override.get_or_insert(current)
        }
    };
    let bubble = ring.get_mut(slot)?;
    match child {
        None => Some(bubble),
        Some(child) => bubble.folder_children.get_mut(child),
    }
}

impl Studio {
    fn edit_bubble(
        &mut self,
        child: Option<usize>,
        change: impl FnOnce(&mut ActionsRingSlice) + 'static,
    ) {
        let (profile, slot) = (self.ring_scope, self.ring_slot);
        self.edit(move |config| {
            if let Some(bubble) = bubble_mut(config, profile, slot, child) {
                change(bubble);
            }
        });
    }

    pub(super) fn set_bubble_action(
        &mut self,
        profile: Option<usize>,
        slot: usize,
        child: Option<usize>,
        action: RemapAction,
    ) {
        self.edit(move |config| {
            let label = short_title(config, &action);
            if let Some(bubble) = bubble_mut(config, profile, slot, child) {
                *bubble = ActionsRingSlice {
                    label,
                    action,
                    ..Default::default()
                };
            }
        });
    }

    pub(super) fn ring_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        const LEFT_W: f32 = 350.0;
        let config = self.data.config.clone();
        let y = self.ring_scope_row(ui, &config, (x, y, w));
        let ring = ring_of(&config, self.ring_scope);
        self.ring_slot = self.ring_slot.min(ring.len() - 1);

        let mut card = ui.card(Id("ring", 0), x, y, LEFT_W, "Bubbles");
        let area = card.row(300.0);
        self.ring_drawing(ui, area, &config, ring);
        let haptic = config.general.actions_ring_haptic;
        let sub = "On a mouse with haptic feedback.";
        if ui.toggle(&mut card, "Vibrate while choosing", sub, haptic) {
            self.edit(move |c| c.general.actions_ring_haptic = !haptic);
        }
        let row = card.row(38.0);
        let preview = RectF::xywh(row.left, row.top + 6.0, 120.0, 30.0);
        if ui.button(preview, "Preview", Style::Primary) {
            let name = self
                .ring_scope
                .and_then(|i| config.app_profiles.get(i))
                .map_or(String::new(), |p| p.name.clone());
            self.outbox
                .push(DeckEvent::PreviewRing(ring.to_vec(), name));
        }
        let left_bottom = ui.end_card(card);

        let bubble = &ring[self.ring_slot];
        let at = (x + LEFT_W + GAP, y, w - LEFT_W - GAP);
        self.ring_child = self
            .ring_child
            .filter(|i| *i < bubble.folder_children.len());
        let bottom = match self.ring_child {
            Some(child) => self.child_card(ui, &config, bubble, child, at),
            None => self.bubble_card(ui, &config, bubble, at),
        };
        bottom.max(left_bottom)
    }

    fn ring_scope_row(&mut self, ui: &mut Ui, config: &AppConfig, (x, y, w): At) -> f32 {
        let mut names = vec!["All programs".to_owned()];
        names.extend(config.app_profiles.iter().map(|p| p.name.clone()));
        let current = self.ring_scope.map_or(0, |i| i + 1);
        let label = RectF::xywh(x + 2.0, y, 76.0, 32.0);
        ui.text(label, "Ring for", F::Small, COLOR_TEXT_TERTIARY, Left);
        let menu = RectF::xywh(x + 64.0, y, 220.0, 32.0);
        let name = names[current].clone();
        if let Some(i) = ui.select(Id("ring-scope", 0), menu, &name, Some(current), || names) {
            self.ring_scope = i.checked_sub(1);
            self.ring_child = None;
        }
        let side = RectF::new(menu.right + 14.0, y, x + w, y + 32.0);
        if has_own_ring(config, self.ring_scope) {
            let reset = RectF::xywh(side.right - 176.0, y + 1.0, 176.0, 30.0);
            let index = self.ring_scope.unwrap_or_default();
            if ui.confirm_button(Id("ring-reset", index), reset, "Use the common ring") {
                self.edit(move |c| {
                    if let Some(profile) = c.app_profiles.get_mut(index) {
                        profile.actions_ring_override = None;
                        c.app_rings.remove(&profile.name);
                    }
                });
            }
        } else if self.ring_scope.is_some() {
            let text = "Uses the common ring until you change a bubble.";
            ui.text(side, text, F::Small, COLOR_TEXT_TERTIARY, Left);
        }
        y + 32.0 + GAP
    }

    fn ring_drawing(
        &mut self,
        ui: &mut Ui,
        area: RectF,
        config: &AppConfig,
        ring: &[ActionsRingSlice],
    ) {
        const RADIUS: f32 = 108.0;
        const BUBBLE: f32 = 33.0;
        let (cx, cy) = area.center();
        ui.cv
            .stroke_circle(cx, cy, RADIUS, 1.0, COLOR_BORDER);
        for (i, bubble) in ring.iter().enumerate() {
            let angle = i as f32 / ring.len() as f32 * std::f32::consts::TAU;
            let (bx, by) = (cx + RADIUS * angle.sin(), cy - RADIUS * angle.cos());
            let hit = RectF::xywh(bx - BUBBLE, by - BUBBLE, BUBBLE * 2.0, BUBBLE * 2.0);
            if ui.clicked(hit) {
                self.ring_slot = i;
                self.ring_child = None;
            }
            let selected = self.ring_slot == i;
            let fill = if selected {
                COLOR_ACCENT
            } else if ui.hovered(hit) {
                COLOR_SURFACE_HOVER
            } else {
                COLOR_SURFACE_RAISED
            };
            ui.cv.fill_circle(bx, by, BUBBLE, fill);
            ui.cv.stroke_circle(bx, by, BUBBLE, 1.0, COLOR_BORDER);
            let glyph = RectF::xywh(bx - 15.0, by - 24.0, 30.0, 26.0);
            ui.icon(glyph, slice_glyph(bubble), COLOR_TEXT_PRIMARY);
            let text = RectF::xywh(bx - 29.0, by + 1.0, 58.0, 18.0);
            let color = if selected {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_SECONDARY
            };
            ui.text(text, &bubble_label(config, bubble), F::Small, color, Center);
        }
        let hub = RectF::xywh(cx - 50.0, cy - 12.0, 100.0, 24.0);
        let text = format!("Bubble {}", self.ring_slot + 1);
        ui.text(hub, &text, F::Small, COLOR_TEXT_TERTIARY, Center);
    }

    fn bubble_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
        (x, y, w): At,
    ) -> f32 {
        let slot = self.ring_slot;
        let title = format!("Bubble {}", slot + 1);
        let mut card = ui.card(Id("bubble", 0), x, y, w, &title);
        let row = card.row(34.0);
        let folder = bubble.is_folder();
        match ui.segmented(row, &[("Action", !folder), ("Folder", folder)]) {
            Some(0) if folder => self.edit_bubble(None, |b| b.folder_children.clear()),
            Some(1) if !folder => {
                // The action moves into the folder, which cannot be empty.
                self.edit_bubble(None, |b| {
                    let mut first = b.clone();
                    first.folder_children.clear();
                    b.folder_children.push(first);
                    b.label = "Folder".to_owned();
                    b.subtitle.clear();
                    b.icon.clear();
                });
            }
            _ => {}
        }
        card.y += 6.0;
        self.bubble_fields(ui, &mut card, config, bubble, None);
        if folder {
            ui.note(&mut card, "Opens a second ring with these bubbles");
            for (i, child) in bubble.folder_children.iter().enumerate() {
                let label = bubble_label(config, child);
                let action = action_label(config, &child.action);
                if list_row(ui, &mut card, &label, &action, false) {
                    self.ring_child = Some(i);
                }
            }
            if bubble.folder_children.len() < MAX_CHILDREN {
                let row = card.row(38.0);
                let add = RectF::xywh(row.left, row.top + 6.0, 120.0, 30.0);
                if ui.button(add, "Add bubble", Style::Normal) {
                    self.ring_child = Some(bubble.folder_children.len());
                    self.edit_bubble(None, |b| {
                        b.folder_children.push(ActionsRingSlice {
                            label: "New bubble".to_owned(),
                            action: RemapAction::Disabled,
                            ..Default::default()
                        });
                    });
                }
            }
        }
        ui.end_card(card)
    }

    fn child_card(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
        child: usize,
        (x, y, w): At,
    ) -> f32 {
        let title = format!("{}, bubble {}", bubble_label(config, bubble), child + 1);
        let mut card = ui.card(Id("bubble", 1), x, y, w, &title);
        self.bubble_fields(ui, &mut card, config, &bubble.folder_children[child], Some(child));
        let row = card.row(40.0);
        let back = RectF::xywh(row.left, row.top + 8.0, 120.0, 30.0);
        if ui.button(back, "Back to folder", Style::Normal) {
            self.ring_child = None;
        }
        let remove = RectF::xywh(row.right - 120.0, back.top, 120.0, 30.0);
        // A folder without entries would turn back into an action.
        if bubble.folder_children.len() > 1
            && ui.confirm_button(Id("child-remove", child), remove, "Remove")
        {
            self.ring_child = None;
            self.edit_bubble(None, move |b| {
                if child < b.folder_children.len() {
                    b.folder_children.remove(child);
                }
            });
        }
        ui.end_card(card)
    }

    /// Name, action and icon of a bubble.
    fn bubble_fields(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
        child: Option<usize>,
    ) {
        let slot = self.ring_slot;
        let id = slot * 10 + child.map_or(0, |c| c + 1);
        let hint = short_title(config, &bubble.action);
        let name = ui.field_row(card, Id("bubble-name", id), "Name", &bubble.label, &hint);
        if let Some(name) = name {
            let name = name.trim().to_owned();
            self.edit_bubble(child, move |b| b.label = name);
        }
        if !bubble.is_folder() {
            let label = action_label(config, &bubble.action);
            let control = ui.label(card, "Action", "", (card.w * 0.62).min(300.0));
            if ui.button(control, &label, Style::Normal) {
                let target = Target::Bubble {
                    profile: self.ring_scope,
                    slot,
                    child,
                };
                self.picker = Some(Picker::new(target, &title_of(slot, child), &bubble.action));
                self.scroll = 0.0;
            }
        }
        ui.note(card, "Icon");
        let cell = 32.0;
        let per_row = (card.w / cell).floor().max(1.0) as usize;
        let shown = slice_glyph(bubble);
        for icons in RING_ICONS.chunks(per_row) {
            let row = card.row(cell);
            for (i, (name, glyph)) in icons.iter().enumerate() {
                let area = RectF::xywh(row.left + i as f32 * cell, row.top, 29.0, 29.0);
                if ui.clicked(area) {
                    let name = (*name).to_owned();
                    self.edit_bubble(child, move |b| b.icon = name);
                }
                let (fill, color) = if *glyph == shown {
                    (COLOR_ACCENT, COLOR_TEXT_PRIMARY)
                } else if ui.hovered(area) {
                    (COLOR_SURFACE_HOVER, COLOR_TEXT_PRIMARY)
                } else {
                    (COLOR_SURFACE_RAISED, COLOR_TEXT_SECONDARY)
                };
                ui.cv.fill_rounded_rect(area, 8.0, fill);
                ui.icon(area, glyph, color);
            }
        }
        card.y += 10.0;
    }
}

fn title_of(slot: usize, child: Option<usize>) -> String {
    match child {
        None => format!("bubble {}", slot + 1),
        Some(child) => format!("bubble {} in folder {}", child + 1, slot + 1),
    }
}

/// Name of a bubble, which is that of its action when it has none of its own.
pub fn bubble_label(config: &AppConfig, bubble: &ActionsRingSlice) -> String {
    if bubble.label.is_empty() {
        short_title(config, &bubble.action)
    } else {
        bubble.label.clone()
    }
}
