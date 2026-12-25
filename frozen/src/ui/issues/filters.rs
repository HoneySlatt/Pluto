//! The filters behind one button (`IssueListFilterPickers.tsx`): the state, whose, the projects, the
//! labels and the assignee. T3 opens a second menu beside the first; here the second takes the
//! place of the first, which the keyboard and a narrow window follow as well.

use std::sync::Arc;

use eframe::egui::{Id, Rect, Ui};
use pluto_core::forge::humanized;
use pluto_core::issues::cache::Cache;
use pluto_core::issues::list::{Candidates, Filters, MOST_LABELS, Someone, Which, Whose};
use pluto_core::model::Project;

use crate::ui::forge::{Choice, Choices, Choosing, Chose};

/// More projects than this are searched (`PROJECT_SEARCH_THRESHOLD`).
const SEARCHED: usize = 8;

const WHICH: [(Which, &str); 3] = [
    (Which::Open, "Open"),
    (Which::Closed, "Closed"),
    (Which::All, "All"),
];
const WHOSE: [(Whose, &str); 4] = [
    (Whose::All, "Everyone"),
    (Whose::Assigned, "Assigned to me"),
    (Whose::Authored, "Opened by me"),
    (Whose::Mentioned, "Mentioning me"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Filters,
    State,
    Involvement,
    Projects,
    Labels,
    Assignee,
}

impl List {
    fn title(self) -> &'static str {
        match self {
            Self::Filters => "Filters",
            Self::State => "State",
            Self::Involvement => "Involvement",
            Self::Projects => "Projects",
            Self::Labels => "Labels",
            Self::Assignee => "Assignee",
        }
    }
}

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
enum Pick {
    Go(List),
    Which(Which),
    Whose(Whose),
    EveryProject,
    Project(String),
    Label(String),
    Assignee(Option<String>),
}

pub(super) struct FiltersMenu {
    pub choices: Choices,
    list: List,
    /// The rows, worked out when what they are made of changes and not at each frame: a tracker may
    /// have thousands of labels.
    rows: Vec<Choice>,
    picks: Vec<Pick>,
    made_of: Option<(Filters, Arc<Candidates>)>,
}

/// What became of the menu.
pub(super) enum Filtered {
    Nothing,
    Closed,
    By(Box<Filters>),
}

fn word_of<T: PartialEq>(all: &[(T, &'static str)], one: &T, own: &str) -> String {
    let known = all.iter().find(|(other, _)| other == one);
    known.map_or_else(|| humanized(own), |(_, word)| (*word).to_owned())
}

fn or(text: &str, other: &str) -> String {
    match text.is_empty() {
        true => other.to_owned(),
        false => text.to_owned(),
    }
}

impl FiltersMenu {
    pub(super) fn under(anchor: Rect, back: Id) -> Self {
        Self {
            choices: Choices::under(anchor, back),
            list: List::Filters,
            rows: Vec::new(),
            picks: Vec::new(),
            made_of: None,
        }
    }

    fn go(&mut self, list: List) {
        // Back in the first list, at the row that led to the other one.
        let from = Pick::Go(self.list);
        self.list = list;
        self.made_of = None;
        let cursor = match list {
            List::Filters => FIRST.iter().position(|one| Pick::Go(*one) == from),
            _ => None,
        };
        self.choices.turn(cursor.unwrap_or(0));
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        cache: &Cache,
        projects: &[Project],
    ) -> Option<Filtered> {
        let filters = cache.filters();
        let candidates = cache.candidates();
        let same =
            |(of, all): &(Filters, Arc<Candidates>)| of == filters && Arc::ptr_eq(all, candidates);
        if !self.made_of.as_ref().is_some_and(same) {
            let first = self.made_of.is_none();
            self.make(filters, candidates, projects);
            self.made_of = Some((filters.clone(), candidates.clone()));
            if first && matches!(self.list, List::State | List::Involvement) {
                // One of them stands: the arrows start there.
                let on = self.rows.iter().position(|row| row.on == Some(true));
                self.choices.start_at(on.unwrap_or(0));
            }
        }
        let (waiting, failed) = cache.candidates_state();
        let note = self.note(waiting, failed, candidates.truncated);
        let hint = match self.list {
            List::Projects if projects.len() > SEARCHED => Some("Search projects"),
            List::Labels => Some("Search labels"),
            List::Assignee => Some("Search people"),
            _ => None,
        };
        let offer = Choosing {
            title: self.list.title(),
            hint,
            nested: self.list != List::Filters,
            rows: &self.rows,
            note,
        };
        Some(match self.choices.show(ui, &offer) {
            Chose::Nothing => Filtered::Nothing,
            Chose::Closed => Filtered::Closed,
            Chose::Typed => {
                self.made_of = None;
                ui.ctx().request_repaint();
                Filtered::Nothing
            }
            Chose::Back => {
                self.go(List::Filters);
                ui.ctx().request_repaint();
                Filtered::Nothing
            }
            Chose::Row(row) => {
                ui.ctx().request_repaint();
                let pick = self.picks.get(row)?.clone();
                self.pick(pick, filters, projects)
            }
        })
    }

    fn pick(&mut self, pick: Pick, filters: &Filters, projects: &[Project]) -> Filtered {
        let mut by = filters.clone();
        let toggle = |all: &mut Vec<String>, one: String| match all.iter().position(|o| *o == one) {
            Some(at) => {
                all.remove(at);
            }
            None => all.push(one),
        };
        match pick {
            Pick::Go(list) => {
                self.go(list);
                return Filtered::Nothing;
            }
            Pick::Which(which) => by.which = which,
            Pick::Whose(whose) => by.whose = whose,
            Pick::EveryProject => {
                by.hidden = match by.hidden.is_empty() {
                    true => projects.iter().map(|one| one.id.clone()).collect(),
                    false => Vec::new(),
                };
            }
            Pick::Project(id) => toggle(&mut by.hidden, id),
            Pick::Label(name) => toggle(&mut by.labels, name),
            Pick::Assignee(login) => by.assignee = login,
        }
        Filtered::By(Box::new(by))
    }

    fn note(&self, waiting: bool, failed: bool, truncated: bool) -> Option<&'static str> {
        let people = match self.list {
            List::Labels => false,
            List::Assignee => true,
            List::Projects if self.rows.len() < 2 => return Some("No matching projects."),
            _ => return None,
        };
        // "Anyone" is no one found.
        let none = self.rows.len() <= usize::from(people && self.choices.query().is_empty());
        Some(match (none, people) {
            (true, _) if waiting => "Loading\u{2026}",
            (_, false) if failed => "The labels could not be read",
            (_, true) if failed => "The people could not be read",
            (true, false) => "No labels found",
            (true, true) => "No people found",
            (false, false) if truncated => "More labels exist than are listed here.",
            (false, true) if truncated => "More people exist than are listed here.",
            _ => return None,
        })
    }

    /// The rows of the list that shows, narrowed to the words searched.
    fn make(&mut self, filters: &Filters, candidates: &Candidates, projects: &[Project]) {
        self.rows.clear();
        self.picks.clear();
        let needle = self.choices.query().trim().to_lowercase();
        let found = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
        let mut add = |pick: Pick, row: Choice| {
            self.picks.push(pick);
            self.rows.push(row);
        };
        let one = |name: &str, on: bool| Choice {
            name: name.to_owned(),
            on: Some(on),
            ..Choice::default()
        };
        match self.list {
            List::Filters => {
                for list in FIRST {
                    let about = match list {
                        List::State => word_of(&WHICH, &filters.which, filters.which.word()),
                        List::Involvement => word_of(&WHOSE, &filters.whose, filters.whose.word()),
                        List::Projects => match filters.hidden.len() {
                            0 => "All projects".to_owned(),
                            hidden => format!("{hidden} hidden"),
                        },
                        List::Labels => match &filters.labels[..] {
                            [] => "Any".to_owned(),
                            [one] => pluto_core::forge::one_line(one),
                            all => format!("{} labels", all.len()),
                        },
                        _ => {
                            let own = filters.assignee.as_deref().unwrap_or_default();
                            or(&pluto_core::forge::one_line(own), "Anyone")
                        }
                    };
                    let row = Choice {
                        name: list.title().to_owned(),
                        about,
                        leads: true,
                        ..Choice::default()
                    };
                    add(Pick::Go(list), row);
                }
            }
            List::State => {
                for (which, word) in WHICH {
                    let on = which == filters.which;
                    add(Pick::Which(which), one(word, on));
                }
            }
            List::Involvement => {
                for (whose, word) in WHOSE {
                    let on = whose == filters.whose;
                    add(Pick::Whose(whose), one(word, on));
                }
            }
            List::Projects => {
                add(
                    Pick::EveryProject,
                    one("Show all", filters.hidden.is_empty()),
                );
                for project in projects.iter().filter(|project| found(&project.title)) {
                    let shown = !filters.hidden.contains(&project.id);
                    add(
                        Pick::Project(project.id.clone()),
                        one(&project.title, shown),
                    );
                }
            }
            List::Labels => {
                let full = filters.labels.len() >= MOST_LABELS;
                let known = |name: &String| candidates.labels.iter().any(|(own, _)| own == name);
                // One that is chosen and no longer offered can still be seen and taken away.
                for name in filters.labels.iter().filter(|name| !known(name)) {
                    if found(name) {
                        let mut row = one(&pluto_core::forge::one_line(name), true);
                        row.color = Some(None);
                        add(Pick::Label(name.clone()), row);
                    }
                }
                for (name, label) in &candidates.labels {
                    if !found(name) && !label.description.as_deref().is_some_and(found) {
                        continue;
                    }
                    let on = filters.labels.contains(name);
                    let mut row = one(&label.name, on);
                    row.color = Some(label.color);
                    row.disabled = full && !on;
                    add(Pick::Label(name.clone()), row);
                }
            }
            List::Assignee => {
                if needle.is_empty() {
                    add(
                        Pick::Assignee(None),
                        one("Anyone", filters.assignee.is_none()),
                    );
                }
                let own = filters.assignee.as_deref();
                let known = |login: &str| candidates.people.iter().any(|one| one.login == login);
                if let Some(login) = own.filter(|login| !known(login) && found(login)) {
                    let row = one(&pluto_core::forge::one_line(login), true);
                    add(Pick::Assignee(Some(login.to_owned())), row);
                }
                for Someone { login, person, .. } in &candidates.people {
                    if !found(login) && !person.name.as_deref().is_some_and(found) {
                        continue;
                    }
                    let mut row = one(&person.login, own == Some(login));
                    row.about = person.name.clone().unwrap_or_default();
                    add(Pick::Assignee(Some(login.clone())), row);
                }
            }
        }
    }
}

/// The filters in their order.
const FIRST: [List; 5] = [
    List::State,
    List::Involvement,
    List::Projects,
    List::Labels,
    List::Assignee,
];
