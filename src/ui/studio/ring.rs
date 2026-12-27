//! Logi Options+ style visual Actions Ring Studio editor.
//!
//! Left pane: interactive floating 8-bubble ring (matching the live overlay 1:1) with click
//! selection, drag-to-swap bubbles, folder drill-down up to 9 sub-bubbles, trigger mode, haptic
//! toggle, and live preview. Right pane: categorized Plugin & Action Library (1-click assign or
//! drag-and-drop) plus full Bubble & Folder customizer (icon, accent tint, live scroll dial).

use std::cell::RefCell;

use super::picker::{Picker, Target};
use super::smart::list_row;
use super::*;
use crate::types::{
    RingDialKind, RingTriggerMode, MAX_RING_FOLDER_BUBBLES, MAX_RING_ROOT_BUBBLES,
};
use crate::ui::plugins_catalog::{
    app_ring_presets, search_catalog, universal_categories, universal_to_slice,
    UniversalCatalogItem,
};

pub(super) const MAX_CHILDREN: usize = MAX_RING_FOLDER_BUBBLES;

#[derive(Default)]
struct RingUiState {
    /// 0 = Action Library, 1 = Customize Bubble.
    right_tab: usize,
    category_idx: usize,
    search_query: String,
    /// Bounding rects of the 8 bubbles on the left ring preview (updated each frame for drop hit-testing).
    bubble_rects: Vec<RectF>,
    /// Active drag payload for visual drop-target highlighting.
    active_drag_bubble: Option<usize>,
    active_drag_plugin: Option<usize>,
}

thread_local! {
    static RING_UI: RefCell<RingUiState> = RefCell::new(RingUiState::default());
}

const BUBBLE_ACCENTS: &[(&str, Option<[u8; 3]>)] = &[
    ("Cobalt", None),
    ("Sky", Some([0x31, 0xA8, 0xFF])),
    ("Emerald", Some([0x1D, 0xB9, 0x54])),
    ("Crimson", Some([0xEF, 0x44, 0x44])),
    ("Violet", Some([0x8B, 0x5C, 0xF6])),
    ("Amber", Some([0xF5, 0x9E, 0x0B])),
    ("Indigo", Some([0x58, 0x65, 0xF2])),
];

/// The ring that a profile shows, or the global one.
fn ring_of(config: &AppConfig, profile: Option<usize>) -> &[ActionsRingSlice] {
    let profile = profile.and_then(|i| config.app_profiles.get(i));
    let own = profile.and_then(|p| {
        let named = || config.app_rings.get(&p.name).map(|ring| &ring.slices);
        p.actions_ring_override.as_ref().or_else(named)
    });
    own.unwrap_or(&config.actions_ring)
}

fn has_own_ring(config: &AppConfig, profile: Option<usize>) -> bool {
    profile
        .and_then(|i| config.app_profiles.get(i))
        .is_some_and(|p| {
            p.actions_ring_override.is_some() || config.app_rings.contains_key(&p.name)
        })
}

fn ring_mut(config: &mut AppConfig, profile: Option<usize>) -> Option<&mut Vec<ActionsRingSlice>> {
    match profile {
        None => Some(&mut config.actions_ring),
        Some(i) => {
            let current = ring_of(config, profile).to_vec();
            let profile = config.app_profiles.get_mut(i)?;
            Some(profile.actions_ring_override.get_or_insert(current))
        }
    }
}

fn bubble_mut(
    config: &mut AppConfig,
    profile: Option<usize>,
    slot: usize,
    child: Option<usize>,
) -> Option<&mut ActionsRingSlice> {
    let ring = ring_mut(config, profile)?;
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
                bubble.label = label;
                bubble.action = action;
                bubble.folder_children.clear();
            }
        });
    }

    pub(super) fn ring_page(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        const LEFT_W: f32 = 368.0;
        let config = self.data.config.clone();
        let y = self.ring_scope_row(ui, &config, (x, y, w));
        let ring = ring_of(&config, self.ring_scope);
        let max_root = ring.len().clamp(1, MAX_RING_ROOT_BUBBLES);
        self.ring_slot = self.ring_slot.min(max_root - 1);

        // Left: Live floating Actions Ring visual preview matching the overlay 1:1.
        let mut card = ui.card(Id("ring", 0), x, y, LEFT_W, "Actions Ring Preview");
        let area = card.row(312.0);
        self.ring_drawing(ui, area, &config, &ring[..max_root]);
        ui.note(
            &mut card,
            "Click a bubble to edit, drag to swap, or assign from Plugins.",
        );

        // Trigger mode selector (Smart / Tap / Hold-Flick).
        let mode = config.general.ring_trigger_mode;
        let mode_row = card.row(32.0);
        let modes = [
            ("Smart", mode == RingTriggerMode::Both),
            ("Tap", mode == RingTriggerMode::TapToggle),
            ("Hold-Flick", mode == RingTriggerMode::HoldFlick),
        ];
        if let Some(picked) = ui.segmented(mode_row, &modes) {
            let next = match picked {
                1 => RingTriggerMode::TapToggle,
                2 => RingTriggerMode::HoldFlick,
                _ => RingTriggerMode::Both,
            };
            self.edit(move |c| c.general.ring_trigger_mode = next);
        }

        let haptic = config.general.actions_ring_haptic;
        if ui.toggle(
            &mut card,
            "Haptic feedback",
            "Tactile ticks on bubble hover, dial notch, and folder open.",
            haptic,
        ) {
            self.edit(move |c| c.general.actions_ring_haptic = !haptic);
        }

        let row = card.row(38.0);
        let preview = RectF::xywh(row.left, row.top + 6.0, 148.0, 30.0);
        if ui.button(preview, "Preview Live Ring", Style::Primary) {
            let name = self
                .ring_scope
                .and_then(|i| config.app_profiles.get(i))
                .map_or_else(|| "Actions Ring".to_owned(), |p| p.name.clone());
            self.outbox
                .push(DeckEvent::PreviewRing(ring.to_vec(), name));
        }
        let left_bottom = ui.end_card(card);

        // Right: Logi Options+ split sidebar (Plugin Library + Customize Bubble).
        let bubble = &ring[self.ring_slot];
        let at = (x + LEFT_W + GAP, y, w - LEFT_W - GAP);
        self.ring_child = self
            .ring_child
            .filter(|i| *i < bubble.folder_children.len());
        let right_bottom = self.ring_right_panel(ui, &config, bubble, at);

        if !ui.dragging() {
            RING_UI.with(|s| {
                let mut st = s.borrow_mut();
                st.active_drag_bubble = None;
                st.active_drag_plugin = None;
            });
        }

        right_bottom.max(left_bottom)
    }

    fn ring_scope_row(&mut self, ui: &mut Ui, config: &AppConfig, (x, y, w): At) -> f32 {
        let mut names = vec!["Global (All Apps)".to_owned()];
        names.extend(config.app_profiles.iter().map(|p| p.name.clone()));
        let current = self.ring_scope.map_or(0, |i| i + 1);
        let label = RectF::xywh(x + 2.0, y, 60.0, 32.0);
        ui.text(label, "Ring for", F::Small, COLOR_TEXT_TERTIARY, Left);
        let menu = RectF::xywh(x + 62.0, y, 188.0, 32.0);
        let name = names[current].clone();
        if let Some(i) = ui.select(Id("ring-scope", 0), menu, &name, Some(current), || names) {
            self.ring_scope = i.checked_sub(1);
            self.ring_child = None;
        }

        // 1-click Load App Ring Preset dropdown.
        let presets = app_ring_presets();
        let preset_names: Vec<String> = presets.iter().map(|(n, ..)| (*n).to_owned()).collect();
        let preset_rect = RectF::xywh(menu.right + 10.0, y, 196.0, 32.0);
        if let Some(idx) = ui.select(
            Id("ring-preset", 0),
            preset_rect,
            "Load App Preset...",
            None,
            || preset_names,
        ) {
            if let Some((_, _, slices)) = presets.into_iter().nth(idx) {
                let profile = self.ring_scope;
                self.ring_child = None;
                self.edit(move |c| {
                    if let Some(target) = ring_mut(c, profile) {
                        *target = slices;
                    }
                });
            }
        }

        if has_own_ring(config, self.ring_scope) {
            let reset = RectF::xywh(x + w - 156.0, y + 1.0, 156.0, 30.0);
            let index = self.ring_scope.unwrap_or_default();
            if ui.confirm_button(Id("ring-reset", index), reset, "Use Global Ring") {
                self.edit(move |c| {
                    if let Some(profile) = c.app_profiles.get_mut(index) {
                        profile.actions_ring_override = None;
                        c.app_rings.remove(&profile.name);
                    }
                });
            }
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
        const RADIUS: f32 = 112.0;
        const BUBBLE: f32 = 34.0;
        const HUB: f32 = 42.0;
        let (cx, cy) = area.center();

        // Frosted guide ring connecting floating bubbles.
        ui.cv
            .stroke_circle(cx, cy, RADIUS, 1.8, Rgba::hex_alpha(0x424A5E, 140));

        let rects: Vec<RectF> = (0..ring.len())
            .map(|i| {
                let angle = i as f32 / ring.len().max(1) as f32 * std::f32::consts::TAU;
                let (bx, by) = (cx + RADIUS * angle.sin(), cy - RADIUS * angle.cos());
                RectF::xywh(bx - BUBBLE, by - BUBBLE, BUBBLE * 2.0, BUBBLE * 2.0)
            })
            .collect();
        RING_UI.with(|s| s.borrow_mut().bubble_rects = rects.clone());

        let (dragging_bubble, dragging_plugin) = RING_UI.with(|s| {
            let st = s.borrow();
            (st.active_drag_bubble, st.active_drag_plugin)
        });

        let mut selected_angle = 0.0f32;
        for (i, bubble) in ring.iter().enumerate() {
            let angle = i as f32 / ring.len().max(1) as f32 * std::f32::consts::TAU;
            let (bx, by) = (cx + RADIUS * angle.sin(), cy - RADIUS * angle.cos());
            let hit = rects[i];
            let hovered = ui.hovered(hit);

            if let Some(drag) = ui.drag(Id("ring-bubble-drag", i), hit) {
                RING_UI.with(|s| s.borrow_mut().active_drag_bubble = Some(i));
                if drag.done {
                    RING_UI.with(|s| s.borrow_mut().active_drag_bubble = None);
                    if let Some(target) = rects.iter().position(|r| r.contains(drag.x, drag.y)) {
                        if target != i {
                            let profile = self.ring_scope;
                            self.ring_slot = target;
                            self.ring_child = None;
                            self.edit(move |c| {
                                if let Some(r) = ring_mut(c, profile) {
                                    if i < r.len() && target < r.len() {
                                        r.swap(i, target);
                                    }
                                }
                            });
                        } else {
                            self.ring_slot = i;
                            self.ring_child = None;
                        }
                    } else {
                        self.ring_slot = i;
                        self.ring_child = None;
                    }
                } else {
                    self.ring_slot = i;
                    self.ring_child = None;
                }
            }

            let selected = self.ring_slot == i;
            if selected {
                selected_angle = angle;
            }
            let drop_ready = hovered && (dragging_bubble.is_some() || dragging_plugin.is_some());
            let accent = bubble
                .accent_rgb
                .map(|rgb| Rgba::from_rgb(rgb, 255))
                .unwrap_or(COLOR_ACCENT);

            let r = if selected || drop_ready { BUBBLE + 2.5 } else { BUBBLE };
            let fill = if selected || drop_ready {
                accent
            } else if hovered {
                COLOR_SURFACE_HOVER
            } else {
                Rgba::hex(0x16181E)
            };
            let edge = if selected || drop_ready {
                Rgba::hex(0xC6DAFF)
            } else if bubble.is_folder() || bubble.is_dial() {
                Rgba::hex_alpha(0x5B8CFF, 185)
            } else {
                COLOR_BORDER
            };

            ui.cv.fill_circle(bx, by, r, fill);
            ui.cv
                .stroke_circle(bx, by, r - 0.5, if selected { 1.8 } else { 1.1 }, edge);

            if bubble.is_dial() {
                ui.cv.stroke_arc(
                    bx,
                    by,
                    r - 3.6,
                    -std::f32::consts::TAU * 0.25,
                    std::f32::consts::TAU * 0.45,
                    2.0,
                    if selected {
                        COLOR_TEXT_PRIMARY
                    } else {
                        COLOR_ACCENT_TEXT
                    },
                );
            } else if bubble.is_folder() {
                for d in [-5.5f32, 0.0, 5.5] {
                    ui.cv.fill_circle(
                        bx + d,
                        by + r - 7.0,
                        1.5,
                        if selected {
                            COLOR_TEXT_PRIMARY
                        } else {
                            COLOR_ACCENT_TEXT
                        },
                    );
                }
            }

            let glyph = RectF::xywh(bx - 15.0, by - 22.0, 30.0, 24.0);
            ui.icon(glyph, slice_glyph(bubble), COLOR_TEXT_PRIMARY);
            let text = RectF::xywh(bx - 28.0, by + 2.0, 56.0, 17.0);
            let color = if selected {
                COLOR_TEXT_PRIMARY
            } else {
                COLOR_TEXT_SECONDARY
            };
            ui.text(text, &bubble_label(config, bubble), F::Small, color, Center);
        }

        // Detached center hub with directional cobalt arc pointing to selected bubble.
        ui.cv.fill_circle(cx, cy, HUB, Rgba::hex(0x101217));
        ui.cv.stroke_circle(cx, cy, HUB - 0.5, 1.2, COLOR_BORDER);
        let arc_span = std::f32::consts::TAU / 11.0;
        ui.cv.stroke_arc(
            cx,
            cy,
            HUB - 2.0,
            selected_angle - arc_span * 0.5,
            arc_span,
            2.6,
            COLOR_ACCENT_TEXT,
        );

        let cur = &ring[self.ring_slot];
        let line1 = RectF::xywh(cx - 38.0, cy - 14.0, 76.0, 16.0);
        let line2 = RectF::xywh(cx - 38.0, cy + 2.0, 76.0, 15.0);
        ui.text(line1, &bubble_label(config, cur), F::Small, COLOR_TEXT_PRIMARY, Center);
        let badge = if cur.is_folder() {
            format!("Folder ({})", cur.folder_children.len())
        } else if cur.is_dial() {
            "Live Dial".to_owned()
        } else {
            format!("Bubble {}", self.ring_slot + 1)
        };
        ui.text(line2, &badge, F::Small, COLOR_ACCENT_TEXT, Center);
    }

    fn ring_right_panel(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
        (x, y, w): At,
    ) -> f32 {
        let (right_tab, cat_idx) = RING_UI.with(|s| {
            let st = s.borrow();
            (st.right_tab, st.category_idx)
        });

        let title = if let Some(child) = self.ring_child {
            format!("{}, sub-bubble {}", bubble_label(config, bubble), child + 1)
        } else {
            format!("Bubble {} — {}", self.ring_slot + 1, bubble_label(config, bubble))
        };
        let mut card = ui.card(Id("ring-right", 0), x, y, w, &title);

        let tab_row = card.row(32.0);
        if let Some(tab) = ui.segmented(
            tab_row,
            &[("Action Library", right_tab == 0), ("Customize", right_tab == 1)],
        ) {
            RING_UI.with(|s| s.borrow_mut().right_tab = tab);
        }
        card.y += 6.0;

        if right_tab == 0 {
            self.plugin_library_panel(ui, &mut card, cat_idx);
        } else if let Some(child) = self.ring_child {
            self.child_editor_body(ui, &mut card, config, bubble, child);
        } else {
            self.bubble_editor_body(ui, &mut card, config, bubble);
        }

        ui.end_card(card)
    }

    fn plugin_library_panel(&mut self, ui: &mut Ui, card: &mut Card, cat_idx: usize) {
        let query = RING_UI.with(|s| s.borrow().search_query.clone());
        let search_row = card.row(34.0);
        let clear_w = if query.is_empty() { 0.0 } else { 54.0 };
        let input_rect = RectF::new(
            search_row.left,
            search_row.top + 1.0,
            search_row.right - clear_w,
            search_row.bottom - 1.0,
        );
        if let Some(next_q) = ui.field(
            Id("ring-lib-search", 0),
            input_rect,
            &query,
            "Search 140+ actions, Windows settings, clipboard, widgets, scripts...",
        ) {
            RING_UI.with(|s| s.borrow_mut().search_query = next_q);
        }
        if !query.is_empty() {
            let clear_rect = RectF::new(
                search_row.right - 50.0,
                search_row.top + 1.0,
                search_row.right,
                search_row.bottom - 1.0,
            );
            if ui.button(clear_rect, "Clear", Style::Quiet) {
                RING_UI.with(|s| s.borrow_mut().search_query.clear());
            }
        }
        card.y += 4.0;

        let active_query = RING_UI.with(|s| s.borrow().search_query.clone());
        let items: Vec<UniversalCatalogItem> = if active_query.trim().is_empty() {
            let cats = universal_categories();
            let active_cat = cat_idx.min(cats.len().saturating_sub(1));
            let pills: Vec<_> = cats
                .iter()
                .enumerate()
                .map(|(i, (name, _))| (*name, i == active_cat))
                .collect();
            if let Some(chosen) = ui.pills(card, &pills) {
                RING_UI.with(|s| s.borrow_mut().category_idx = chosen);
            }
            card.y += 4.0;
            cats.into_iter()
                .nth(active_cat)
                .map(|(_, list)| list)
                .unwrap_or_default()
        } else {
            let found = search_catalog(&active_query);
            ui.note(
                card,
                &format!(
                    "{} matching actions (click to assign or drag onto a bubble)",
                    found.len()
                ),
            );
            found
        };

        if active_query.trim().is_empty() {
            let target_desc = if let Some(c) = self.ring_child {
                format!(
                    "Click any action to assign to sub-bubble {}, or drag onto a bubble.",
                    c + 1
                )
            } else {
                format!(
                    "Click to assign to Bubble {}, or drag onto any bubble. Use Customize for scripts & toggles.",
                    self.ring_slot + 1
                )
            };
            ui.note(card, &target_desc);
        }

        for (item_idx, entry) in items.iter().enumerate() {
            let row = card.row(36.0);
            let hit = RectF::new(row.left, row.top + 1.0, row.right, row.bottom - 1.0);
            let hovered = ui.hovered(hit);
            if let Some(drag) = ui.drag(Id("ring-plugin-drag", item_idx), hit) {
                RING_UI.with(|s| s.borrow_mut().active_drag_plugin = Some(item_idx));
                if drag.done {
                    RING_UI.with(|s| s.borrow_mut().active_drag_plugin = None);
                    let dropped_on = RING_UI.with(|s| {
                        s.borrow()
                            .bubble_rects
                            .iter()
                            .position(|r| r.contains(drag.x, drag.y))
                    });
                    let new_slice = universal_to_slice(entry);
                    if let Some(target_slot) = dropped_on {
                        let profile = self.ring_scope;
                        self.ring_slot = target_slot;
                        self.ring_child = None;
                        self.edit(move |c| {
                            if let Some(slot) = bubble_mut(c, profile, target_slot, None) {
                                *slot = new_slice;
                            }
                        });
                    } else if hit.contains(drag.x, drag.y) {
                        let child = self.ring_child;
                        self.edit_bubble(child, move |b| {
                            *b = new_slice;
                        });
                    }
                }
            }
            let fill = if hovered {
                COLOR_SURFACE_HOVER
            } else {
                COLOR_SURFACE_RAISED
            };
            ui.cv.fill_rounded_rect(hit, 8.0, fill);
            ui.cv.stroke_rounded_rect(hit, 8.0, 1.0, COLOR_BORDER);

            let glyph_box = RectF::xywh(hit.left + 8.0, hit.top + 4.0, 26.0, 26.0);
            let glyph = RING_ICONS
                .iter()
                .find(|(k, _)| *k == entry.icon)
                .map_or(icon::APPS, |(_, g)| *g);
            ui.icon(glyph_box, glyph, COLOR_ACCENT_TEXT);

            let name_box = RectF::new(hit.left + 38.0, hit.top, hit.right - 108.0, hit.bottom);
            ui.text(name_box, &entry.label, F::Body, COLOR_TEXT_PRIMARY, Left);

            let sub_box = RectF::new(hit.right - 106.0, hit.top, hit.right - 10.0, hit.bottom);
            let sub_col = if entry.dial.is_some() {
                COLOR_ACCENT_TEXT
            } else {
                COLOR_TEXT_TERTIARY
            };
            ui.text(sub_box, &entry.subtitle, F::Small, sub_col, Right);
        }
    }

    fn bubble_editor_body(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
    ) {
        let row = card.row(32.0);
        let folder = bubble.is_folder();
        match ui.segmented(row, &[("Action / Dial", !folder), ("Folder (up to 9)", folder)]) {
            Some(0) if folder => self.edit_bubble(None, |b| b.folder_children.clear()),
            Some(1) if !folder => {
                self.edit_bubble(None, |b| {
                    let mut first = b.clone();
                    first.folder_children.clear();
                    b.folder_children.push(first);
                    b.label = "Folder".to_owned();
                    b.subtitle = "1 items".to_owned();
                    b.dial = None;
                    b.icon = "folder".to_owned();
                });
            }
            _ => {}
        }
        card.y += 6.0;
        self.bubble_fields(ui, card, config, bubble, None);
        if folder {
            ui.note(card, "Opens a sub-ring with up to 9 sub-bubbles");
            for (i, child) in bubble.folder_children.iter().enumerate() {
                let label = bubble_label(config, child);
                let action = action_label(config, &child.action);
                if list_row(ui, card, &label, &action, false) {
                    self.ring_child = Some(i);
                }
            }
            if bubble.folder_children.len() < MAX_CHILDREN {
                let row = card.row(38.0);
                let add = RectF::xywh(row.left, row.top + 6.0, 140.0, 30.0);
                if ui.button(add, "+ Add Sub-Bubble", Style::Normal) {
                    self.ring_child = Some(bubble.folder_children.len());
                    self.edit_bubble(None, |b| {
                        b.folder_children.push(ActionsRingSlice {
                            label: "New Action".to_owned(),
                            action: RemapAction::Disabled,
                            ..Default::default()
                        });
                    });
                }
            }
        }
    }

    fn child_editor_body(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
        child: usize,
    ) {
        self.bubble_fields(ui, card, config, &bubble.folder_children[child], Some(child));
        let row = card.row(40.0);
        let back = RectF::xywh(row.left, row.top + 8.0, 130.0, 30.0);
        if ui.button(back, "Back to Folder", Style::Normal) {
            self.ring_child = None;
        }
        let remove = RectF::xywh(row.right - 110.0, back.top, 110.0, 30.0);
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
    }

    fn bubble_fields(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        config: &AppConfig,
        bubble: &ActionsRingSlice,
        child: Option<usize>,
    ) {
        let slot = self.ring_slot;
        let id = slot * 16 + child.map_or(0, |c| c + 1);
        let hint = short_title(config, &bubble.action);
        if let Some(name) = ui.field_row(card, Id("bubble-name", id), "Name", &bubble.label, &hint) {
            let name = name.trim().to_owned();
            self.edit_bubble(child, move |b| b.label = name);
        }
        if !bubble.is_folder() {
            let label = action_label(config, &bubble.action);
            let control = ui.label(card, "Action", "", (card.w * 0.62).min(240.0));
            if ui.button(control, &label, Style::Normal) {
                let target = Target::Bubble {
                    profile: self.ring_scope,
                    slot,
                    child,
                };
                self.picker = Some(Picker::new(target, &title_of(slot, child), &bubble.action));
                self.scroll = 0.0;
            }

            // Optional Live Scroll Dial or Custom Adjustment mode.
            let builtin_count = RingDialKind::all().len();
            let mut dial_names = vec!["None (Click action)".to_owned()];
            dial_names.extend(RingDialKind::all().iter().map(|d| d.label().to_owned()));
            dial_names.extend(
                config
                    .custom_adjustments
                    .iter()
                    .map(|adj| format!("Custom: {}", adj.name)),
            );
            let cur_dial = if let Some(d) = bubble.dial {
                RingDialKind::all()
                    .iter()
                    .position(|x| *x == d)
                    .map_or(0, |i| i + 1)
            } else if let Some(ref adj_id) = bubble.custom_adjustment_id {
                config
                    .custom_adjustments
                    .iter()
                    .position(|a| &a.id == adj_id)
                    .map_or(0, |i| 1 + builtin_count + i)
            } else {
                0
            };
            let dial_label = dial_names
                .get(cur_dial)
                .cloned()
                .unwrap_or_else(|| "None (Click action)".to_owned());
            let custom_ids: Vec<String> = config
                .custom_adjustments
                .iter()
                .map(|a| a.id.clone())
                .collect();
            let dial_box = ui.label(card, "Scroll Dial", "", (card.w * 0.62).min(240.0));
            if let Some(i) = ui.select(
                Id("bubble-dial", id),
                dial_box,
                &dial_label,
                Some(cur_dial),
                || dial_names,
            ) {
                if i == 0 {
                    self.edit_bubble(child, |b| {
                        b.dial = None;
                        b.custom_adjustment_id = None;
                    });
                } else if i <= builtin_count {
                    let next_dial = RingDialKind::all().get(i - 1).copied();
                    self.edit_bubble(child, move |b| {
                        b.dial = next_dial;
                        b.custom_adjustment_id = None;
                    });
                } else if let Some(adj_id) = custom_ids.get(i - 1 - builtin_count).cloned() {
                    self.edit_bubble(child, move |b| {
                        b.dial = None;
                        b.custom_adjustment_id = Some(adj_id);
                    });
                }
            }
        }

        // Accent color swatches.
        ui.note(card, "Bubble Accent");
        let swatch_row = card.row(28.0);
        for (idx, (_, opt_rgb)) in BUBBLE_ACCENTS.iter().enumerate() {
            let cx = swatch_row.left + 12.0 + idx as f32 * 28.0;
            let cy = swatch_row.top + 12.0;
            let hit = RectF::xywh(cx - 11.0, cy - 11.0, 22.0, 22.0);
            if ui.clicked(hit) {
                let rgb = *opt_rgb;
                self.edit_bubble(child, move |b| b.accent_rgb = rgb);
            }
            let col = opt_rgb.map_or(COLOR_ACCENT, |rgb| Rgba::from_rgb(rgb, 255));
            ui.cv.fill_circle(cx, cy, 9.0, col);
            if bubble.accent_rgb == *opt_rgb {
                ui.cv.stroke_circle(cx, cy, 11.0, 1.8, COLOR_TEXT_PRIMARY);
            }
        }

        // Icon grid.
        ui.note(card, "Icon");
        let cell = 31.0;
        let per_row = (card.w / cell).floor().max(1.0) as usize;
        let shown = slice_glyph(bubble);
        for icons in RING_ICONS.chunks(per_row) {
            let row = card.row(cell);
            for (i, (name, glyph)) in icons.iter().enumerate() {
                let area = RectF::xywh(row.left + i as f32 * cell, row.top, 28.0, 28.0);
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
        card.y += 8.0;
    }
}

fn title_of(slot: usize, child: Option<usize>) -> String {
    match child {
        None => format!("bubble {}", slot + 1),
        Some(child) => format!("bubble {} in folder {}", child + 1, slot + 1),
    }
}

pub fn bubble_label(config: &AppConfig, bubble: &ActionsRingSlice) -> String {
    if bubble.label.is_empty() {
        short_title(config, &bubble.action)
    } else {
        bubble.label.clone()
    }
}
