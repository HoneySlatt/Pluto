//! What the lists that open under a button have in common (`choices`, `picker`): where they open,
//! the field that searches them, their rows, of which only those in view are drawn, and the row that
//! the arrows came to while the field keeps the keyboard.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Pos2, Rect, Response, ScrollArea, Sense, Ui, UiBuilder, Vec2,
};

use super::{Line, give_back, paint_icon};
use crate::theme;
use crate::ui::widgets;

const WIDTH: f32 = 300.0;
pub(super) const ROW: f32 = 32.0;
/// The height of the field that searches it.
pub(super) const SEARCH: f32 = 41.0;
/// Between the rows and what is above and below them, together.
pub(super) const AROUND: f32 = 12.0;

pub(super) struct Popup {
    anchor: Rect,
    /// What opened it, which gets the keyboard back.
    back: Id,
    /// Its left edge is under that one's, instead of its right one.
    pub onwards: bool,
    pub query: String,
    /// The row that the arrows came to.
    pub cursor: usize,
    offset: f32,
}

impl Popup {
    pub(super) fn under(anchor: Rect, back: Id) -> Self {
        Self {
            anchor,
            back,
            onwards: false,
            query: String::new(),
            cursor: 0,
            offset: 0.0,
        }
    }

    /// Other rows are listed, `cursor` being the one it starts at.
    pub(super) fn turn(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.offset = 0.0;
    }

    /// Where it may be, and how wide it is there.
    pub(super) fn room(ui: &Ui) -> (Rect, f32) {
        let screen = ui.ctx().content_rect().shrink(4.0);
        (screen, WIDTH.min(screen.width()))
    }

    /// The arrows go `step` rows further among the `usable` ones of `count`, and around at the end;
    /// `height` is how much of them shows.
    pub(super) fn walk(
        &mut self,
        step: isize,
        count: usize,
        height: f32,
        usable: impl Fn(usize) -> bool,
    ) {
        if step == 0 || !(0..count).any(&usable) {
            return;
        }
        let mut at = self.cursor as isize;
        loop {
            at = (at + step).rem_euclid(count as isize);
            if usable(at as usize) {
                break;
            }
        }
        self.cursor = at as usize;
        let top = self.cursor as f32 * ROW;
        let lowest = (top + ROW - height).max(0.0);
        self.offset = self.offset.clamp(lowest, top);
    }

    /// Draws it under what opened it, or above when there is no room, `size` being all of it;
    /// `kind` tells it from another that the same button opens.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        kind: &str,
        size: Vec2,
        draw: impl FnOnce(&mut Self, &mut Ui, Rect),
    ) -> Response {
        let (screen, _) = Self::room(ui);
        let left = match self.onwards {
            true => self.anchor.left(),
            false => self.anchor.right() - size.x,
        };
        let mut at = Pos2::new(left, self.anchor.bottom() + 4.0);
        if at.y + size.y > screen.bottom() {
            at.y = (self.anchor.top() - 4.0 - size.y).max(screen.top());
        }
        at.x = at.x.min(screen.right() - size.x).max(screen.left());
        let area = egui::Area::new(self.back.with(kind))
            .order(egui::Order::Foreground)
            .fixed_pos(at.round());
        let area = area.show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::click() - Sense::FOCUSABLE);
            widgets::popup_surface(ui, rect);
            draw(self, ui, rect);
        });
        area.response
    }

    /// The field that searches it, `SEARCH` high, at the top of what is left of it in `rect`;
    /// whether its words changed, and the rows with them.
    pub(super) fn search(&mut self, ui: &mut Ui, rect: Rect, title: &str, hint: &str) -> bool {
        let field = Rect::from_min_size(
            rect.min + Vec2::new(12.0, 8.0),
            Vec2::new(rect.width() - 24.0, 33.0),
        );
        let before = self.query.clone();
        let response = widgets::combobox_search(ui, field, &mut self.query, hint);
        widgets::name_field(&response, title);
        let changed = self.query != before;
        if changed {
            self.turn(0);
        }
        changed
    }

    /// The rows in view, which `row` draws one by one and says whether it was clicked; the one that
    /// was.
    pub(super) fn rows(
        &mut self,
        ui: &mut Ui,
        place: Rect,
        count: usize,
        mut row: impl FnMut(&mut Ui, Rect, usize) -> bool,
    ) -> Option<usize> {
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt("rows"));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let mut clicked = None;
        let drawn = ScrollArea::vertical()
            .auto_shrink([false, false])
            .vertical_scroll_offset(self.offset)
            .show_rows(&mut child, ROW, count, |ui, range| {
                for index in range {
                    let size = Vec2::new(place.width(), ROW);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    if row(ui, rect, index) {
                        clicked = Some(index);
                    }
                }
            });
        self.offset = drawn.state.offset.y;
        if let Some(clicked) = clicked {
            self.cursor = clicked;
        }
        clicked
    }

    /// Whether a press was made elsewhere than on it and on what opened it.
    pub(super) fn left(&self, ui: &Ui, area: &Response) -> bool {
        widgets::pressed_outside(ui, area, self.anchor)
    }

    /// Gives the keyboard back to what opened it.
    pub(super) fn release(&self, ui: &Ui) {
        give_back(ui, self.back);
    }
}

/// What shows that a row is at the pointer, or that the arrows are at it.
pub(super) fn lit(ui: &Ui, rect: Rect) {
    let round = CornerRadius::same(6);
    ui.painter().rect_filled(rect, round, theme::accent());
}

/// The mark of a row that is chosen, whose room the others keep.
pub(super) fn mark(ui: &Ui, line: &mut Line, on: bool, color: Color32) {
    if let Some(place) = line.take(14.0, 14.0, 8.0)
        && on
    {
        paint_icon(ui, "check", place, color);
    }
}

/// The color of a label, or a muted one for a label without.
pub(super) fn dot(ui: &Ui, line: &mut Line, color: Option<[u8; 3]>) {
    if let Some(place) = line.take(10.0, 10.0, 8.0) {
        let own = color.map(|[r, g, b]| Color32::from_rgb(r, g, b));
        let own = own.unwrap_or(theme::muted_foreground());
        ui.painter().circle_filled(place.center(), 5.0, own);
    }
}
