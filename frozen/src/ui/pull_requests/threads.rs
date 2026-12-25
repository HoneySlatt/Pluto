//! A conversation: a comment on its own, or a remark on a line with what was answered to it. One
//! that is resolved or dismissed is folded to a line until it is opened.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::forge::{Comment, Outcome, humanized, one_line};
use pluto_core::pull_requests::activity::{Item, Thread};

use super::glyphs::outcome_glyph;
use super::view::{Sheet, plural};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{
    Card, Line, SMALL, badge, badge_width, framed, ghost_button, ghost_width, guess,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// The start of a body, for one line.
fn preview(comment: &Comment) -> String {
    let body = comment.body.as_ref().map_or("", |body| body.text());
    // Enough for a line, whatever the body's size.
    let end = body
        .char_indices()
        .nth(300)
        .map_or(body.len(), |(at, _)| at);
    one_line(&body[..end])
}

/// How high a conversation may be, before it was ever drawn.
pub(super) fn estimate(item: &Item) -> f32 {
    match item.thread() {
        _ if !open_at_first(item) => 36.0,
        None => guess(item.first()),
        Some(thread) => thread.comments.iter().map(guess).sum::<f32>() + 40.0,
    }
}

/// Whether a conversation shows whole at first: one that is over does not.
fn open_at_first(item: &Item) -> bool {
    let resolved = item.thread().is_some_and(|thread| thread.resolved);
    !resolved && item.first().outcome() != Some(Outcome::Dismissed)
}

/// What a conversation is folded by. Resolved meanwhile, it starts folded again.
fn fold_of(item: &Item) -> String {
    let id = item.thread().map_or(&item.first().id, |thread| &thread.id);
    format!("conversation\0{id}\0{}", open_at_first(item))
}

impl Sheet<'_> {
    /// What a review said.
    fn verdict(comment: &Comment) -> Option<(String, Color32)> {
        let word = comment.review.as_deref()?;
        let Some(outcome) = comment.outcome() else {
            // "Commented", or the word of a later forge.
            return Some((humanized(word), theme::muted_foreground()));
        };
        let ((_, color), words, _) = outcome_glyph(outcome);
        Some((words.to_owned(), color))
    }

    pub(super) fn conversation(&mut self, ui: &mut Ui, id: Id, item: &Item, width: f32) {
        let fold = fold_of(item);
        let foldable = item.thread().is_some() || !open_at_first(item);
        let open = self.view.folds.open(&fold, open_at_first(item));
        let first = item.first();
        let verdict = Self::verdict(first);
        if !foldable {
            let badges: Vec<_> = verdict.into_iter().collect();
            let card = Card {
                comment: first,
                badges: &badges,
            };
            if !self.edits(first) {
                self.reader.card(ui, id, &card, width, &mut self.view.folds);
                return;
            }
            framed(ui, width, |ui, inner| {
                self.remark(ui, id, &card, inner, 36.0);
                ui.add_space(12.0);
            });
            return;
        }
        framed(ui, width, |ui, inner| {
            if self.conversation_head(ui, id, item, open, inner) {
                self.view.folds.set(&fold, !open);
            }
            if open {
                self.comments(ui, id, item, inner);
                if let Some(thread) = item.thread() {
                    self.answers(ui, id, thread, inner);
                }
                ui.add_space(12.0);
            }
        });
    }

    /// Where the remark is and how it stands; whether it was clicked, which folds it.
    fn conversation_head(
        &mut self,
        ui: &mut Ui,
        id: Id,
        item: &Item,
        open: bool,
        width: f32,
    ) -> bool {
        let muted = theme::muted_foreground();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
        let place = match item.thread() {
            Some(Thread {
                path: Some(path),
                line,
                ..
            }) => match line {
                Some(line) => format!("{path}:{line}"),
                None => path.clone(),
            },
            Some(_) => "Overview".to_owned(),
            None => String::new(),
        };
        let mut words = Vec::new();
        if let Some(thread) = item.thread() {
            if thread.resolved {
                words.push(("Resolved", theme::alpha(theme::EMERALD_300, 0.9)));
            }
            if thread.outdated {
                words.push(("Outdated", muted));
            }
        }
        if item.first().outcome() == Some(Outcome::Dismissed) {
            words.push(("Review dismissed", muted));
        }
        let answers = item.comments().len() as u64 - 1;
        let button = rect.expand2(Vec2::new(12.0, 0.0));
        let response = ui.interact(button, id.with("fold"), Sense::click());
        let told: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
        let name = format!("{place} {}", told.join(", "));
        let kind = WidgetType::CollapsingHeader;
        response.widget_info(|| WidgetInfo::selected(kind, true, open, name.trim()));
        show_focus(ui, &response, button, 8);
        if response.hovered() {
            let round = CornerRadius::same(8);
            let fill = theme::alpha(theme::accent(), 0.4);
            ui.painter().rect_filled(button, round, fill);
        }
        let mut line = Line::new(rect);
        let chevron = if open {
            "chevron-down"
        } else {
            "chevron-right"
        };
        line.icon(ui, chevron, 14.0, muted, 6.0);
        for (word, color) in words {
            if let Some(place) = line.take_right(badge_width(ui, word), SMALL, 4.0) {
                badge(ui, place, word, color);
            }
        }
        let small = font(12.0, Weight::Regular);
        if !place.is_empty() {
            line.icon(ui, "file-text", 12.0, muted, 5.0);
            line.text(ui, &place, theme::mono(11.0), theme::foreground(), 8.0);
        }
        if !open {
            let author = item.first().author.as_ref();
            let login = author.map_or("ghost", |author| &author.login);
            line.text(ui, login, font(12.0, Weight::Medium), muted, 6.0);
            if answers > 0 {
                let answers = match answers {
                    1 => "1 reply".to_owned(),
                    more => format!("{more} replies"),
                };
                line.text(ui, &format!("· {answers}"), small.clone(), muted, 6.0);
            }
            let start = preview(item.first());
            if line.right - line.x > 60.0 {
                let rest = Rect::from_min_max(
                    Pos2::new(line.x, rect.top()),
                    Pos2::new(line.right, rect.bottom()),
                );
                widgets::text_in(ui, rest, &start, small, theme::alpha(muted, 0.8));
            }
        }
        response.clicked()
    }

    /// A comment under its heading, or the field that changes it.
    fn remark(&mut self, ui: &mut Ui, id: Id, card: &Card<'_>, width: f32, height: f32) {
        let (mut head, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        if self.edits(card.comment) {
            let place = Rect::from_center_size(
                Pos2::new(head.right() - 12.0, head.center().y),
                Vec2::splat(24.0),
            );
            head.max.x -= 28.0;
            self.edit_button(ui, place, id, card.comment);
        }
        self.reader.heading(ui, head, id, card);
        if !self.edit_field(ui, card.comment, width) {
            let folds = &mut self.view.folds;
            self.reader.said(ui, id, card.comment, width, folds);
        }
    }

    /// The remark, then its answers behind a rule.
    fn comments(&mut self, ui: &mut Ui, id: Id, item: &Item, width: f32) {
        let comments = item.comments();
        let own = |place: usize| id.with(("comment", &comments[place].id));
        let guess = |place: usize| Guess {
            height: guess(&comments[place]),
            stops: true,
        };
        in_view::column(ui, comments.len(), own, guess, |ui, place| {
            let (own, comment) = (own(place), &comments[place]);
            let badges: Vec<_> = Self::verdict(comment).into_iter().collect();
            let card = Card {
                comment,
                badges: &badges,
            };
            let indent = if place == 0 { 0.0 } else { 14.0 };
            let min = ui.cursor().min;
            let column = Rect::from_min_size(
                min + Vec2::new(indent, 0.0),
                Vec2::new(width - indent, f32::INFINITY),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(column));
            self.remark(&mut child, own, &card, width - indent, 28.0);
            child.add_space(4.0);
            let bottom = child.cursor().top();
            if place > 0 {
                let rule = egui::Stroke::new(1.0, theme::border());
                ui.painter()
                    .vline(min.x + 0.5, min.y + 2.0..=bottom - 4.0, rule);
            }
            let end = Pos2::new(min.x + width, bottom);
            ui.advance_cursor_after_rect(Rect::from_min_max(min, end));
        });
        let Some(thread) = item.thread() else {
            return;
        };
        let Some(more) = thread.more else {
            return;
        };
        // The forge has answers it did not send: they are read there.
        let words = match more {
            0 => "More replies".to_owned(),
            1 => "1 more reply".to_owned(),
            more => format!("{more} more replies"),
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let mut line = Line::new(rect);
        let small = font(12.0, Weight::Regular);
        line.text(ui, &words, small, theme::muted_foreground(), 8.0);
        if let Some(url) = thread.url() {
            let label = "View on host";
            if let Some(place) = line.take(ghost_width(ui, label), 24.0, 0.0) {
                let salt = format!("more {}", thread.id);
                if ghost_button(ui, place, &salt, "external-link", label) {
                    self.reader.wish(url);
                }
            }
        }
    }
}

/// "3 comments", for a group of them.
pub(super) fn counted(count: usize) -> String {
    plural(count as u64, "comment")
}
