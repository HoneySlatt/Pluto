//! The comments of an issue, the oldest first as T3 shows them. A tracker gives them by pages: from
//! the newest on GitHub and Forgejo, whose next pages come above; from the oldest on GitLab, whose
//! next ones come below, before the field for a new one.

use eframe::egui::{Align, Id, Rect, Sense, Ui, Vec2};
use pluto_core::issues::Summary;
use pluto_core::issues::cache::{Known, reads_onwards};

use super::counted;
use super::view::{Ask, Sheet};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{
    AMBER, Act, Card, Line, Notice, acts, bars, guess, link, nothing, paint_icon, section,
};
use crate::ui::settings_parts::wrapped;
use crate::ui::widgets;

/// The side of the comments that the next page goes to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Older,
    Newer,
}

impl Sheet<'_, '_> {
    pub(super) fn comments(&mut self, ui: &mut Ui, issue: &Summary, width: f32) {
        let id = self.around.id.with("comments");
        let Some(known) = self.known else {
            return;
        };
        // The tracker's count is older than what was read since.
        let count = issue.comments.max(known.conversation.all().len() as u64);
        let title = match count {
            0 => "Comments".to_owned(),
            count => format!("Comments ({count})"),
        };
        let open = self.view.folds.open("comments", true);
        if section(ui, id, width, &title, open, |_, _| {}) {
            self.view.folds.set("comments", !open);
        }
        if !open {
            return;
        }
        let Some(detail) = known.detail.value() else {
            // What could not be read is said at the head of the page.
            if known.detail.failure().is_none() && self.around.connected {
                bars(ui, width, &[(1.0, 48.0), (0.8, 48.0)]);
            }
            return;
        };
        if detail.comments_unavailable {
            let notice = Notice {
                icon: "triangle-alert",
                color: AMBER,
                text: "Comments could not be loaded.",
                button: self.around.connected.then_some("Retry"),
            };
            if notice.show(ui, id.with("unavailable"), width) {
                self.asks.push(Ask::Refresh);
            }
            ui.add_space(8.0);
        }
        self.conversation(ui, id, known, issue, width);
        self.comment_form(ui, detail, width);
    }

    /// Leads to the comments on its tracker.
    fn read_there(&mut self, ui: &mut Ui, issue: &Summary, width: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
        let comments = counted(issue.comments, "comment");
        let words = format!("Read {comments} on {}", self.tracker());
        let small = font(12.0, Weight::Medium);
        let own = 20.0 + widgets::text_width(ui, &words, small.clone()).ceil() + 18.0;
        let place = Rect::from_min_size(rect.min, Vec2::new(own.min(width), rect.height()));
        let response = ui.interact(place, self.around.id.with("read there"), Sense::click());
        let color = match response.hovered() {
            true => theme::foreground(),
            false => theme::muted_foreground(),
        };
        let mut line = Line::new(place);
        line.icon(ui, "message-square", 14.0, color, 6.0);
        line.text(ui, &words, small, color, 6.0);
        if let Some(mark) = line.take(10.0, 10.0, 0.0) {
            paint_icon(ui, "external-link", mark, color);
        }
        let address = self.reader.origin.address.clone();
        if link(ui, response, &words, &address) {
            self.go_out();
        }
    }

    fn conversation(&mut self, ui: &mut Ui, id: Id, known: &Known, issue: &Summary, width: f32) {
        let conversation = &known.conversation;
        let all = conversation.all().clone();
        if all.is_empty() && !conversation.has_more() {
            let detail = known.detail.value();
            let unread = detail.is_some_and(|detail| detail.comments_unavailable);
            if issue.comments > 0 && !self.reader.origin.address.is_empty() {
                // Its tracker counts some that the server did not give.
                self.read_there(ui, issue, width);
            } else if !unread {
                nothing(ui, width, "No comments yet.");
            }
            ui.add_space(8.0);
            return;
        }
        let side = match reads_onwards(&known.reference.tracker) {
            true => Side::Newer,
            false => Side::Older,
        };
        // Those that are here and do not show come first.
        let hides = self.view.comments.hides(all.len());
        if side == Side::Older && !hides {
            self.next_page(ui, id, known, side, width);
        }
        let mut listing = std::mem::take(&mut self.view.comments);
        let own = |place: usize| id.with(&all[place].said.id);
        listing.show(
            ui,
            id,
            all.len(),
            own,
            |place| guess(&all[place].said),
            |ui, place| {
                let comment = &all[place];
                let internal = [("Internal note".to_owned(), AMBER)];
                let card = Card {
                    comment: &comment.said,
                    badges: if comment.internal { &internal } else { &[] },
                };
                let folds = &mut self.view.folds;
                self.reader.card(ui, own(place), &card, width, folds);
            },
        );
        self.view.comments = listing;
        if side == Side::Newer {
            self.next_page(ui, id, known, side, width);
            self.posted(ui, id, known, width);
        }
    }

    /// Those posted from here past the ones that were not loaded.
    fn posted(&mut self, ui: &mut Ui, id: Id, known: &Known, width: f32) {
        let posted = known.conversation.posted();
        if posted.is_empty() {
            return;
        }
        let gap = "Some comments before this one may not be loaded yet.";
        nothing(ui, width, gap);
        ui.add_space(8.0);
        // The tracker did not say its name for it: a reaction could not say what it is given to.
        let reacts = self.reader.reacts.take();
        for comment in posted {
            let card = Card {
                comment: &comment.said,
                badges: &[],
            };
            let own = id.with(&comment.said.id);
            let folds = &mut self.view.folds;
            self.reader.card(ui, own, &card, width, folds);
            ui.add_space(8.0);
        }
        self.reader.reacts = reacts;
    }

    /// The next page of the comments, on a press.
    fn next_page(&mut self, ui: &mut Ui, id: Id, known: &Known, side: Side, width: f32) {
        let conversation = &known.conversation;
        if !conversation.has_more() {
            return;
        }
        let failure = conversation.failure().filter(|_| !conversation.waiting());
        if let Some(failure) = failure {
            let words = format!("More comments could not be loaded. {}", failure.words());
            let at = ui.cursor().min;
            let color = theme::error_foreground();
            let height = wrapped(ui, at, &words, 12.0, color, width);
            ui.add_space(height + 4.0);
        }
        let words = match side {
            Side::Older => "Load older comments",
            Side::Newer => "Load newer comments",
        };
        let more = Act {
            id: id.with("more"),
            icon: None,
            label: match conversation.waiting() {
                true => "Loading\u{2026}",
                false => words,
            },
            or: words,
            // A page is asked for under the answer that is held: another one is on its way.
            enabled: self.around.connected && !conversation.waiting() && !known.detail.waiting(),
        };
        let pressed = acts(ui, width, Align::Min, &[more]);
        if pressed.iter().any(|button| button.now) {
            self.view.comments.go_further();
            self.asks.push(Ask::MoreComments);
        }
        ui.add_space(8.0);
    }
}
