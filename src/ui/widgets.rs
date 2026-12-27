//! Immediate-mode widgets on top of [`SoftwareCanvas`].
//!
//! Every frame runs the same code twice as needed: once muted to act on a click, key or release,
//! and once to draw. A widget reports input only inside the current clip, so controls that are
//! scrolled out of view cannot be hit.

use crate::ui::canvas::{FontHandle, SoftwareCanvas, TextAlign};
use crate::ui::theme::*;
use TextAlign::{Center, Left, Right};

/// Identifies a widget between frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Id(pub &'static str, pub usize);

/// Glyphs of the icon font that ships with Windows 10 and 11.
pub mod icon {
    pub const APPS: &str = "\u{E71D}";
    pub const BACK: &str = "\u{E72B}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CHEVRON: &str = "\u{E70D}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const COLOR: &str = "\u{E790}";
    pub const DELETE: &str = "\u{E74D}";
    pub const DOWN: &str = "\u{E74B}";
    pub const FOLDER: &str = "\u{F12B}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const LIGHTNING: &str = "\u{E945}";
    pub const MOUSE: &str = "\u{E962}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const RING: &str = "\u{EA3A}";
    pub const SAVE: &str = "\u{E74E}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const SPEED: &str = "\u{EC4A}";
    pub const UP: &str = "\u{E74A}";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F {
    Brand,
    Title,
    Heading,
    Body,
    Small,
    Mono,
    Big,
    Icon,
    IconLarge,
}

const FONTS: [(&str, f32, i32); 9] = [
    ("Segoe UI", 14.5, 700),
    ("Segoe UI", 20.0, 600),
    ("Segoe UI", 14.0, 600),
    ("Segoe UI", 13.0, 400),
    ("Segoe UI", 12.0, 400),
    ("Consolas", 11.5, 400),
    ("Segoe UI", 30.0, 600),
    ("Segoe MDL2 Assets", 13.0, 400),
    ("Segoe MDL2 Assets", 18.0, 400),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Normal,
    Primary,
    Danger,
    /// No background until the pointer is over it.
    Quiet,
}

/// What happened since the last frame. All of it is used up by a single frame.
#[derive(Debug, Default)]
pub struct Input {
    pub click: Option<(f32, f32)>,
    /// The mouse button came up at the end of a drag.
    pub released: bool,
    pub typed: Option<(Id, String)>,
    pub picked: Option<(Id, usize)>,
}

pub struct EditRequest {
    pub id: Id,
    pub rect: RectF,
    pub text: String,
    /// Shows dots instead of the text.
    pub secret: bool,
}

struct Menu {
    id: Id,
    anchor: RectF,
    items: Vec<String>,
    current: Option<usize>,
    scroll: usize,
}

const MENU_ROW: f32 = 28.0;
const MENU_ROWS: usize = 12;

pub struct Drag {
    pub x: f32,
    pub y: f32,
    /// Horizontal distance from where the button was pressed.
    pub dx: f32,
    pub done: bool,
}

/// Column of rows on a rounded surface. `y` is where the next row goes.
pub struct Card {
    id: Id,
    top: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

impl Card {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// Takes the next `height` pixels.
    pub fn row(&mut self, height: f32) -> RectF {
        let row = RectF::xywh(self.x, self.y, self.w, height);
        self.y += height;
        row
    }
}

pub struct Ui {
    pub cv: SoftwareCanvas,
    fonts: Vec<FontHandle>,
    pub mouse: (f32, f32),
    pub input: Input,
    pub glow: bool,
    pub enabled: bool,
    clip: RectF,
    hot: Vec<RectF>,
    dragging: Option<Id>,
    drag_x: f32,
    heights: Vec<(Id, f32)>,
    resized: bool,
    menu: Option<Menu>,
    pub edit: Option<EditRequest>,
    pub editing: Option<Id>,
    /// Button that asks for a second click, and the one that asked before this click.
    confirm: Option<Id>,
    confirming: Option<Id>,
}

const PAD: f32 = 18.0;
pub const GAP: f32 = 12.0;

impl Ui {
    pub fn new(cv: SoftwareCanvas) -> Self {
        let mut ui = Self {
            cv,
            fonts: Vec::new(),
            mouse: (-999.0, -999.0),
            input: Input::default(),
            glow: false,
            enabled: true,
            clip: RectF::default(),
            hot: Vec::new(),
            dragging: None,
            drag_x: 0.0,
            heights: Vec::new(),
            resized: false,
            menu: None,
            edit: None,
            editing: None,
            confirm: None,
            confirming: None,
        };
        ui.load_fonts();
        ui
    }

    pub fn load_fonts(&mut self) {
        let scale = self.cv.scale;
        self.fonts = FONTS
            .iter()
            .map(|&(family, size, weight)| FontHandle::new(family, size, weight, scale))
            .collect();
    }

    pub fn window(&self) -> RectF {
        RectF::new(
            0.0,
            0.0,
            self.cv.width_px as f32 / self.cv.scale,
            self.cv.height_px as f32 / self.cv.scale,
        )
    }

    /// Prepares a frame. Afterwards the clip covers the whole window.
    pub fn begin(&mut self) {
        self.hot.clear();
        self.resized = false;
        self.enabled = self.menu.is_none();
        self.clip = self.window();
        self.cv.reset_clip();
        if self.input.click.is_some() {
            self.confirming = self.confirm.take();
        }
    }

    /// Draws an open menu and drops input that no widget used. Returns whether the frame has to
    /// run again because a card changed its height.
    pub fn finish(&mut self) -> bool {
        self.set_clip(self.window());
        self.enabled = true;
        let picked = self.menu_frame();
        self.input = Input {
            picked,
            ..Input::default()
        };
        self.confirming = None;
        self.resized
    }

    /// Whether another muted frame is needed to deliver a menu choice.
    pub fn has_pick(&self) -> bool {
        self.input.picked.is_some()
    }

    pub fn set_clip(&mut self, rect: RectF) {
        self.clip = rect.intersect(&self.window());
        self.cv.set_clip(self.clip);
    }

    pub fn dragging(&self) -> bool {
        self.dragging.is_some()
    }
    pub fn end_drag(&mut self) {
        self.dragging = None;
    }
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }
    pub fn close_menu(&mut self) {
        self.menu = None;
    }
    /// Scrolls an open menu and reports whether there was one.
    pub fn scroll_menu(&mut self, rows: i32) -> bool {
        let Some(menu) = &mut self.menu else {
            return false;
        };
        let max = menu.items.len().saturating_sub(MENU_ROWS);
        menu.scroll = menu.scroll.saturating_add_signed(rows as isize).min(max);
        true
    }

    /// The interactive area under a point, topmost first.
    pub fn hot_at(&self, x: f32, y: f32) -> Option<RectF> {
        self.hot.iter().rev().find(|r| r.contains(x, y)).copied()
    }

    #[cfg(test)]
    pub fn hot_areas(&self) -> Vec<RectF> {
        self.hot.clone()
    }

    // --- Input ---------------------------------------------------------------------------

    pub fn hovered(&self, rect: RectF) -> bool {
        let (x, y) = self.mouse;
        self.enabled && self.clip.contains(x, y) && rect.contains(x, y)
    }

    fn register(&mut self, rect: RectF) -> bool {
        let visible = rect.intersect(&self.clip);
        if self.enabled && visible.width() > 0.0 && visible.height() > 0.0 {
            self.hot.push(visible);
        }
        self.hovered(rect)
    }

    pub fn clicked(&mut self, rect: RectF) -> bool {
        self.register(rect);
        let hit = self.enabled
            && self
                .input
                .click
                .is_some_and(|(x, y)| self.clip.contains(x, y) && rect.contains(x, y));
        if hit {
            self.input.click = None;
        }
        hit
    }

    /// Follows the pointer from a press inside `grab` until the button is released.
    pub fn drag(&mut self, id: Id, grab: RectF) -> Option<Drag> {
        if self.clicked(grab) {
            self.dragging = Some(id);
            self.drag_x = self.mouse.0;
        }
        (self.dragging == Some(id)).then_some(Drag {
            x: self.mouse.0,
            y: self.mouse.1,
            dx: self.mouse.0 - self.drag_x,
            done: self.input.released,
        })
    }

    // --- Text ----------------------------------------------------------------------------

    pub fn text(&mut self, rect: RectF, text: &str, font: F, color: Rgba, align: TextAlign) {
        let font = &self.fonts[font as usize];
        self.cv.draw_text(text, font, rect, color, align);
    }

    pub fn text_width(&self, text: &str, font: F) -> f32 {
        self.cv.text_width(text, &self.fonts[font as usize])
    }

    pub fn paragraph(&mut self, x: f32, y: f32, w: f32, text: &str, color: Rgba) -> f32 {
        let font = &self.fonts[F::Small as usize];
        let area = RectF::xywh(x, y, w, 10.0);
        self.cv.draw_paragraph(text, font, area, color)
    }

    pub fn icon(&mut self, rect: RectF, glyph: &str, color: Rgba) {
        self.text(rect, glyph, F::Icon, color, Center);
    }

    // --- Buttons -------------------------------------------------------------------------

    pub fn button(&mut self, rect: RectF, label: &str, style: Style) -> bool {
        let clicked = self.clicked(rect);
        self.button_face(rect, label, F::Small, style);
        clicked
    }

    pub fn icon_button(&mut self, rect: RectF, glyph: &str, style: Style) -> bool {
        let clicked = self.clicked(rect);
        self.button_face(rect, glyph, F::Icon, style);
        clicked
    }

    pub fn pill(&mut self, rect: RectF, label: &str, active: bool) -> bool {
        let style = if active {
            Style::Primary
        } else {
            Style::Normal
        };
        self.button(rect, label, style)
    }

    fn button_face(&mut self, rect: RectF, label: &str, font: F, style: Style) {
        let hovered = self.hovered(rect);
        let radius = (rect.height() * 0.5).min(10.0);
        let (fill, text) = match (style, hovered) {
            (Style::Primary, false) => (COLOR_ACCENT, COLOR_TEXT_PRIMARY),
            (Style::Primary, true) => (COLOR_ACCENT_HOVER, COLOR_TEXT_PRIMARY),
            (Style::Danger, false) => (COLOR_SURFACE_RAISED, COLOR_ERROR),
            (Style::Danger, true) => (COLOR_ERROR.with_alpha(50), COLOR_ERROR),
            (Style::Quiet, false) => (COLOR_BG.with_alpha(0), COLOR_TEXT_SECONDARY),
            (_, true) => (COLOR_SURFACE_HOVER, COLOR_TEXT_PRIMARY),
            (Style::Normal, false) => (COLOR_SURFACE_RAISED, COLOR_TEXT_SECONDARY),
        };
        self.cv.fill_rounded_rect(rect, radius, fill);
        if matches!(style, Style::Normal | Style::Danger) {
            self.cv
                .stroke_rounded_rect(rect, radius, 1.0, COLOR_BORDER);
        }
        self.text(rect.inset(6.0, 0.0), label, font, text, Center);
    }

    /// Button for actions that cannot be undone. The first click only asks for a second one.
    pub fn confirm_button(&mut self, id: Id, rect: RectF, label: &str) -> bool {
        let armed = self.confirm == Some(id) || self.confirming == Some(id);
        let label = if armed { "Click to confirm" } else { label };
        if !self.button(rect, label, Style::Danger) {
            return false;
        }
        if self.confirming == Some(id) {
            return true;
        }
        self.confirm = Some(id);
        false
    }

    /// Row of equally wide options. Returns the option that was clicked.
    pub fn segmented(&mut self, rect: RectF, options: &[(&str, bool)]) -> Option<usize> {
        self.cv.fill_rounded_rect(rect, 10.0, COLOR_BG);
        self.cv.stroke_rounded_rect(rect, 10.0, 1.0, COLOR_BORDER);
        let w = (rect.width() - 6.0) / options.len() as f32;
        let mut chosen = None;
        for (i, &(label, active)) in options.iter().enumerate() {
            let cell = RectF::xywh(
                rect.left + 3.0 + w * i as f32,
                rect.top + 3.0,
                w,
                rect.height() - 6.0,
            );
            let style = if active { Style::Primary } else { Style::Quiet };
            if self.button(cell, label, style) {
                chosen = Some(i);
            }
        }
        chosen
    }

    pub fn switch(&mut self, right: f32, cy: f32, on: bool) {
        let rect = RectF::xywh(right - 40.0, cy - 11.0, 40.0, 22.0);
        if on {
            self.cv.fill_rounded_rect(rect, 11.0, COLOR_ACCENT);
        } else {
            self.cv.fill_rounded_rect(rect, 11.0, COLOR_SURFACE_RAISED);
            self.cv.stroke_rounded_rect(rect, 11.0, 1.0, COLOR_BORDER);
        }
        let x = if on {
            rect.right - 11.0
        } else {
            rect.left + 11.0
        };
        self.cv.fill_circle(x, cy, 7.5, COLOR_TEXT_PRIMARY);
    }

    // --- Values --------------------------------------------------------------------------

    /// Returns the value to show, and whether it is final.
    pub fn slider(&mut self, id: Id, rect: RectF, value: f32, min: f32, max: f32) -> (f32, bool) {
        let mut shown = value;
        let mut done = false;
        let drag = self.drag(id, rect.inset(-8.0, 0.0));
        if let Some(d) = &drag {
            shown = min + ((d.x - rect.left) / rect.width()).clamp(0.0, 1.0) * (max - min);
            done = d.done;
        }
        let (_, cy) = rect.center();
        let t = ((shown - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
        let x = rect.left + t * rect.width();
        let bar = RectF::new(rect.left, cy - 3.0, rect.right, cy + 3.0);
        self.cv.fill_rounded_rect(bar, 3.0, COLOR_SURFACE_HOVER);
        let filled = RectF { right: x, ..bar };
        self.cv.fill_rounded_rect(filled, 3.0, COLOR_ACCENT);
        if drag.is_some() || self.hovered(rect.inset(-8.0, 0.0)) {
            self.cv.fill_circle(x, cy, 13.0, COLOR_ACCENT_RING);
        }
        self.cv.fill_circle(x, cy, 7.5, COLOR_TEXT_PRIMARY);
        (shown, done)
    }

    /// Text box. Returns the new text once the user confirms or leaves it.
    pub fn field(&mut self, id: Id, rect: RectF, value: &str, hint: &str) -> Option<String> {
        self.text_box(id, rect, value, hint, false)
    }

    /// [`Self::field`] for passwords and keys. Only dots are shown.
    pub fn secret_field(
        &mut self,
        id: Id,
        rect: RectF,
        value: &str,
        hint: &str,
    ) -> Option<String> {
        self.text_box(id, rect, value, hint, true)
    }

    fn text_box(
        &mut self,
        id: Id,
        rect: RectF,
        value: &str,
        hint: &str,
        secret: bool,
    ) -> Option<String> {
        if self.clicked(rect) {
            self.edit = Some(EditRequest {
                id,
                rect: rect.inset(9.0, 5.0),
                text: value.to_owned(),
                secret,
            });
        }
        let focused = self.editing == Some(id);
        let border = if focused || self.hovered(rect) {
            COLOR_ACCENT
        } else {
            COLOR_BORDER
        };
        self.cv.fill_rounded_rect(rect, 8.0, COLOR_BG);
        self.cv.stroke_rounded_rect(rect, 8.0, 1.0, border);
        if !focused {
            let dots = "\u{2022}".repeat(value.chars().count().min(24));
            let (text, color) = match (value.is_empty(), secret) {
                (true, _) => (hint, COLOR_TEXT_TERTIARY),
                (false, true) => (&*dots, COLOR_TEXT_PRIMARY),
                (false, false) => (value, COLOR_TEXT_PRIMARY),
            };
            self.text(rect.inset(9.0, 0.0), text, F::Body, color, Left);
        }
        let typed = self.input.typed.take_if(|(target, _)| *target == id)?.1;
        (typed != value).then_some(typed)
    }

    /// Button that opens a menu. Returns the index of the chosen item.
    pub fn select(
        &mut self,
        id: Id,
        rect: RectF,
        label: &str,
        current: Option<usize>,
        items: impl FnOnce() -> Vec<String>,
    ) -> Option<usize> {
        if self.clicked(rect) {
            self.open_menu(id, rect, current, items());
        }
        let hovered = self.hovered(rect);
        let fill = if hovered {
            COLOR_SURFACE_HOVER
        } else {
            COLOR_SURFACE_RAISED
        };
        self.cv.fill_rounded_rect(rect, 9.0, fill);
        self.cv.stroke_rounded_rect(rect, 9.0, 1.0, COLOR_BORDER);
        let text = RectF::new(
            rect.left + 10.0,
            rect.top,
            rect.right - 24.0,
            rect.bottom,
        );
        self.text(text, label, F::Small, COLOR_TEXT_PRIMARY, Left);
        let arrow = RectF {
            left: rect.right - 26.0,
            ..rect
        };
        self.icon(arrow, icon::CHEVRON, COLOR_TEXT_TERTIARY);
        self.picked(id)
    }

    pub fn open_menu(
        &mut self,
        id: Id,
        anchor: RectF,
        current: Option<usize>,
        items: Vec<String>,
    ) {
        let last = items.len().saturating_sub(MENU_ROWS);
        self.menu = (!items.is_empty()).then_some(Menu {
            id,
            anchor,
            items,
            current,
            scroll: current.unwrap_or(0).saturating_sub(MENU_ROWS / 2).min(last),
        });
    }

    pub fn picked(&mut self, id: Id) -> Option<usize> {
        let picked = self.input.picked.take_if(|(target, _)| *target == id);
        picked.map(|(_, index)| index)
    }

    fn menu_frame(&mut self) -> Option<(Id, usize)> {
        let menu = self.menu.take()?;
        let window = self.window();
        let rows = menu.items.len().min(MENU_ROWS);
        let h = rows as f32 * MENU_ROW + 12.0;
        let widest = menu
            .items
            .iter()
            .map(|item| self.text_width(item, F::Small))
            .fold(0.0, f32::max);
        let w = (widest + 44.0).clamp(menu.anchor.width().min(340.0), 340.0);
        let x = menu.anchor.left.min(window.right - w - 8.0).max(8.0);
        let below = menu.anchor.bottom + 4.0;
        let y = if below + h <= window.bottom - 8.0 {
            below
        } else {
            (menu.anchor.top - 4.0 - h).max(8.0)
        };
        let area = RectF::xywh(x, y, w, h);
        self.cv.fill_rounded_rect(area, 11.0, COLOR_SURFACE_RAISED);
        self.cv
            .stroke_rounded_rect(area, 11.0, 1.0, Rgba::hex(0x343842));
        let mut chosen = None;
        for (line, index) in (menu.scroll..menu.scroll + rows).enumerate() {
            let row = RectF::xywh(x + 6.0, y + 6.0 + line as f32 * MENU_ROW, w - 12.0, MENU_ROW);
            if self.clicked(row) {
                chosen = Some((menu.id, index));
            }
            if self.hovered(row) {
                self.cv.fill_rounded_rect(row, 7.0, COLOR_ACCENT);
            }
            if menu.current == Some(index) {
                let mark = RectF::xywh(row.left + 2.0, row.top, 18.0, MENU_ROW);
                self.icon(mark, icon::CHECK, COLOR_TEXT_PRIMARY);
            }
            let text = RectF {
                left: row.left + 22.0,
                right: row.right - 6.0,
                ..row
            };
            self.text(text, &menu.items[index], F::Small, COLOR_TEXT_PRIMARY, Left);
        }
        if menu.items.len() > rows {
            let track = h - 12.0;
            let thumb = track * rows as f32 / menu.items.len() as f32;
            let top = y + 6.0 + track * menu.scroll as f32 / menu.items.len() as f32;
            let bar = RectF::xywh(area.right - 5.0, top, 2.5, thumb);
            self.cv.fill_rounded_rect(bar, 1.0, COLOR_TEXT_TERTIARY);
        }
        // Any other click closes the menu.
        if chosen.is_none() && self.input.click.is_none() {
            self.menu = Some(menu);
        }
        chosen
    }

    // --- Cards ---------------------------------------------------------------------------

    /// Starts a card. Its height comes from the previous frame, see [`Self::end_card`].
    pub fn card(&mut self, id: Id, x: f32, y: f32, w: f32, title: &str) -> Card {
        let known = self.heights.iter().find(|(i, _)| *i == id);
        let h = known.map_or(0.0, |(_, h)| *h);
        let cursor = (self.glow && self.enabled).then_some(self.mouse);
        self.cv.draw_glow_card(
            RectF::xywh(x, y, w, h),
            CARD_RADIUS,
            COLOR_SURFACE,
            COLOR_BORDER,
            cursor,
        );
        let mut card = Card {
            id,
            top: y,
            x: x + PAD,
            y: y + 14.0,
            w: w - 2.0 * PAD,
        };
        if !title.is_empty() {
            let row = card.row(22.0);
            self.text(row, title, F::Heading, COLOR_TEXT_PRIMARY, Left);
            card.y += 6.0;
        }
        card
    }

    /// Returns where the next card goes.
    pub fn end_card(&mut self, card: Card) -> f32 {
        let h = card.y + 14.0 - card.top;
        match self.heights.iter_mut().find(|(i, _)| *i == card.id) {
            Some((_, old)) => {
                self.resized |= (*old - h).abs() > 0.5;
                *old = h;
            }
            None => {
                self.heights.push((card.id, h));
                self.resized = true;
            }
        }
        if !self.enabled && self.menu.is_none() {
            let area = RectF::xywh(card.x - PAD, card.top, card.w + 2.0 * PAD, h);
            self.cv
                .fill_rounded_rect(area, CARD_RADIUS, COLOR_BG.with_alpha(130));
        }
        card.top + h + GAP
    }

    pub fn note(&mut self, card: &mut Card, text: &str) {
        self.note_colored(card, text, COLOR_TEXT_TERTIARY);
    }

    pub fn note_colored(&mut self, card: &mut Card, text: &str, color: Rgba) {
        card.y += self.paragraph(card.x, card.y, card.w, text, color) + 6.0;
    }

    /// Label on the left of a row; the returned rectangle is what remains on the right.
    pub fn label(&mut self, card: &mut Card, title: &str, sub: &str, control_w: f32) -> RectF {
        let row = card.row(if sub.is_empty() { 36.0 } else { 46.0 });
        let text = RectF {
            right: row.right - control_w - 12.0,
            ..row
        };
        if sub.is_empty() {
            self.text(text, title, F::Body, COLOR_TEXT_PRIMARY, Left);
        } else {
            let (top, bottom) = (RectF::xywh(text.left, text.top + 3.0, text.width(), 21.0), {
                RectF::xywh(text.left, text.top + 23.0, text.width(), 18.0)
            });
            self.text(top, title, F::Body, COLOR_TEXT_PRIMARY, Left);
            self.text(bottom, sub, F::Small, COLOR_TEXT_TERTIARY, Left);
        }
        let (_, cy) = row.center();
        RectF::new(row.right - control_w, cy - 14.0, row.right, cy + 14.0)
    }

    pub fn toggle(&mut self, card: &mut Card, title: &str, sub: &str, on: bool) -> bool {
        let top = card.y;
        let control = self.label(card, title, sub, 40.0);
        let row = RectF::new(card.x, top, card.right(), card.y);
        self.switch(control.right, control.center().1, on);
        self.clicked(row)
    }

    pub fn slider_row(
        &mut self,
        card: &mut Card,
        id: Id,
        title: &str,
        value: f32,
        (min, max): (f32, f32),
        show: impl Fn(f32) -> String,
    ) -> Option<f32> {
        let control = self.label(card, title, "", card.w * 0.62);
        let track = RectF {
            right: control.right - 62.0,
            ..control
        };
        let (shown, done) = self.slider(id, track, value, min, max);
        let number = RectF {
            left: track.right + 8.0,
            ..control
        };
        self.text(number, &show(shown), F::Mono, COLOR_ACCENT_TEXT, Right);
        done.then_some(shown)
    }

    pub fn select_row(
        &mut self,
        card: &mut Card,
        id: Id,
        (title, sub): (&str, &str),
        label: &str,
        current: Option<usize>,
        items: impl FnOnce() -> Vec<String>,
    ) -> Option<usize> {
        let control = self.label(card, title, sub, 200.0);
        self.select(id, control, label, current, items)
    }

    pub fn field_row(
        &mut self,
        card: &mut Card,
        id: Id,
        title: &str,
        value: &str,
        hint: &str,
    ) -> Option<String> {
        let width = (card.w * 0.62).min(300.0);
        let control = self.label(card, title, "", width);
        self.field(id, control, value, hint)
    }

    /// Options side by side, wrapping onto more lines when they run out of room.
    pub fn pills(&mut self, card: &mut Card, options: &[(&str, bool)]) -> Option<usize> {
        let mut x = card.x;
        let mut chosen = None;
        for (i, &(label, active)) in options.iter().enumerate() {
            let w = (self.text_width(label, F::Small) + 24.0).max(48.0);
            if x + w > card.right() + 0.5 && x > card.x {
                x = card.x;
                card.y += 34.0;
            }
            if self.pill(RectF::xywh(x, card.y, w, 28.0), label, active) {
                chosen = Some(i);
            }
            x += w + 6.0;
        }
        card.y += 36.0;
        chosen
    }
}
