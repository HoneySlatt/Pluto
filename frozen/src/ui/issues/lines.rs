//! The two lines that say what an issue is, in the list and among those of a thread
//! (`IssueRow.tsx`, `ThreadDetailsIssueRows.tsx`).

use chrono::{DateTime, Utc};
use eframe::egui::{Id, Pos2, Rect, Ui, Vec2};
use pluto_core::forge::{Label, Person};
use pluto_core::issues::{Link, Summary};

use super::tracker_icon;
use crate::theme::{self, Weight, font};
use crate::ui::forge::{Line, ago, label, label_width, paint_icon};
use crate::ui::linked_pull_requests::initial;
use crate::ui::widgets;

/// How many people and labels a row shows.
const PEOPLE: usize = 3;
const LABELS: usize = 3;

/// What the two lines say.
pub(super) struct Lines<'a> {
    key: &'a str,
    title: &'a str,
    /// `None` for one that was only named, whose author is not known.
    author: Option<&'a str>,
    assignees: &'a [Person],
    comments: u64,
    labels: &'a [Label],
    time: &'a str,
    /// Its tracker and its repository, where nothing else says them.
    pub tracker: Option<&'a str>,
    pub scope: Option<&'a str>,
}

impl<'a> Lines<'a> {
    pub fn of(issue: &'a Summary) -> Self {
        Self {
            key: &issue.display_key,
            title: &issue.title,
            // As the trackers call whoever deleted their account.
            author: Some(issue.author.as_ref().map_or("ghost", |one| &one.login)),
            assignees: &issue.assignees,
            comments: issue.comments,
            labels: &issue.labels,
            time: &issue.updated_at,
            tracker: None,
            scope: None,
        }
    }

    /// What a thread keeps of an issue that was not read yet.
    pub fn of_link(link: &'a Link) -> Self {
        Self {
            key: &link.display_key,
            title: &link.title,
            author: None,
            assignees: &[],
            comments: 0,
            labels: &[],
            time: &link.linked_at,
            tracker: None,
            scope: None,
        }
    }

    /// Without its labels, for a row that has no room for them.
    pub fn without_labels(self) -> Self {
        Self {
            labels: &[],
            ..self
        }
    }

    /// Draws the two lines from the top of `text`, 36 points in all; the place of the number.
    pub fn show(&self, ui: &Ui, id: Id, text: Rect, now: DateTime<Utc>) -> Option<Rect> {
        let muted = theme::muted_foreground();
        let small = font(11.0, Weight::Regular);
        let line = |top: f32, height: f32| {
            let min = Pos2::new(text.left(), text.top() + top);
            Line::new(Rect::from_min_size(min, Vec2::new(text.width(), height)))
        };

        // The number and the title; the people it is given to and its comments at the right.
        let mut first = line(0.0, 20.0);
        if self.comments > 0 {
            let count = self.comments.to_string();
            let own = widgets::tabular_width(ui, &count, small.clone()).ceil() + 1.0;
            if let Some(place) = first.take_right(own, 16.0, 2.0) {
                widgets::tabular_text(ui, place.min, &count, small.clone(), muted, 16.0);
            }
            if let Some(place) = first.take_right(12.0, 12.0, 6.0) {
                paint_icon(ui, "message-square", place, muted);
            }
        }
        for person in self.assignees.iter().take(PEOPLE).rev() {
            if let Some(place) = first.take_right(14.0, 14.0, -4.0) {
                let ring = theme::background();
                ui.painter().circle_filled(place.center(), 8.0, ring);
                initial(ui, place, &person.login);
            }
        }
        if !self.assignees.is_empty() {
            first.right -= 8.0;
        }
        let number = match self.key {
            "" => None,
            key => first.text(ui, key, theme::mono(12.0), muted, 6.0),
        };
        let title = font(14.0, Weight::Regular);
        first.text(ui, self.title, title, theme::foreground(), 0.0);

        // Who opened it, where it is, its labels; when it changed at the right.
        let mut second = line(20.0, 16.0);
        let time = ago(self.time, now);
        let own = widgets::tabular_width(ui, &time, small.clone()).ceil() + 1.0;
        if !time.is_empty()
            && let Some(place) = second.take_right(own, 16.0, 6.0)
        {
            widgets::tabular_text(ui, place.min, &time, small.clone(), muted, 16.0);
        }
        if let Some(login) = self.author {
            if let Some(place) = second.take(14.0, 14.0, 4.0) {
                initial(ui, place, login);
            }
            let right = second.right;
            second.right = right.min(second.x + 160.0);
            second.text(ui, login, small.clone(), muted, 8.0);
            second.right = right;
        }
        if let Some(tracker) = self.tracker {
            let gap = if self.scope.is_some() { 4.0 } else { 8.0 };
            second.icon(ui, tracker_icon(tracker), 12.0, muted, gap);
        }
        if let Some(scope) = self.scope {
            second.text(ui, scope, small, muted, 8.0);
        }
        self.labels(ui, id, &mut second);
        number
    }

    fn labels(&self, ui: &Ui, id: Id, line: &mut Line) {
        let more = self.labels.len().saturating_sub(LABELS);
        for (index, one) in self.labels.iter().take(LABELS).enumerate() {
            let words = match (index + 1 == LABELS, more) {
                (true, 1..) => format!("{} +{more}", one.name),
                _ => one.name.clone(),
            };
            let own = label_width(ui, &words);
            if line.right - line.x < own.min(40.0) {
                break;
            }
            if let Some(chip) = line.take(own, 14.0, 4.0) {
                label(ui, chip, id.with(("label", index)), one, &words);
            }
        }
    }
}
