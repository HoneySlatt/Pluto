//! The list of issues (T3's `issueList.ts`, `issuesSearch.logic.ts` and `issueListPreferences.ts`):
//! what it is narrowed to, the pages of it that were read, and its rows by tracker.
//!
//! A repository can hold fifty thousand issues. The server gives the first ones of each repository
//! and a cursor for the rest; what is held is what was asked for, and it is laid out once for each
//! answer, never in a frame.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{Reference, Summary, UNREADABLE, same};
use crate::change_request::pull_request_host_of;
use crate::forge::{self, Label, Offer, Person, filled, instant, line_of, too_long, words};
use crate::model::Project;

/// How many issues of each repository a page has (`PAGE_SIZE`).
const PAGE: u32 = 50;
/// `ISSUE_LIST_MAX_EXCLUDED_PROJECTS`: rows of the projects past it are left out here.
const MOST_HIDDEN: usize = 1000;
/// How many labels a list may be narrowed to, and how long a word of a filter may be, in the units
/// of UTF-16 that the server counts; a login may be longer.
pub const MOST_LABELS: usize = 20;
const LONGEST: usize = 200;
const LONGEST_LOGIN: usize = 320;

words! {
    /// Which issues are listed (`IssueListState`).
    Which { All = "all", Open = "open", Closed = "closed" }
}
words! {
    /// Whose (`IssueInvolvement`).
    Whose { All = "all", Assigned = "assigned", Authored = "authored", Mentioned = "mentioned" }
}
words! {
    /// The date that orders them (`IssueListSort`), the newest first.
    Sort { Updated = "updated", Created = "created" }
}

/// What the list is narrowed to, which is remembered from one time to the next
/// (`IssueListPreferences`).
#[derive(Clone, Debug, PartialEq)]
pub struct Filters {
    pub which: Which,
    pub whose: Whose,
    pub sort: Sort,
    /// The projects left out, so that one added later shows.
    pub hidden: Vec<String>,
    pub host: Option<String>,
    pub query: String,
    pub labels: Vec<String>,
    pub assignee: Option<String>,
    /// What a later version saved beside.
    pub unread: Map<String, Value>,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            which: Which::Open,
            whose: Whose::All,
            sort: Sort::Updated,
            hidden: Vec::new(),
            host: None,
            query: String::new(),
            labels: Vec::new(),
            assignee: None,
            unread: Map::new(),
        }
    }
}

impl Filters {
    pub fn read(saved: &Value) -> Self {
        let normal = Self::default();
        let words = |name: &str| {
            let words = saved[name].as_array().into_iter().flatten();
            words.filter_map(filled).collect::<Vec<_>>()
        };
        Self {
            which: saved["status"].as_str().map_or(normal.which, Which::of),
            whose: saved["who"].as_str().map_or(normal.whose, Whose::of),
            sort: saved["order"].as_str().map_or(normal.sort, Sort::of),
            hidden: words("hideProjects"),
            host: filled(&saved["host"]),
            query: filled(&saved["q"]).unwrap_or_default(),
            labels: words("label"),
            assignee: filled(&saved["assignee"]),
            unread: super::unread(
                saved,
                &[
                    "status",
                    "who",
                    "order",
                    "hideProjects",
                    "host",
                    "q",
                    "label",
                    "assignee",
                ],
            ),
        }
    }

    pub fn save(&self) -> Value {
        let mut saved = self.unread.clone();
        let mut put = |name: &str, value: Value| {
            saved.insert(name.to_owned(), value);
        };
        put("status", json!(self.which.word()));
        put("who", json!(self.whose.word()));
        if self.sort != Sort::Updated {
            put("order", json!(self.sort.word()));
        }
        if !self.hidden.is_empty() {
            put("hideProjects", json!(self.hidden));
        }
        if let Some(host) = &self.host {
            put("host", json!(host));
        }
        if !self.query.is_empty() {
            put("q", json!(self.query));
        }
        if !self.labels.is_empty() {
            put("label", json!(self.labels));
        }
        if let Some(assignee) = &self.assignee {
            put("assignee", json!(assignee));
        }
        Value::Object(saved)
    }

    /// How many of the filters behind the one button narrow the list.
    pub fn count(&self) -> usize {
        usize::from(self.which != Which::Open)
            + usize::from(self.whose != Whose::All)
            + usize::from(!self.hidden.is_empty())
            + usize::from(self.assignee.is_some())
            + self.labels.len()
    }

    /// The payload of `issues.list`, its first page. A word that this version does not know, which
    /// a later one saved, narrows nothing: the server would refuse it.
    pub(super) fn payload(&self, projects: &[Project]) -> Value {
        let known = |word: &str, unknown: bool, normal: &str| match unknown {
            true => normal.to_owned(),
            false => word.to_owned(),
        };
        let which = known(
            self.which.word(),
            matches!(self.which, Which::Unknown(_)),
            "all",
        );
        let whose = known(
            self.whose.word(),
            matches!(self.whose, Whose::Unknown(_)),
            "all",
        );
        let mut payload = json!({"state": which, "involvement": whose, "limit": PAGE});
        if let Some(host) = &self.host {
            payload["host"] = json!(host);
        }
        let query = searched(&self.query);
        if !query.is_empty() {
            payload["query"] = json!(query);
        }
        if !self.labels.is_empty() {
            // An issue has every one of them, in whatever order they were chosen.
            let mut labels = self.labels.clone();
            labels.sort();
            labels.truncate(MOST_LABELS);
            payload["labels"] = json!(labels);
        }
        if let Some(assignee) = &self.assignee {
            payload["assignee"] = json!(assignee);
        }
        if self.sort == Sort::Created {
            payload["sort"] = json!("created");
        }
        // One that is no more is not named, once the projects are known.
        let hidden = self
            .hidden
            .iter()
            .filter(|id| projects.is_empty() || projects.iter().any(|one| one.id == **id))
            .take(MOST_HIDDEN)
            .collect::<Vec<_>>();
        if !hidden.is_empty() {
            payload["excludeProjectIds"] = json!(hidden);
        }
        payload
    }

    fn hides(&self, project: &str) -> bool {
        self.hidden.iter().any(|hidden| hidden == project)
    }

    /// Whether no project is left to list.
    pub fn hides_all(&self, projects: &[Project]) -> bool {
        // Most of the time there are fewer of them than projects, which is said at once.
        !projects.is_empty()
            && self.hidden.len() >= projects.len()
            && projects.iter().all(|project| self.hides(&project.id))
    }
}

/// The words of a search as they are sent (`issueSearchQuery`): the server takes two hundred units
/// of UTF-16.
fn searched(query: &str) -> String {
    let mut units = 0;
    let cut: String = query
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= LONGEST
        })
        .collect();
    cut.trim_end().to_owned()
}

/// A tracker that some projects are on (`IssueTrackerSummary`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tracker {
    pub kind: String,
    pub host: String,
    pub projects: u64,
    /// Its tool or its credentials are there; else `detail` may say what is missing.
    pub configured: bool,
    pub detail: Option<String>,
    /// It looks for words by itself.
    searches: bool,
    /// Its issues have labels, and people they are given to.
    pub labels: bool,
    pub assignees: bool,
    /// An issue can be created on it from here, and has templates to start from.
    pub creates: bool,
    pub templates: bool,
}

impl Tracker {
    fn read(value: &Value) -> Option<Self> {
        let can = |what: &str| value["capabilities"][what] == true;
        Some(Self {
            kind: filled(&value["tracker"])?,
            host: filled(&value["host"])?,
            projects: value["projectCount"].as_u64().unwrap_or(0),
            configured: value["configured"] == true,
            detail: Some(line_of(&value["detail"])).filter(|detail| !detail.is_empty()),
            searches: can("search"),
            labels: can("labels"),
            assignees: can("assignees"),
            creates: can("create"),
            templates: can("templates"),
        })
    }

    /// One that the answer does not name, though something in it is of this tracker. It is as good
    /// as the others: nobody said otherwise.
    fn unnamed(kind: &str, host: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            host: host.to_owned(),
            projects: 0,
            configured: true,
            detail: None,
            searches: true,
            labels: false,
            assignees: false,
            creates: false,
            templates: false,
        }
    }

    pub(super) fn is(&self, kind: &str, host: &str) -> bool {
        self.kind == kind && same(&self.host, host)
    }
}

/// A repository that has issues, and a project that reads it (`IssueScopeRef`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Scope {
    pub project: String,
    pub tracker: String,
    pub host: Option<String>,
    pub scope: String,
}

impl Scope {
    /// From the server, or from what `payload` saved.
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            project: filled(&value["projectId"])?,
            tracker: filled(&value["tracker"])?,
            host: filled(&value["host"]),
            scope: filled(&value["scope"])?,
        })
    }

    /// The repository of an issue.
    pub fn of(issue: &Reference) -> Self {
        Self {
            project: issue.project.clone(),
            tracker: issue.tracker.clone(),
            host: issue.host.clone(),
            scope: issue.scope.clone(),
        }
    }

    /// The issue called `key` in it.
    pub(super) fn issue(&self, key: String) -> Reference {
        Reference {
            project: self.project.clone(),
            tracker: self.tracker.clone(),
            host: self.host.clone(),
            scope: self.scope.clone(),
            key,
        }
    }

    /// Whether both are the same repository, whatever projects they are read through.
    pub fn same_place(&self, other: &Self) -> bool {
        self.issue(String::new())
            .same_place(&other.issue(String::new()))
    }

    pub fn payload(&self) -> Value {
        let mut payload = json!({
            "projectId": self.project,
            "tracker": self.tracker,
            "scope": self.scope,
        });
        if let Some(host) = &self.host {
            payload["host"] = json!(host);
        }
        payload
    }
}

/// A project whose issues could not be read, and why (`IssueListProjectError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    /// Empty when the server did not say it.
    project: String,
    pub title: String,
    pub message: String,
}

/// Where each repository carries on, by the name the server gives it: its host, a space, its path.
pub(super) type Cursors = BTreeMap<String, String>;

/// One answer of `issues.list`.
#[derive(Clone, Debug, Default)]
pub(super) struct Page {
    trackers: Vec<Tracker>,
    entries: Vec<Arc<Summary>>,
    /// The entries that this version cannot read.
    lost: usize,
    troubles: Vec<Trouble>,
    cursors: Cursors,
    /// `None` from a server that does not say them.
    scopes: Option<Vec<Scope>>,
}

impl Page {
    pub(super) fn read(value: &Value) -> Result<Self, String> {
        let list = |name: &str| value[name].as_array();
        let (Some(trackers), Some(entries)) = (list("trackers"), list("entries")) else {
            return Err(UNREADABLE.to_owned());
        };
        let read: Vec<_> = entries
            .iter()
            .filter_map(Summary::read)
            .map(Arc::new)
            .collect();
        let cursors = value["nextCursors"].as_object().into_iter().flatten();
        let troubles = list("errors").into_iter().flatten();
        Ok(Self {
            trackers: trackers.iter().filter_map(Tracker::read).collect(),
            lost: entries.len() - read.len(),
            entries: read,
            troubles: troubles
                .filter_map(|trouble| {
                    Some(Trouble {
                        project: filled(&trouble["projectId"]).unwrap_or_default(),
                        title: line_of(&trouble["projectTitle"]),
                        message: crate::forge::readable_failure(trouble["message"].as_str()?),
                    })
                })
                .collect(),
            cursors: cursors
                .filter_map(|(name, cursor)| Some((name.clone(), filled(cursor)?)))
                .collect(),
            scopes: list("scopes").map(|scopes| scopes.iter().filter_map(Scope::read).collect()),
        })
    }
}

/// The key of a row (`mergeIssueListPage`): a newer one takes its place.
type Place = (String, String, String, String);

fn place(issue: &Summary) -> Place {
    let of = &issue.reference;
    (
        of.project.clone(),
        of.host.as_deref().unwrap_or_default().to_lowercase(),
        of.scope.to_lowercase(),
        of.key.to_lowercase(),
    )
}

/// The pages of a list that were read, the later ones laid over the first (`HeldIssuePage`).
#[derive(Clone, Debug, Default)]
pub(super) struct Held {
    first: Page,
    entries: Vec<Arc<Summary>>,
    places: HashMap<Place, usize>,
    lost: usize,
    /// What the later pages could not read, beside the cursors they were asked with.
    more_troubles: Vec<(Vec<String>, Vec<Trouble>)>,
    cursors: Cursors,
    /// Why the page after each cursor could not be read, the last time.
    failures: HashMap<String, String>,
    /// How many pages were read after the first, by cursor.
    pub(super) depth: HashMap<String, u32>,
}

impl Held {
    pub(super) fn new(first: Page) -> Self {
        let mut held = Self {
            cursors: first.cursors.clone(),
            lost: first.lost,
            ..Self::default()
        };
        held.lay(&first.entries);
        held.first = first;
        held
    }

    fn lay(&mut self, entries: &[Arc<Summary>]) {
        for entry in entries {
            match self.places.entry(place(entry)) {
                std::collections::hash_map::Entry::Occupied(at) => {
                    self.entries[*at.get()] = entry.clone();
                }
                std::collections::hash_map::Entry::Vacant(at) => {
                    at.insert(self.entries.len());
                    self.entries.push(entry.clone());
                }
            }
        }
    }

    /// The cursors of one tracker's repositories: its "Load more" leaves the others where they are.
    pub(super) fn cursors_of(&self, host: &str) -> Cursors {
        let of = |name: &str| of_host(name, host);
        let cursors = self.cursors.iter().filter(|(name, _)| of(name));
        cursors
            .map(|(name, cursor)| (name.clone(), cursor.clone()))
            .collect()
    }

    /// The cursors that lead as deep as `depth` says, one page further.
    pub(super) fn cursors_to(&self, depth: &HashMap<String, u32>) -> Cursors {
        let reached = |name: &str| self.depth.get(name).copied().unwrap_or(0);
        let cursors = self.cursors.iter();
        cursors
            .filter(|(name, _)| depth.get(*name).is_some_and(|depth| reached(name) < *depth))
            .map(|(name, cursor)| (name.clone(), cursor.clone()))
            .collect()
    }

    /// The page after `asked` (`continueIssuePage`). A failure keeps the rows and says why; what an
    /// earlier page said of the same repositories is over.
    pub(super) fn carry_on(&mut self, asked: &Cursors, page: Result<Page, String>) {
        let page = match page {
            Ok(page) => page,
            Err(why) => {
                for name in asked.keys() {
                    self.failures.insert(name.clone(), why.clone());
                }
                return;
            }
        };
        self.lay(&page.entries);
        self.lost += page.lost;
        self.more_troubles
            .retain(|(names, _)| !names.iter().any(|name| asked.contains_key(name)));
        if !page.troubles.is_empty() {
            self.more_troubles
                .push((asked.keys().cloned().collect(), page.troubles));
        }
        for name in asked.keys() {
            self.cursors.remove(name);
            self.failures.remove(name);
            *self.depth.entry(name.clone()).or_default() += 1;
        }
        self.cursors.extend(page.cursors);
    }

    pub(super) fn trackers(&self) -> &[Tracker] {
        &self.first.trackers
    }

    /// The repositories whose labels and people narrow the list (`issueFilterScopes`), each once.
    /// The server names them all; the rows stand in for those an older one does not name.
    pub(super) fn scopes(&self, filters: &Filters) -> Vec<Scope> {
        let of_rows = || {
            let rows = self.entries.iter().map(|issue| &issue.reference);
            rows.map(Scope::of).collect()
        };
        let mut seen = HashSet::new();
        let mut scopes = self.first.scopes.clone().unwrap_or_else(of_rows);
        scopes.retain(|scope| {
            let host = scope.host.as_deref().unwrap_or_default().to_lowercase();
            let shown = filters.host.as_ref().is_none_or(|only| same(only, &host));
            let narrows = self.trackers().iter().any(|one| {
                one.is(&scope.tracker, &host) && one.configured && (one.labels || one.assignees)
            });
            shown
                && narrows
                && !filters.hides(&scope.project)
                && seen.insert((scope.tracker.clone(), host, scope.scope.to_lowercase()))
        });
        scopes
    }

    /// The repositories that the server named for this list.
    pub(super) fn named(&self) -> &[Scope] {
        self.first.scopes.as_deref().unwrap_or_default()
    }

    /// The rows by tracker (`groupIssues`), the newest first.
    pub(super) fn groups(&self, filters: &Filters, projects: &[Project]) -> Vec<Group> {
        let shown = |host: &str| filters.host.as_ref().is_none_or(|only| same(only, host));
        let mut groups: Vec<Group> = Vec::new();
        for tracker in self.trackers().iter().filter(|one| shown(&one.host)) {
            match groups
                .iter_mut()
                .find(|group| group.tracker.is(&tracker.kind, &tracker.host))
            {
                Some(group) if !group.tracker.configured => group.tracker = tracker.clone(),
                Some(_) => {}
                None => groups.push(Group::of(tracker.clone())),
            }
        }
        let needle = searched(&filters.query).to_lowercase();
        let mut listed = HashSet::new();
        for issue in &self.entries {
            let of = &issue.reference;
            let host = of.host.as_deref().unwrap_or_default();
            if filters.hides(&of.project) || !shown(host) {
                continue;
            }
            let at = groups
                .iter()
                .position(|group| group.tracker.is(&of.tracker, host));
            let at = at.unwrap_or_else(|| {
                // An issue is shown whatever the answer says of its tracker.
                groups.push(Group::of(Tracker::unnamed(&of.tracker, host)));
                groups.len() - 1
            });
            let group = &mut groups[at];
            // A tracker that cannot look for words is narrowed here instead.
            let found = needle.is_empty()
                || group.tracker.searches
                || issue.title.to_lowercase().contains(&needle)
                || issue.display_key.to_lowercase().contains(&needle);
            // Two projects on one repository list the same issue: the first keeps it.
            if found && (issue.url().is_empty() || listed.insert(issue.url())) {
                group.rows.push(issue.clone());
            }
        }
        let troubles = self
            .more_troubles
            .iter()
            .flat_map(|(_, troubles)| troubles)
            .chain(&self.first.troubles);
        for trouble in troubles.filter(|trouble| !filters.hides(&trouble.project)) {
            let project = projects.iter().find(|one| one.id == trouble.project);
            let identity = project.and_then(|one| one.repository_identity.as_ref());
            let own = identity.and_then(|identity| {
                let kind = identity["provider"].as_str()?;
                let host = pull_request_host_of(identity, kind);
                groups
                    .iter()
                    .position(|group| group.tracker.is(kind, &host))
            });
            if groups.is_empty() {
                // It is said all the same, under the name of no tracker.
                groups.push(Group::of(Tracker::unnamed("", "")));
            }
            let group = &mut groups[own.unwrap_or(0)];
            if !group.troubles.contains(trouble) {
                group.troubles.push(trouble.clone());
            }
        }
        let date = |issue: &Arc<Summary>| match filters.sort {
            Sort::Created => instant(&issue.created_at),
            _ => instant(&issue.updated_at),
        };
        for group in &mut groups {
            group.rows.sort_by_cached_key(|issue| Reverse(date(issue)));
            let host = group.tracker.host.clone();
            group.more = self.cursors.keys().any(|name| of_host(name, &host));
            let failed = |(name, _): &(&String, &String)| of_host(name, &host);
            group.failure = self
                .failures
                .iter()
                .find(failed)
                .map(|(_, why)| why.clone());
            let mut scopes = group.rows.iter().map(|issue| &issue.reference.scope);
            let first = scopes.next();
            group.scopes = first.is_some_and(|first| scopes.any(|scope| !same(first, scope)));
        }
        groups.sort_by_cached_key(|group| {
            (
                group.tracker.kind.clone(),
                group.tracker.host.to_lowercase(),
            )
        });
        groups
    }

    /// How many issues came that this version cannot read.
    pub(super) fn lost(&self) -> usize {
        self.lost
    }
}

/// Whether a cursor is of a repository on `host`.
fn of_host(name: &str, host: &str) -> bool {
    name.split_once(' ').is_some_and(|(of, _)| same(of, host))
}

/// The issues of one tracker; what could not be read when no tracker is known, whose `kind` is then
/// empty and which is the only one.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub tracker: Tracker,
    pub rows: Vec<Arc<Summary>>,
    pub troubles: Vec<Trouble>,
    /// The tracker has more of them than were read, and why the next ones could not be.
    pub more: bool,
    pub failure: Option<String>,
    /// They are of several repositories, which each row then names.
    pub scopes: bool,
}

impl Group {
    fn of(tracker: Tracker) -> Self {
        Self {
            tracker,
            rows: Vec::new(),
            troubles: Vec::new(),
            more: false,
            failure: None,
            scopes: false,
        }
    }
}

/// Someone whom an issue can be given to (`IssueAssigneeCandidate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Someone {
    /// Their login as it came: the one that shows may have been cut.
    pub login: String,
    /// What the tracker is sent for them, their login on most.
    pub id: String,
    pub person: Person,
}

/// The labels and the people of a repository, or of those that a list is of (`IssueCandidates`),
/// each once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidates {
    /// By the name that the tracker knows each by: the one that shows may have been cut.
    pub labels: Vec<(String, Label)>,
    pub people: Vec<Someone>,
    /// The trackers have more than they gave.
    pub truncated: bool,
}

impl Candidates {
    pub(super) fn read(value: &Value) -> Result<Self, String> {
        if !value["labels"].is_array() && !value["assignees"].is_array() {
            return Err(UNREADABLE.to_owned());
        }
        let labels = value["labels"].as_array().into_iter().flatten();
        let people = value["assignees"].as_array().into_iter().flatten();
        Ok(Self {
            labels: labels
                .filter_map(|label| {
                    let name = filled(&label["name"]).filter(|name| !too_long(name, LONGEST))?;
                    Some((name, Label::read_all(&json!([label])).pop()?))
                })
                .collect(),
            people: people
                .filter_map(|person| {
                    let login = filled(&person["login"]);
                    let login = login.filter(|login| !too_long(login, LONGEST_LOGIN))?;
                    Some(Someone {
                        id: filled(&person["id"]).unwrap_or_else(|| login.clone()),
                        person: Person::read(person)?,
                        login,
                    })
                })
                .collect(),
            truncated: value["truncated"] == true,
        })
    }

    pub(super) fn all<'a>(of: impl Iterator<Item = &'a Self>) -> Self {
        let mut labels = BTreeMap::new();
        let mut people = BTreeMap::new();
        let mut truncated = false;
        for one in of {
            truncated |= one.truncated;
            for (name, label) in &one.labels {
                labels
                    .entry((name.to_lowercase(), name.clone()))
                    .or_insert_with(|| (name.clone(), label.clone()));
            }
            for someone in &one.people {
                people
                    .entry((someone.login.to_lowercase(), someone.login.clone()))
                    .or_insert_with(|| someone.clone());
            }
        }
        Self {
            labels: labels.into_values().collect(),
            people: people.into_values().collect(),
            truncated,
        }
    }

    /// What a picker of labels offers: the ones that are `held` and that the repository does not
    /// name, then its own.
    pub fn labels_with(&self, held: &[(String, Label)]) -> forge::Candidates {
        let all = self.labels.iter().map(|(name, label)| (name, label));
        let held = held.iter().map(|(name, label)| (name, label));
        self.offered(held, all, |label| Offer::Label(label.clone()))
    }

    /// The same of the people it can be given to.
    pub fn people_with(&self, held: &[(String, Person)]) -> forge::Candidates {
        let all = self.people.iter().map(|one| (&one.login, &one.person));
        let held = held.iter().map(|(login, person)| (login, person));
        self.offered(held, all, |person| Offer::Person(person.clone()))
    }

    fn offered<'a, T: 'a>(
        &self,
        held: impl Iterator<Item = (&'a String, &'a T)> + Clone,
        all: impl Iterator<Item = (&'a String, &'a T)> + Clone,
        offer: impl Fn(&T) -> Offer,
    ) -> forge::Candidates {
        let own: HashSet<&String> = all.clone().map(|(id, _)| id).collect();
        let on: HashSet<&String> = held.clone().map(|(id, _)| id).collect();
        let others = held.filter(|(id, _)| !own.contains(id));
        forge::Candidates {
            all: others
                .chain(all)
                .map(|(id, what)| forge::Candidate {
                    id: id.clone(),
                    offer: offer(what),
                    held: on.contains(id),
                })
                .collect(),
            truncated: self.truncated,
        }
    }
}
