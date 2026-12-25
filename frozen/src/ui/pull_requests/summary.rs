//! What a pull request says of itself and what was said of it (`PullRequestSummaryTab.tsx`): who
//! reviews it, its labels, its description, its checks and its conversations.

use std::sync::Arc;

use eframe::egui::{self, Align, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType};
use pluto_core::forge::{Candidate, Offer, Person};
use pluto_core::pull_requests::activity::{Activity, Item, Reviewer};
use pluto_core::pull_requests::cache::Known;
use pluto_core::pull_requests::writes::{Asked, Write};
use pluto_core::pull_requests::{Check, Detail, Failure};

use super::glyphs::{check_glyph, decision_glyph, outcome_glyph};
use super::threads::{counted, estimate};
use super::view::{Ask, Pick, Sheet};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{
    AMBER, EDIT_DESCRIPTION, Line, Listing, Notice, Picked, Picker, Stock, bars, ghost_button,
    ghost_width, held, label, label_width, link, nothing, paint_icon, section,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::icon_button;
use crate::ui::widgets;

/// The room of a name before what it names.
const NAMES: f32 = 96.0;
const CHECK: f32 = 30.0;

/// What `changed` asks for; nothing when all is as it was.
fn picked(pick: Pick, changed: &[Candidate]) -> Option<Write> {
    let of = |held: bool| changed.iter().filter(move |one| one.held == held);
    if changed.is_empty() {
        return None;
    }
    let asked = |held| {
        let some = of(held).map(|one| Asked {
            id: one.id.clone(),
            team: matches!(one.offer, Offer::Team(_)),
        });
        some.collect()
    };
    let names = |held| of(held).map(|one| one.id.clone()).collect();
    Some(match pick {
        Pick::Reviewers => Write::Reviewers {
            ask: asked(false),
            withdraw: asked(true),
        },
        Pick::Labels => Write::Labels {
            add: names(false),
            remove: names(true),
        },
    })
}

/// The page of a check, when it has one that a browser opens.
fn page_of(check: &Check) -> Option<&str> {
    check.url.as_deref().filter(|url| {
        let url = url.to_ascii_lowercase();
        url.starts_with("https://") || url.starts_with("http://")
    })
}

impl Sheet<'_> {
    pub(super) fn summary(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let activity = self.known.and_then(|known| known.activity.value()).cloned();
        ui.add_space(4.0);
        self.reviewers(ui, detail, width);
        if detail.labelled || !detail.labels.is_empty() {
            self.labels(ui, detail, width);
        }
        ui.add_space(8.0);
        self.description(ui, detail, width);
        self.checks(ui, detail, width);
        self.review_form(ui, detail, width);
        self.conversations(ui, detail, activity.as_ref(), width);
    }

    /// What opens the list that a row is picked from, at its end.
    fn pick(&mut self, ui: &mut Ui, line: &mut Line, pick: Pick, name: &str) {
        let Some(place) = line.take_right(24.0, 24.0, 6.0) else {
            return;
        };
        let id = self.around.id.with(("pick", name));
        // Those picked before are sent first: the list would show it without them.
        let waits = self.view.picks.iter().any(|(of, _)| *of == pick);
        let button = icon_button(ui, place, id, "pencil", name, !waits);
        if button.clicked() && !held(ui) {
            self.view.picker = Some((pick, Picker::new(place, button.id)));
            self.asks.push(Ask::Look(pick, String::new()));
        }
    }

    /// The list that reviewers or labels are picked from, over the page.
    pub(super) fn picker(&mut self, ui: &mut Ui, detail: &Detail) {
        let Some((pick, mut picker)) = self.view.picker.take() else {
            return;
        };
        let Some(known) = self.known else {
            return;
        };
        let (read, looked_for) = match pick {
            Pick::Reviewers => (&known.people, known.looked_for()),
            Pick::Labels => (&known.labels, ""),
        };
        let failure = match self.around.connected {
            true => read.failure().map(super::reason),
            false => Some("Not connected.".to_owned()),
        };
        let (title, hint) = match pick {
            Pick::Reviewers => ("Request a review", "Search people with access"),
            Pick::Labels => ("Change labels", "Search labels"),
        };
        let stock = Stock {
            title,
            hint,
            all: read.value().map(|all| &**all),
            looked_for,
            waiting: read.waiting(),
            failure: failure.as_deref(),
            searches: pick == Pick::Reviewers && detail.rights.search_people,
            note: None,
        };
        match picker.show(ui, &mut self.reader, &stock) {
            Picked::Done(changed) => {
                match picked(pick, &changed) {
                    Some(write) if self.free() => self.asks.push(Ask::Write(write)),
                    Some(write) => self.view.picks.push((pick, write)),
                    None => {}
                }
                return;
            }
            Picked::Look(query) => self.asks.push(Ask::Look(pick, query)),
            Picked::Nothing => {}
        }
        self.view.picker = Some((pick, picker));
    }

    /// Sends what was picked while something else was on its way. What came of that one is read
    /// first when it was not done: the next one takes its place.
    pub(super) fn send_picks(&mut self) {
        let taken = self.asks.iter().any(|ask| matches!(ask, Ask::Write(_)));
        if self.free() && !taken && self.around.acts.told.is_none() && !self.view.picks.is_empty() {
            let (_, write) = self.view.picks.remove(0);
            self.asks.push(Ask::Write(write));
        }
    }

    /// The name of a row, and the room at its right.
    fn row(&self, ui: &mut Ui, icon: &str, name: &str, width: f32) -> (Rect, Line) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let muted = theme::muted_foreground();
        let mut line = Line::new(rect);
        line.icon(ui, icon, 12.0, muted, 6.0);
        line.text(ui, name, font(12.0, Weight::Regular), muted, 0.0);
        line.x = rect.left() + NAMES;
        (rect, line)
    }

    fn reviewers(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let (rect, mut line) = self.row(ui, "users", "Reviewers", width);
        let nobody = Write::Reviewers {
            ask: Vec::new(),
            withdraw: Vec::new(),
        };
        if self.offers(detail, &nobody) {
            self.pick(ui, &mut line, Pick::Reviewers, "Request a review");
        }
        let small = font(12.0, Weight::Regular);
        let all = self.known.map(|known| known.reviewers.clone());
        let all = all.unwrap_or_default();
        if all.is_empty() {
            line.text(ui, "None", small.clone(), theme::muted_foreground(), 10.0);
        }
        let words = |one: &Reviewer| {
            let name = one.person.as_ref().map_or("ghost".to_owned(), Person::full);
            let said = match one.said {
                Some((outcome, false)) => outcome_glyph(outcome).1,
                Some((outcome, true)) => outcome_glyph(outcome).2,
                None => "Awaiting review",
            };
            format!("{name}: {said}")
        };
        let id = self.around.id.with("reviewers");
        const SHOWN: usize = 12;
        for (index, one) in all.iter().take(SHOWN).enumerate() {
            let Some(place) = line.take(20.0, 20.0, 8.0) else {
                break;
            };
            let own = id.with(index);
            self.reader.avatar(ui, place, own, one.person.as_ref());
            if let Some((outcome, stale)) = one.said {
                let ((icon, color), ..) = outcome_glyph(outcome);
                let color = match stale {
                    true => theme::mix(theme::background(), color, 0.35),
                    false => color,
                };
                let round = egui::CornerRadius::same(10);
                let stroke = Stroke::new(1.5, color);
                ui.painter()
                    .rect_stroke(place, round, stroke, egui::StrokeKind::Outside);
                // A shape besides the color, which a picture may hide.
                let corner = Rect::from_center_size(
                    place.right_bottom() - Vec2::splat(2.0),
                    Vec2::splat(10.0),
                );
                ui.painter()
                    .circle_filled(corner.center(), 6.0, theme::background());
                paint_icon(ui, icon, corner, color);
            }
            let response = ui.interact(place, own.with("who"), Sense::hover());
            let tip = words(one);
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &tip));
            response.on_hover_text(tip);
        }
        if all.len() > SHOWN {
            let more = format!("+{}", all.len() - SHOWN);
            let muted = theme::muted_foreground();
            let names: Vec<String> = all.iter().skip(SHOWN).take(40).map(words).collect();
            if let Some(place) = line.text(ui, &more, small.clone(), muted, 8.0) {
                ui.interact(place, id.with("more"), Sense::hover())
                    .on_hover_text(names.join("\n"));
            }
        }
        if let Some(decision) = &detail.decision {
            line.x += 4.0;
            let ((icon, color), words) = decision_glyph(decision);
            line.icon(ui, icon, 14.0, color, 5.0);
            line.text(ui, &words, small, color, 0.0);
        }
        debug_assert!(line.right <= rect.right());
    }

    fn labels(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let (rect, mut line) = self.row(ui, "tag", "Labels", width);
        let none = Write::Labels {
            add: Vec::new(),
            remove: Vec::new(),
        };
        if self.offers(detail, &none) {
            self.pick(ui, &mut line, Pick::Labels, "Change labels");
        }
        let right = line.right;
        if detail.labels.is_empty() {
            let small = font(12.0, Weight::Regular);
            line.text(ui, "None", small, theme::muted_foreground(), 0.0);
            return;
        }
        let left = rect.left() + NAMES;
        let mut at = Pos2::new(left, rect.center().y - 8.0);
        let id = self.around.id.with("labels");
        for (index, one) in detail.labels.iter().enumerate() {
            let own = label_width(ui, &one.name).min(right - left);
            if at.x + own > right && at.x > left {
                at = Pos2::new(left, at.y + 20.0);
            }
            let chip = Rect::from_min_size(at, Vec2::new(own, 16.0));
            label(ui, chip, id.with(index), one, &one.name);
            at.x += own + 4.0;
        }
        ui.add_space((at.y + 22.0 - rect.bottom()).max(0.0));
    }

    fn description(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let id = self.around.id.with("description");
        let open = self.view.folds.open("description", true);
        let own = self.own_description(detail);
        let describes = self.fields().describes(&own);
        let edits = open && own.edits && !describes;
        let (mut edit, mut pencil) = (false, None);
        let name = EDIT_DESCRIPTION;
        let folded = section(ui, id, width, "Description", open, |ui, line| {
            if edits && let Some(place) = line.take_right(24.0, 24.0, 4.0) {
                let button = icon_button(ui, place, id.with("edit"), "pencil", name, true);
                edit = button.clicked() && !held(ui);
                pencil = Some(button.id);
            }
        });
        if let Some(pencil) = pencil {
            self.come_back(ui, name, pencil);
        }
        if edit {
            self.fields().describe(ui, own.held);
        }
        if folded {
            self.view.folds.set("description", !open);
        }
        if !open {
            return;
        }
        if describes || edit {
            self.description_field(ui, &own, width);
            return;
        }
        match &detail.body {
            Some(body) => self.reader.body(ui, id.with("body"), body, width),
            None => nothing(ui, width, "No description provided."),
        }
        let activity = self.known.and_then(|known| known.activity.value());
        let given = activity.map(|activity| &activity.reactions[..]);
        // The reactions come with the activity: none are offered before it says who gave what.
        if let Some(given) = given.filter(|given| !given.is_empty() || self.reader.reacts.is_some())
        {
            ui.add_space(8.0);
            let left = ui.cursor().left();
            self.reader.reactions(ui, left, width, None, given);
        }
        ui.add_space(12.0);
    }

    fn checks(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let id = self.around.id.with("checks section");
        let open = self.view.folds.open("checks", false);
        let sum = &detail.checks_sum.words;
        let top = ui.cursor().min;
        let clicked = section(ui, id, width, "Checks", open, |ui, line| {
            let small = font(12.0, Weight::Regular);
            let own = widgets::text_width(ui, sum, small.clone()).ceil() + 1.0;
            if !open && let Some(place) = line.take_right(own, 16.0, 8.0) {
                widgets::text_in(ui, place, sum, small, theme::muted_foreground());
            }
        });
        if clicked {
            self.view.folds.set("checks", !open);
        }
        if std::mem::take(&mut self.view.to_checks) {
            let place = Rect::from_min_size(top, Vec2::new(width, 32.0));
            let still = egui::style::ScrollAnimation::none();
            ui.scroll_to_rect_animation(place, Some(Align::TOP), still);
            ui.ctx().request_repaint();
        }
        if !open {
            return;
        }
        if self.known.is_some_and(Known::checks_old) {
            let notice = Notice {
                icon: "triangle-alert",
                color: AMBER,
                text: "Check details are out of date.",
                button: Some("Refresh"),
            };
            if notice.show(ui, id.with("old"), width) {
                self.asks.push(Ask::Refresh);
            }
            ui.add_space(8.0);
        }
        if detail.checks.is_empty() {
            nothing(ui, width, "No checks reported.");
        }
        let own = |place: usize| id.with(("check", place));
        in_view::column(
            ui,
            detail.checks.len(),
            own,
            |place| Guess {
                height: CHECK,
                stops: page_of(&detail.checks[place]).is_some(),
            },
            |ui, place| self.check(ui, own(place), &detail.checks[place], width),
        );
        ui.add_space(12.0);
    }

    fn check(&mut self, ui: &mut Ui, id: Id, check: &Check, width: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, CHECK), Sense::hover());
        let muted = theme::muted_foreground();
        let (icon, color) = check_glyph(&check.status);
        let word = check.word();
        let url = page_of(check);
        if let Some(url) = url {
            let response = ui.interact(rect, id, Sense::click());
            if response.hovered() {
                let round = egui::CornerRadius::same(6);
                let fill = theme::alpha(theme::accent(), 0.5);
                ui.painter().rect_filled(rect, round, fill);
            }
            if link(
                ui,
                response,
                &format!("{}: {word}. Details", check.name),
                url,
            ) {
                self.reader.wish(url);
            }
        } else {
            let response = ui.interact(rect, id, Sense::hover());
            let name = format!("{}: {word}", check.name);
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &name));
        }
        let mut line = Line::new(rect.shrink2(Vec2::new(4.0, 0.0)));
        line.icon(ui, icon, 14.0, color, 8.0);
        let small = font(12.0, Weight::Regular);
        if url.is_some()
            && let Some(place) = line.take_right(12.0, 12.0, 6.0)
        {
            paint_icon(ui, "external-link", place, theme::alpha(muted, 0.7));
        }
        let own = widgets::text_width(ui, &word, small.clone()).ceil() + 1.0;
        if let Some(place) = line.take_right(own, 16.0, 10.0) {
            widgets::text_in(ui, place, &word, small.clone(), muted);
        }
        let name = font(12.0, Weight::Medium);
        line.text(ui, &check.name, name, theme::foreground(), 8.0);
        if let Some(description) = &check.description
            && line.right - line.x > 60.0
        {
            line.text(ui, description, small, theme::alpha(muted, 0.8), 0.0);
        }
    }

    /// What stands for the activity while it is not read, or why it is not; whether it is here.
    pub(super) fn activity_state(&mut self, ui: &mut Ui, width: f32) -> bool {
        let Some(known) = self.known else {
            return false;
        };
        let read = known.activity.value().is_some();
        let id = self.around.id.with("activity");
        if let Some(failure) = known.activity.failure().cloned() {
            let settings = matches!(failure, Failure::NotSetUp(_));
            let why = super::reason(&failure);
            let text = match read {
                true => format!("Could not refresh the activity, so it may be old. {why}"),
                false => format!("Could not load the activity. {why}"),
            };
            let notice = Notice {
                icon: "triangle-alert",
                color: AMBER,
                text: &text,
                button: Some(if settings { "Open settings" } else { "Retry" }),
            };
            if notice.show(ui, id, width) {
                self.asks.push(match settings {
                    true => Ask::Settings,
                    false => Ask::Refresh,
                });
            }
            ui.add_space(8.0);
        } else if !read && self.around.connected {
            bars(ui, width, &[(1.0, 48.0), (1.0, 48.0), (0.8, 48.0)]);
        } else if !read {
            nothing(
                ui,
                width,
                "The activity was not read before the connection was lost.",
            );
        }
        read
    }

    fn conversations(
        &mut self,
        ui: &mut Ui,
        detail: &Detail,
        activity: Option<&Arc<Activity>>,
        width: f32,
    ) {
        let id = self.around.id.with("comments");
        let open = self.view.folds.open("comments", true);
        let title = match activity {
            Some(activity) => format!("Comments ({})", activity.count),
            None => "Comments".to_owned(),
        };
        let all: &[Item] = activity.map_or(&[], |activity| &activity.items);
        let shown = activity.map(|activity| self.view.passing(activity));
        let shown = shown.unwrap_or_default();
        let hidden = all.len() - shown.len();
        let mut filter_at = None;
        let mut oldest_first = self.view.comments.oldest_first;
        let clicked = section(ui, id, width, &title, open, |ui, line| {
            if !open || all.is_empty() {
                return;
            }
            Listing::order(&mut oldest_first, ui, line, id.with("order"));
            let label = match hidden {
                0 => "Filter".to_owned(),
                hidden => format!("{hidden} hidden"),
            };
            if let Some(place) = line.take_right(ghost_width(ui, &label), 24.0, 4.0)
                && ghost_button(ui, place, "filter-comments", "list-filter", &label)
            {
                filter_at = Some(place);
            }
        });
        self.view.comments.oldest_first = oldest_first;
        if clicked {
            self.view.folds.set("comments", !open);
        }
        if let Some(place) = filter_at {
            self.open_filter(place);
        }
        if !open {
            return;
        }
        self.comment_form(ui, detail, width);
        if !self.activity_state(ui, width) {
            return;
        }
        let Some(activity) = activity else {
            return;
        };
        if activity.truncated {
            let loaded = activity.loaded;
            let is = if loaded == 1 { "is" } else { "are" };
            let text = format!(
                "This conversation is only partially loaded. {} {is} loaded; open it on the host \
                 to read the rest.",
                counted(loaded)
            );
            let notice = Notice {
                icon: "info",
                color: theme::muted_foreground(),
                text: &text,
                button: Some("Open"),
            };
            if notice.show(ui, id.with("partial"), width) {
                let address = self.reader.origin.address.clone();
                self.reader.wish(&address);
            }
            ui.add_space(8.0);
        }
        if all.is_empty() {
            nothing(ui, width, "No comments yet.");
        } else if shown.is_empty() {
            let text = match hidden {
                1 => "The only comment is hidden by the filter.".to_owned(),
                all => format!("All {all} comments are hidden by the filter."),
            };
            nothing(ui, width, &text);
        }
        let mut listing = std::mem::take(&mut self.view.comments);
        let item = |place: usize| &all[shown[place]];
        let own = |place: usize| id.with(&item(place).first().id);
        listing.show(
            ui,
            id,
            shown.len(),
            own,
            |place| estimate(item(place)),
            |ui, place| self.conversation(ui, own(place), item(place), width),
        );
        self.view.comments = listing;
    }
}
