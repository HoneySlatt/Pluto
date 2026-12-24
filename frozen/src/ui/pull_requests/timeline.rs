//! Everything that happened to a pull request, in the order the reader wants
//! (`PullRequestTimelineTab.tsx`).

use std::sync::Arc;

use eframe::egui::{
    self, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
    WidgetType,
};
use pluto_core::forge::Person;
use pluto_core::pull_requests::activity::{Activity, Commit, Group, Row};
use pluto_core::pull_requests::{Detail, Standing};

use super::glyphs::state_glyph;
use super::threads::{counted, estimate};
use super::view::Sheet;
use crate::theme::{self, Weight, font};
use crate::ui::forge::{Line, link, nothing, paint_icon};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::show_focus;

/// `max-w-3xl`, the marks' column, and where their line is.
const COLUMN: f32 = 768.0;
const MARKS: f32 = 48.0;
const LINE: f32 = 15.0;
const MARK: f32 = 24.0;

/// Where a commit is on its forge.
fn commit_url(detail: &Detail, commit: &Commit) -> Option<String> {
    let home = detail.repository_url()?;
    let plain = !commit.id.is_empty() && commit.id.bytes().all(|byte| byte.is_ascii_hexdigit());
    let way = match detail.provider.as_str() {
        "github" | "forgejo" => "commit",
        "gitlab" => "-/commit",
        _ => return None,
    };
    plain.then(|| format!("{home}/{way}/{}", commit.id))
}

/// Something that happened to the whole of a pull request.
struct Moment<'a> {
    into: Standing,
    what: &'a str,
    by: Option<&'a Person>,
    at: &'a str,
}

impl Sheet<'_> {
    pub(super) fn timeline(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        ui.add_space(8.0);
        let Some(known) = self.known else {
            return;
        };
        if !self.activity_state(ui, width) {
            return;
        }
        let Some(activity) = known.activity.value().cloned() else {
            return;
        };
        let rows: Arc<Vec<Row>> = known.timeline.clone();
        if rows.is_empty() {
            nothing(ui, width, "No activity yet.");
        }
        let own = width.min(COLUMN);
        let min = ui.cursor().min + Vec2::new(((width - own) / 2.0).round(), 0.0);
        let column = Rect::from_min_size(min, Vec2::new(own, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(column));
        let id = self.around.id.with("timeline");
        let oldest_first = self.view.timeline_oldest_first;
        let row = |step: usize| match oldest_first {
            true => &rows[rows.len() - 1 - step],
            false => &rows[step],
        };
        let key = |step: usize| match row(step) {
            Row::Opened => id.with("opened"),
            Row::Merged => id.with("merged"),
            Row::Closed => id.with("closed"),
            Row::Commit(at) => id.with(("commit", &activity.commits[*at].id)),
            Row::Item(at) => id.with(("item", &activity.items[*at].first().id)),
            // A later comment joins the group: its oldest one names it.
            Row::Comments(group) => id.with(("group", &activity.items[group.oldest].first().id)),
        };
        let guess = |step: usize| Guess {
            height: match row(step) {
                Row::Item(at) => estimate(&activity.items[*at]) + 20.0,
                _ => 56.0,
            },
            stops: true,
        };
        in_view::column(&mut child, rows.len(), key, guess, |ui, step| {
            let top = ui.cursor().top();
            let back = ui.painter().add(egui::Shape::Noop);
            self.event(ui, key(step), detail, &activity, row(step), own);
            ui.add_space(20.0);
            let bottom = match step + 1 == rows.len() {
                true => top + 12.0,
                false => ui.cursor().top(),
            };
            let x = column.left() + LINE;
            let stroke = Stroke::new(1.0, theme::alpha(theme::border(), 0.8));
            let line = [Pos2::new(x, top), Pos2::new(x, bottom)];
            ui.painter()
                .set(back, egui::Shape::line_segment(line, stroke));
        });
        let end = child.cursor().top();
        let place = Rect::from_min_max(ui.cursor().min, Pos2::new(min.x + own, end));
        ui.advance_cursor_after_rect(place);
    }

    fn event(
        &mut self,
        ui: &mut Ui,
        id: Id,
        detail: &Detail,
        activity: &Activity,
        row: &Row,
        width: f32,
    ) {
        match row {
            Row::Opened => {
                let moment = Moment {
                    into: Standing::Open,
                    what: "opened",
                    by: detail.author.as_ref(),
                    at: &detail.created_at,
                };
                self.moment(ui, id, &moment, width);
            }
            Row::Merged => {
                let moment = Moment {
                    into: Standing::Merged,
                    what: "merged",
                    by: detail.merged_by.as_ref(),
                    at: detail.merged_at.as_deref().unwrap_or_default(),
                };
                self.moment(ui, id, &moment, width);
            }
            Row::Closed => {
                let moment = Moment {
                    into: Standing::Closed,
                    what: "closed",
                    by: None,
                    at: detail.closed_at.as_deref().unwrap_or_default(),
                };
                self.moment(ui, id, &moment, width);
            }
            Row::Commit(at) => self.commit(ui, id, detail, &activity.commits[*at], width),
            Row::Item(at) => {
                let item = &activity.items[*at];
                let author = item.first().author.as_ref();
                self.person_mark(ui, id, author);
                self.beside(ui, width, |sheet, ui, width| {
                    sheet.conversation(ui, id, item, width);
                });
            }
            Row::Comments(group) => self.group(ui, id, activity, group, width),
        }
    }

    /// Draws beside the marks.
    fn beside(&mut self, ui: &mut Ui, width: f32, draw: impl FnOnce(&mut Self, &mut Ui, f32)) {
        let min = ui.cursor().min;
        let own = width - MARKS;
        let column =
            Rect::from_min_size(min + Vec2::new(MARKS, 0.0), Vec2::new(own, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(column));
        draw(self, &mut child, own);
        let end = Pos2::new(min.x + width, child.cursor().top());
        ui.advance_cursor_after_rect(Rect::from_min_max(min, end));
    }

    fn mark(ui: &Ui) -> Rect {
        let min = ui.cursor().min;
        let rect = Rect::from_min_size(
            Pos2::new(min.x + LINE + 0.5 - MARK / 2.0, min.y + 6.0),
            Vec2::splat(MARK),
        );
        // The line behind stops around it.
        let round = CornerRadius::same(14);
        ui.painter()
            .rect_filled(rect.expand(2.0), round, theme::background());
        rect
    }

    fn icon_mark(&self, ui: &Ui, (icon, color): (&str, egui::Color32)) {
        let rect = Self::mark(ui);
        let round = CornerRadius::same(12);
        let border = Stroke::new(1.0, theme::border());
        ui.painter()
            .rect(rect, round, theme::card(), border, StrokeKind::Inside);
        let place = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
        paint_icon(ui, icon, place, color);
    }

    fn person_mark(&mut self, ui: &mut Ui, id: Id, person: Option<&Person>) {
        let rect = Self::mark(ui);
        self.reader.avatar(ui, rect, id.with("mark"), person);
    }

    fn moment(&mut self, ui: &mut Ui, id: Id, moment: &Moment<'_>, width: f32) {
        self.icon_mark(ui, state_glyph(&moment.into));
        let text = format!("{} {}", self.terms().title(), moment.what);
        self.beside(ui, width, |sheet, ui, width| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
            let mut line = Line::new(rect);
            if moment.by.is_some() {
                let name = (font(12.0, Weight::Medium), theme::foreground());
                sheet
                    .reader
                    .person(ui, &mut line, id.with("by"), moment.by, name);
            }
            let bold = font(12.0, Weight::SemiBold);
            line.text(ui, &text, bold, theme::foreground(), 8.0);
            sheet
                .reader
                .time(ui, &mut line, "", moment.at, font(11.0, Weight::Regular));
        });
    }

    fn commit(&mut self, ui: &mut Ui, id: Id, detail: &Detail, commit: &Commit, width: f32) {
        match commit.authors.first() {
            Some(author) => self.person_mark(ui, id, Some(author)),
            None => {
                let muted = theme::muted_foreground();
                self.icon_mark(ui, ("git-commit-horizontal", muted));
            }
        }
        self.beside(ui, width, |sheet, ui, width| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::hover());
            let muted = theme::muted_foreground();
            if let Some(url) = commit_url(detail, commit) {
                let response = ui.interact(rect, id.with("commit"), Sense::click());
                if response.hovered() {
                    let fill = theme::alpha(theme::accent(), 0.4);
                    let round = CornerRadius::same(6);
                    let place = rect.expand2(Vec2::new(6.0, 0.0));
                    ui.painter().rect_filled(place, round, fill);
                }
                let forge = sheet.terms().forge_name();
                let name = format!("Open commit {} on {forge}", short_id(&commit.id));
                if link(ui, response, &name, &url) {
                    sheet.reader.wish(&url);
                }
            }
            let first = Rect::from_min_size(rect.min, Vec2::new(width, 20.0));
            let headline = match commit.headline.is_empty() {
                true => "Untitled commit",
                false => &commit.headline,
            };
            let bold = font(12.0, Weight::SemiBold);
            Line::new(first).text(ui, headline, bold, theme::foreground(), 0.0);
            let below = first.translate(Vec2::new(0.0, 18.0));
            let mut line = Line::new(below);
            line.text(ui, short_id(&commit.id), theme::mono(11.0), muted, 8.0);
            let small = font(11.0, Weight::Regular);
            sheet
                .reader
                .time(ui, &mut line, "", &commit.at, small.clone());
            if let Some((added, removed)) = commit.lines {
                let mono = theme::mono(11.0);
                line.x += 2.0;
                let added = format!("+{added}");
                line.text(
                    ui,
                    &added,
                    mono.clone(),
                    theme::diff_addition_foreground(),
                    4.0,
                );
                let removed = format!("-{removed}");
                line.text(ui, &removed, mono, theme::diff_deletion_foreground(), 8.0);
            }
            if commit.authors.len() > 1 {
                let more = format!("{} authors", commit.authors.len());
                line.text(ui, &more, small, muted, 0.0);
            }
        });
    }

    /// Comments that follow each other, folded until they are asked.
    fn group(&mut self, ui: &mut Ui, id: Id, activity: &Activity, group: &Group, width: f32) {
        let (count, who) = (group.items.len(), &group.who);
        let fold = format!("group\0{}", activity.items[group.oldest].first().id);
        let open = self.view.folds.open(&fold, false);
        let muted = theme::muted_foreground();
        self.icon_mark(ui, ("message-square", muted));
        let latest = &activity.items[group.items[0]].first().created_at;
        let oldest_first = self.view.timeline_oldest_first;
        self.beside(ui, width, |sheet, ui, width| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
            let name = counted(count);
            let response = ui.interact(rect, id.with("group"), Sense::click());
            let kind = WidgetType::CollapsingHeader;
            response
                .widget_info(|| WidgetInfo::selected(kind, true, open, format!("{name} by {who}")));
            show_focus(ui, &response, rect, 6);
            let color = match response.hovered() || open {
                true => theme::foreground(),
                false => muted,
            };
            let mut line = Line::new(rect);
            let chevron = if open {
                "chevron-down"
            } else {
                "chevron-right"
            };
            line.icon(ui, chevron, 14.0, muted, 6.0);
            line.text(ui, &name, font(12.0, Weight::Medium), color, 8.0);
            let small = font(11.0, Weight::Regular);
            line.text(ui, who, small.clone(), muted, 4.0);
            sheet.reader.time(ui, &mut line, "· ", latest, small);
            if response.clicked() {
                sheet.view.folds.set(&fold, !open);
            }
            if !open {
                return;
            }
            let item = |step: usize| match oldest_first {
                true => &activity.items[group.items[count - 1 - step]],
                false => &activity.items[group.items[step]],
            };
            let own = |step: usize| id.with(&item(step).first().id);
            in_view::column(
                ui,
                count,
                own,
                |step| Guess {
                    height: estimate(item(step)) + 8.0,
                    stops: true,
                },
                |ui, step| {
                    sheet.conversation(ui, own(step).with("card"), item(step), width);
                    ui.add_space(8.0);
                },
            );
        });
    }
}

/// The first seven characters of a commit's name.
fn short_id(id: &str) -> &str {
    id.char_indices().nth(7).map_or(id, |(at, _)| &id[..at])
}
