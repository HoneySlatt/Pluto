//! What is done to an issue as a whole (`IssueDetailPanel.tsx`): where it stands, its labels and
//! its people, and what came of the last thing done. What its tracker cannot do, or this account
//! may not, does not show.

use std::sync::Arc;

use eframe::egui::{
    Color32, CornerRadius, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use pluto_core::forge::{self, Candidate, Label, Person};
use pluto_core::issues::cache::{Known, Read};
use pluto_core::issues::list::Candidates;
use pluto_core::issues::rights::{Move, Rights};
use pluto_core::issues::writes::{Changes, Settled, Write};
use pluto_core::issues::{Category, Detail, Summary};

use super::state_glyph;
use super::view::{Ask, Sheet, Tool};
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::forge::{
    Chosen, Line, Menu, Next, Notice, Outcome, Picked, Picker, Reader, Stock, Until, give_back,
    held, paint_icon, picks_wait,
};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// What may be sent now, and what became of what was.
#[derive(Clone, Copy)]
pub(super) struct Acts<'a> {
    /// The connection may write to a tracker, as far as the server said.
    pub allowed: bool,
    /// The last thing that was done is on its way, or not read yet.
    pub waits: bool,
    pub busy: Option<&'a Write>,
    /// What came of the last one when it was not done, and whether that is not known.
    pub told: Option<&'a Settled>,
    pub doubt: bool,
}

/// A small button that opens a list, and says what stands in it.
pub(super) struct Opens<'a> {
    pub id: Id,
    pub icon: Option<(&'a str, Color32)>,
    pub label: &'a str,
    /// What a screen reader calls it.
    pub name: &'a str,
    pub enabled: bool,
}

impl Opens<'_> {
    const HEIGHT: f32 = 24.0;

    /// Draws it on `line`; where it is when it was pressed, and its id.
    pub(super) fn show(&self, ui: &mut Ui, line: &mut Line) -> Option<(Rect, Id)> {
        let medium = font(12.0, Weight::Medium);
        let words = widgets::text_width(ui, self.label, medium.clone()).ceil();
        let icon = if self.icon.is_some() { 20.0 } else { 0.0 };
        let place = line.take(
            8.0 + icon + words + 1.0 + 4.0 + 12.0 + 7.0,
            Self::HEIGHT,
            8.0,
        )?;
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(self.id));
        let id = child.id().with("opens");
        // What waits for its own answer keeps the keyboard: Tab goes on from it.
        match (self.enabled, child.memory(|memory| memory.has_focus(id))) {
            (true, _) => {}
            (false, true) => child.multiply_opacity(0.5),
            (false, false) => child.disable(),
        }
        let response = child.interact(place, id, Sense::click());
        widgets::name_button(&response, self.name);
        let fill = match self.enabled && response.hovered() {
            true => theme::overlay(0.06),
            false => theme::control_surface(),
        };
        let border = Stroke::new(1.0, theme::input());
        let round = CornerRadius::same(6);
        child
            .painter()
            .rect(place, round, fill, border, StrokeKind::Inside);
        show_focus(&child, &response, place, 6);
        let mut inner = Line::new(place.shrink2(Vec2::new(7.0, 0.0)));
        if let Some((icon, tint)) = self.icon {
            inner.icon(&child, icon, 14.0, tint, 6.0);
        }
        if let Some(mark) = inner.take_right(12.0, 12.0, 4.0) {
            paint_icon(&child, "chevron-down", mark, theme::muted_foreground());
        }
        inner.text(&child, self.label, medium, theme::foreground(), 0.0);
        (self.enabled && response.clicked() && !held(ui)).then_some((place, id))
    }
}

/// What an issue is given from its repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Labels,
    Assignees,
}

impl Pick {
    /// What was picked is called.
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Labels => "labels",
            Self::Assignees => "people",
        }
    }

    /// What opens its list is called, and the list.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Labels => "Change labels",
            Self::Assignees => "Change assignees",
        }
    }
}

/// What the issue has of what is picked: by the names that the tracker knows, and as they show.
pub(super) struct Has<'a> {
    pub labels: (&'a [String], &'a [Label]),
    pub people: (&'a [String], &'a [Person]),
}

impl<'a> Has<'a> {
    fn of(detail: &'a Detail) -> Self {
        Self {
            labels: (&detail.label_names, &detail.summary.labels),
            people: (&detail.assignee_logins, &detail.summary.assignees),
        }
    }

    fn names(&self, pick: Pick) -> &'a [String] {
        match pick {
            Pick::Labels => self.labels.0,
            Pick::Assignees => self.people.0,
        }
    }
}

fn named<T: Clone>((names, shown): (&[String], &[T])) -> Vec<(String, T)> {
    names.iter().cloned().zip(shown.iter().cloned()).collect()
}

/// The list that labels or people are picked from.
pub(super) struct Picking {
    pub pick: Pick,
    picker: Picker,
    /// What it offers, and what that was worked out from: a repository may have thousands of
    /// labels.
    offered: Option<(Arc<Candidates>, Vec<String>, forge::Candidates)>,
}

impl Picking {
    pub(super) fn new(pick: Pick, anchor: Rect, back: Id) -> Self {
        Self {
            pick,
            picker: Picker::new(anchor, back),
            offered: None,
        }
    }

    /// Draws the list over the page; what changes once it closes.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        reader: &mut Reader<'_>,
        read: Option<&Read<Arc<Candidates>>>,
        connected: bool,
        has: &Has<'_>,
    ) -> Option<Changes> {
        let all = read.and_then(Read::value);
        if let Some(all) = all {
            let names = has.names(self.pick);
            let same = |(of, held, _): &(Arc<Candidates>, Vec<String>, _)| {
                Arc::ptr_eq(of, all) && held == names
            };
            if !self.offered.as_ref().is_some_and(same) {
                let offered = match self.pick {
                    Pick::Labels => all.labels_with(&named(has.labels)),
                    Pick::Assignees => all.people_with(&named(has.people)),
                };
                self.offered = Some((all.clone(), names.to_vec(), offered));
            }
        }
        let offered = self.offered.as_ref().map(|(.., offered)| offered);
        let people = self.pick == Pick::Assignees;
        let failure = match (connected, read.and_then(Read::failure), offered) {
            (false, ..) => Some("Not connected."),
            (true, Some(failure), _) => Some(failure.words()),
            (true, None, Some(offered)) if offered.all.is_empty() => Some(match people {
                true => "Nobody can be assigned here.",
                false => "This tracker has no labels.",
            }),
            _ => None,
        };
        let stock = Stock {
            title: self.pick.title(),
            hint: match people {
                true => "Search people",
                false => "Search labels",
            },
            all: offered,
            looked_for: "",
            waiting: read.is_none_or(Read::waiting),
            failure,
            searches: false,
            note: offered
                .is_some_and(|offered| offered.truncated)
                .then_some(match people {
                    true => "More people exist than are listed here.",
                    false => "More labels exist than are listed here.",
                }),
        };
        let Picked::Done(changed) = self.picker.show(ui, reader, &stock) else {
            return None;
        };
        let of = |held: bool| {
            let some = changed.iter().filter(|one: &&Candidate| one.held == held);
            some.map(|one| one.id.clone()).collect()
        };
        Some(Changes {
            add: of(false),
            remove: of(true),
        })
    }
}

/// What asks for the second press of a state that is not open.
fn confirms(to: &Move) -> String {
    match to.state.category {
        Category::Closed => "Confirm close?".to_owned(),
        _ => format!("Confirm {}?", to.state.name),
    }
}

impl<'a> Sheet<'a, '_> {
    /// Something can be sent now.
    pub(super) fn free(&self) -> bool {
        self.around.connected && self.around.acts.allowed && !self.around.acts.waits
    }

    /// What may be done to it from here, whether or not it can be now.
    pub(super) fn rights(&self) -> Option<&'a Rights> {
        let detail = self.detail().filter(|_| self.around.acts.allowed);
        detail.map(|detail| &detail.rights)
    }

    /// Where the issue stands: a button, where it can be moved from here.
    pub(super) fn standing(&mut self, ui: &mut Ui, line: &mut Line, issue: &Summary) {
        let (glyph, tone) = state_glyph(issue.state.standing());
        let name = &issue.state.name;
        if self.rights().is_none_or(|rights| rights.moves.is_empty()) {
            line.icon(ui, glyph, 14.0, tone, 6.0);
            line.text(ui, name, font(12.0, Weight::Medium), tone, 10.0);
            return;
        }
        let button = Opens {
            id: self.around.id.with("state"),
            icon: Some((glyph, tone)),
            label: match self.around.acts.busy {
                Some(going @ Write::Move(_)) => going.doing(),
                _ => name,
            },
            name: &format!("Issue state, {name}"),
            enabled: self.free(),
        };
        if let Some((place, id)) = button.show(ui, line) {
            let under = Pos2::new(place.left(), place.bottom() + 4.0);
            self.view.confirm.release();
            self.view.menu = match self.view.menu.take() {
                Some(_) => None,
                None => Some((Menu::onwards_from(under), id)),
            };
        }
    }

    /// The states that it can be moved to, over the page. One where it is no longer open takes two
    /// presses, as the closing of a pull request does.
    pub(super) fn states(&mut self, ui: &mut Ui) {
        let Some((mut menu, back)) = self.view.menu.take() else {
            return;
        };
        let moves = self.rights().map_or(&[][..], |rights| &rights.moves);
        if moves.is_empty() {
            return;
        }
        let free = self.free();
        let mut items = Vec::new();
        for to in moves {
            let waits = to.closes() && self.view.confirm.waits_for(ui, &to.name);
            let label = match waits {
                true => confirms(to),
                false => to.state.name.clone(),
            };
            items.push(Item {
                disabled: !free,
                ..Item::new(to.name.clone(), label)
            });
        }
        match menu.show(ui, &mut items) {
            Chosen::Nothing => self.view.menu = Some((menu, back)),
            Chosen::Closed => {
                self.view.confirm.release();
                // egui takes the keyboard from the button at the same key.
                if ui.input(|input| input.key_pressed(Key::Escape)) {
                    give_back(ui, back);
                }
            }
            Chosen::Item(name) => {
                let Some(to) = moves.iter().find(|to| to.name == name) else {
                    return;
                };
                if to.closes() && !self.view.confirm.press(ui, &name) {
                    self.view.menu = Some((menu, back));
                    return;
                }
                self.asks.push(Ask::Write(Write::Move(to.clone())));
            }
        }
    }

    /// What opens the list that a row is picked from, at its end.
    pub(super) fn pencil(&mut self, ui: &mut Ui, line: &mut Line, pick: Pick) {
        let Some(place) = line.take_right(24.0, 24.0, 6.0) else {
            return;
        };
        let id = self.around.id.with(("pick", pick.word()));
        let button = Tool {
            id,
            icon: "pencil",
            name: pick.title(),
            enabled: true,
            // Those picked before are sent first: the list would show it without them.
            waits: self.view.picks.iter().any(|(of, _)| *of == pick),
        };
        if let Some(button) = button.show(ui, place) {
            self.view.picker = Some(Picking::new(pick, place, button));
            self.asks.push(Ask::Look);
        }
    }

    /// The list that labels or people are picked from, over the page.
    pub(super) fn picker(&mut self, ui: &mut Ui) {
        let Some(mut picking) = self.view.picker.take() else {
            return;
        };
        let Some(detail) = self.detail() else {
            return;
        };
        let changes = picking.show(
            ui,
            self.reader,
            self.around.candidates,
            self.around.connected,
            &Has::of(detail),
        );
        match changes {
            None => self.view.picker = Some(picking),
            Some(changes) if changes == Changes::default() => {}
            Some(changes) => {
                let write = match picking.pick {
                    Pick::Labels => Write::Labels(changes),
                    Pick::Assignees => Write::Assignees(changes),
                };
                self.view.picks.push((picking.pick, write));
                // The next frame sends it (`send_picks`).
                ui.ctx().request_repaint();
            }
        }
    }

    /// What came of the last thing done, and what stands before the next.
    pub(super) fn outcomes(&mut self, ui: &mut Ui, width: f32) {
        let Acts {
            allowed,
            waits,
            told,
            doubt,
            ..
        } = self.around.acts;
        let id = self.around.id.with("outcome");
        let connected = self.around.connected;
        let top = ui.cursor().top();
        if let Some(settled) = told {
            let outcome = Outcome {
                told: settled.told(),
                refused: !settled.ending.is_unknown(),
                doubt,
                waits,
                connected,
                unreadable: self.known.is_some_and(Known::is_unreadable),
            };
            let next = outcome.show(ui, id.with("told"), width);
            self.asks.extend(next.map(|next| match next {
                Next::Dismiss => Ask::Dismiss,
                Next::Refresh => Ask::Refresh,
            }));
        }
        let picks: Vec<&str> = self.view.picks.iter().map(|(of, _)| of.word()).collect();
        let until = match connected {
            false => Until::Back,
            true if waits => Until::Over,
            true if told.is_some() => Until::Dismissed,
            true => Until::Read,
        };
        if picks_wait(ui, id.with("picks"), width, &picks, until) {
            self.view.picks.clear();
            self.view.asked = None;
        }
        let acts_on = |detail: &Detail| detail.rights != Rights::default();
        if !allowed && self.detail().is_some_and(acts_on) {
            let notice = Notice {
                icon: "info",
                color: theme::muted_foreground(),
                text: READS_ONLY,
                button: None,
            };
            ui.add_space(12.0);
            notice.show(ui, id.with("missing"), width);
        }
        if ui.cursor().top() > top {
            ui.add_space(8.0);
        }
    }
}

const READS_ONLY: &str =
    "This connection may only read. Pair this device again to act on an issue from here.";
