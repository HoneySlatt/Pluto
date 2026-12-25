//! The comments of a page: each in its frame, a long one cut until it is asked whole, and the list
//! they are in, of which only what is in view is laid out.

use std::collections::HashMap;

use eframe::egui::{
    self, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2, epaint::RectShape,
};
use pluto_core::forge::Comment;

use super::parts::{ghost_button, ghost_width};
use super::{Line, Reader, SMALL, badge, badge_width, link};
use crate::theme::{self, Weight, font};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// How much of a comment shows before it is asked whole, and what is not worth cutting.
const CUT: f32 = 240.0;
const SLACK: f32 = 48.0;
/// How many conversations show at first, and are added at a time.
const PAGE: usize = 10;
/// Between a frame and its text.
const PAD: f32 = 12.0;

/// What was opened or folded by hand on a page, by its name.
#[derive(Default)]
pub(crate) struct Folds(HashMap<String, bool>);

impl Folds {
    pub(crate) fn open(&self, name: &str, at_first: bool) -> bool {
        self.0.get(name).copied().unwrap_or(at_first)
    }

    pub(crate) fn set(&mut self, name: &str, open: bool) {
        self.0.insert(name.to_owned(), open);
    }
}

/// A comment, and what is told of it besides.
pub(crate) struct Card<'a> {
    pub comment: &'a Comment,
    /// What a review said, or that it is over.
    pub badges: &'a [(String, Color32)],
}

impl Reader<'_> {
    /// Who wrote a comment and when, on one line of `rect`.
    pub(crate) fn heading(&mut self, ui: &mut Ui, rect: Rect, id: Id, card: &Card<'_>) {
        let comment = card.comment;
        let mut line = Line::new(rect);
        let time = super::ago(&comment.created_at, self.now);
        let small = font(12.0, Weight::Regular);
        let medium = font(12.0, Weight::Medium);
        let edited = if comment.edited { " · edited" } else { "" };
        let text = format!("{time}{edited}");
        // Who and when come first: a badge has what they leave.
        let login = comment.author.as_ref().map_or("ghost", |who| &who.login);
        let said = widgets::text_width(ui, login, medium.clone()).min(rect.width() / 2.0)
            + widgets::text_width(ui, &text, small.clone());
        for (index, (word, color)) in card.badges.iter().enumerate() {
            let room = (line.right - line.x - said - 40.0).max(48.0);
            let width = badge_width(ui, word).min(room);
            if let Some(rect) = line.take_right(width, SMALL, if index == 0 { 8.0 } else { 4.0 }) {
                badge(ui, rect, word, *color);
            }
        }
        let name = (medium, theme::foreground());
        self.person(ui, &mut line, id, comment.author.as_ref(), name);
        if time.is_empty() {
            return;
        }
        let whole = widgets::text_width(ui, &text, small.clone()).ceil();
        let Some(place) = line.take(whole, SMALL, 0.0) else {
            return;
        };
        let exact = widgets::timestamp_tooltip(&comment.created_at);
        let mut color = theme::muted_foreground();
        match &comment.url {
            Some(url) => {
                let response = ui.interact(place, id.with("when"), Sense::click());
                if response.hovered() {
                    color = theme::foreground();
                }
                let forge = pluto_core::forge::Terms::of(&self.origin.provider).forge_name();
                let name = format!("{exact} · Open comment on {forge}");
                if link(ui, response, &name, &name) {
                    self.wish(url);
                }
            }
            None => {
                let response = ui.interact(place, id.with("when"), Sense::hover());
                response.on_hover_text(exact);
            }
        }
        widgets::text_in(ui, place, &text, small, color);
    }

    /// The text of a comment, cut when it is long, and its reactions.
    pub(crate) fn said(
        &mut self,
        ui: &mut Ui,
        id: Id,
        comment: &Comment,
        width: f32,
        folds: &mut Folds,
    ) {
        if let Some(body) = &comment.body {
            let name = format!("comment\0{}", comment.id);
            let open = folds.open(&name, false);
            let cut = clipped(ui, id.with("cut"), width, open, |ui| {
                self.body(ui, id.with("body"), body, width);
            });
            let label = match (open, cut) {
                (false, Shown::Start) => Some("Show full comment"),
                (_, Shown::Whole) => None,
                (true, Shown::Start) => Some("Show less"),
                (_, Shown::Wanted) => {
                    folds.set(&name, true);
                    None
                }
            };
            if let Some(label) = label {
                ui.add_space(4.0);
                let icon = if open { "chevron-up" } else { "chevron-down" };
                let size = Vec2::new(ghost_width(ui, label), 24.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let salt = format!("whole {}", comment.id);
                if ghost_button(ui, rect, &salt, icon, label) {
                    folds.set(&name, !open);
                }
            }
        }
        if !comment.reactions.is_empty() || self.reacts.is_some() {
            ui.add_space(8.0);
            let left = ui.cursor().left();
            // GitCafe takes none on a review.
            let refused = self.origin.provider == "gitcafe" && comment.review.is_some();
            let reacts = self.reacts;
            self.reacts = reacts.filter(|_| !refused);
            self.reactions(ui, left, width, Some(&comment.id), &comment.reactions);
            self.reacts = reacts;
        }
    }

    /// A comment in its frame.
    pub(crate) fn card(
        &mut self,
        ui: &mut Ui,
        id: Id,
        card: &Card<'_>,
        width: f32,
        folds: &mut Folds,
    ) {
        framed(ui, width, |ui, inner| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(inner, 36.0), Sense::hover());
            self.heading(ui, rect, id, card);
            let comment = card.comment;
            if comment.body.is_some() || !comment.reactions.is_empty() || self.reacts.is_some() {
                self.said(ui, id, comment, inner, folds);
                ui.add_space(PAD);
            }
        });
    }
}

/// How high a comment in its frame may be, while it was never drawn.
pub(crate) fn guess(comment: &Comment) -> f32 {
    let body = comment.body.as_ref().map_or(0, |body| body.text().len());
    let lines = (body / 80 + 1).min(12) as f32;
    let text = if body == 0 { 0.0 } else { lines * 22.0 + PAD };
    36.0 + text.min(CUT + 28.0 + PAD)
        + if comment.reactions.is_empty() {
            0.0
        } else {
            32.0
        }
}

/// A frame around what `draw` places, whose room it is given.
pub(crate) fn framed(ui: &mut Ui, width: f32, draw: impl FnOnce(&mut Ui, f32)) {
    let min = ui.cursor().min;
    let back = ui.painter().add(Shape::Noop);
    let inner = Rect::from_min_size(
        min + Vec2::new(PAD, 0.0),
        Vec2::new(width - 2.0 * PAD, f32::INFINITY),
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    draw(&mut child, inner.width());
    let height = child.cursor().top() - min.y;
    let rect = Rect::from_min_size(min, Vec2::new(width, height));
    let frame = RectShape::new(
        rect,
        CornerRadius::same(8),
        theme::alpha(theme::card(), 0.6),
        Stroke::new(1.0, theme::alpha(theme::border(), 0.9)),
        StrokeKind::Inside,
    );
    ui.painter().set(back, frame);
    ui.advance_cursor_after_rect(rect);
}

/// What came of drawing something in the room of a cut one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// It is short.
    Whole,
    /// There is more of it than a cut one shows.
    Start,
    /// The keyboard went to a part that does not show.
    Wanted,
}

/// Draws `draw` in the column at the cursor, all of it when it is `open` or short, else its start.
pub(crate) fn clipped(
    ui: &mut Ui,
    id: Id,
    width: f32,
    open: bool,
    draw: impl FnOnce(&mut Ui),
) -> Shown {
    let min = ui.cursor().min;
    let known: Option<f32> = ui.data(|data| data.get_temp(id));
    let short = |height: f32| height <= CUT + SLACK;
    let whole = open || known.is_some_and(short);
    let column = Rect::from_min_size(min, Vec2::new(width, f32::INFINITY));
    let mut child = ui.new_child(UiBuilder::new().max_rect(column));
    if !whole {
        // What sticks out at the sides, such as a ring of the keyboard, may show.
        let view = Rect::from_min_size(min, Vec2::new(width, CUT)).expand2(Vec2::new(3.0, 0.0));
        child.shrink_clip_rect(view);
    }
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let before = in_view::count_drawn(&ctx, layer);
    draw(&mut child);
    let height = child.cursor().top() - min.y;
    if known != Some(height) {
        ui.data_mut(|data| data.insert_temp(id, height));
        if !open && short(height) != whole {
            ctx.request_discard("whether a text is cut is known");
        }
    }
    let shown = if whole { height } else { height.min(CUT) };
    ui.advance_cursor_after_rect(Rect::from_min_size(min, Vec2::new(width, shown)));
    if whole {
        return if short(height) {
            Shown::Whole
        } else {
            Shown::Start
        };
    }
    fade(ui, Rect::from_min_size(min, Vec2::new(width, shown)));
    let focused = ctx.memory(|memory| memory.focused());
    let hidden = focused
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|control| control.rect.bottom() > min.y + CUT);
    match focused {
        Some(id) if hidden && in_view::controls(&ctx, layer, before).contains(&id) => Shown::Wanted,
        _ => Shown::Start,
    }
}

/// The end of a cut text, which goes into the frame's color.
fn fade(ui: &Ui, rect: Rect) {
    let color = theme::mix(theme::background(), theme::card(), 0.6);
    let clear = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    let place = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 40.0), rect.max);
    let mut mesh = egui::Mesh::default();
    for (at, color) in [
        (place.left_top(), clear),
        (place.right_top(), clear),
        (place.right_bottom(), color),
        (place.left_bottom(), color),
    ] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

/// How a list of conversations shows: its order, and how far back it goes.
pub(crate) struct Listing {
    pub oldest_first: bool,
    shown: usize,
    /// What one of them is called.
    noun: &'static str,
}

impl Default for Listing {
    fn default() -> Self {
        Self::of("conversation")
    }
}

impl Listing {
    pub(crate) fn of(noun: &'static str) -> Self {
        Self {
            oldest_first: false,
            shown: PAGE,
            noun,
        }
    }

    /// Whether the oldest of `count` do not show.
    pub(crate) fn hides(&self, count: usize) -> bool {
        count > self.shown
    }

    /// Older ones are to come: the first of them show at once.
    pub(crate) fn go_further(&mut self) {
        self.shown += PAGE;
    }

    /// What turns the order around, at the right of a heading.
    pub(crate) fn order(oldest_first: &mut bool, ui: &mut Ui, line: &mut Line, id: Id) {
        let label = match *oldest_first {
            true => "Oldest first",
            false => "Newest first",
        };
        let width = ghost_width(ui, label);
        if let Some(rect) = line.take_right(width, 24.0, 4.0) {
            let salt = format!("order {id:?}");
            if ghost_button(ui, rect, &salt, "arrow-down-up", label) {
                *oldest_first = !*oldest_first;
            }
        }
    }

    /// Draws the latest of `count` conversations, which are given from the oldest: `key` names each
    /// for as long as it is there, and `guess` says how high it may be. A button brings the older
    /// ones, ten at a time.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        id: Id,
        count: usize,
        key: impl Fn(usize) -> Id,
        guess: impl Fn(usize) -> f32,
        mut draw: impl FnMut(&mut Ui, usize),
    ) {
        const GAP: f32 = 8.0;
        let first = count.saturating_sub(self.shown);
        if self.oldest_first {
            self.older(ui, id, first, count);
        }
        let oldest_first = self.oldest_first;
        let place = |step: usize| match oldest_first {
            true => first + step,
            false => count - 1 - step,
        };
        in_view::column(
            ui,
            count - first,
            |step| key(place(step)),
            |step| Guess {
                height: guess(place(step)) + GAP,
                stops: true,
            },
            |ui, step| {
                draw(ui, place(step));
                ui.add_space(GAP);
            },
        );
        if !self.oldest_first {
            self.older(ui, id, first, count);
        }
    }

    fn older(&mut self, ui: &mut Ui, id: Id, hidden: usize, count: usize) {
        if count <= PAGE {
            return;
        }
        let width = ui.available_width();
        let noun = self.noun;
        let label = match hidden {
            0 => format!("Show only {PAGE} recent {noun}s"),
            _ => {
                let next = hidden.min(PAGE);
                let s = if next == 1 { "" } else { "s" };
                format!("Show {next} older {noun}{s} ({hidden} hidden)")
            }
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let response = ui.interact(rect, id.with("older"), Sense::click());
        widgets::name_button(&response, &label);
        let color = match response.hovered() {
            true => theme::foreground(),
            false => theme::muted_foreground(),
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::overlay(0.03));
        show_focus(ui, &response, rect, 6);
        let medium = font(12.0, Weight::Medium);
        let own = widgets::text_width(ui, &label, medium.clone()).min(width - 16.0);
        let left = rect.center().x - own / 2.0;
        let line = Rect::from_min_max(Pos2::new(left, rect.top()), rect.max);
        widgets::text_in(ui, line, &label, medium, color);
        ui.add_space(8.0);
        if response.clicked() {
            match hidden {
                0 => self.shown = PAGE,
                _ => self.go_further(),
            }
        }
    }
}
