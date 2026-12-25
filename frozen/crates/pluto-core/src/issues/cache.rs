//! What the client has read of issues, for every place that shows one: the list, an issue opened,
//! and the rows of the issues that a thread names. It says what to ask and when, and asks one thing
//! once at a time; the interface sends the requests, tells it the time, and says what is on screen.
//!
//! Nothing is asked for what is not on screen, and nothing again because time passes: a thing is
//! read when it shows, when the owner asks, and when the server says that it changed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::conversation::Conversation;
use super::list::{Candidates, Cursors, Filters, Group, Held, Page, Scope, Tracker};
use super::places::Place;
use super::templates::Templates;
use super::writes::Unread;
use super::{Comments, Detail, Failure, LinkedThread, Offers, Reference, Summary, standings};
use crate::model::Project;
use crate::protocol::UNKNOWN_REQUEST;

/// Past it, what shows again is read again (`staleTimeMs`).
const STALE: Duration = Duration::from_secs(30);
/// The same for what the list can be narrowed by.
const CANDIDATES_STALE: Duration = Duration::from_secs(60);
/// How many issues opened are kept: past it, the one seen the longest ago makes room for the next.
const KEPT: usize = 16;
/// How many issues of the threads' rows are kept: past it, those whose rows are off screen all go
/// at once, and those on screen stay, however many.
const KEPT_LINKS: usize = 256;
/// How many requests of one kind are on their way at once, of those that are one for each
/// repository or for each issue.
const AT_ONCE: usize = 6;

/// What starts the key of a request of the cache's.
pub const KEY: &str = "issues:";

/// A request to send. The answer comes back with its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub key: String,
    pub method: &'static str,
    pub payload: Value,
}

/// One thing read from the server.
#[derive(Debug)]
pub struct Read<T> {
    value: Option<T>,
    failure: Option<Failure>,
    /// When the last request left, and when the last answer came.
    asked: Option<Instant>,
    answered: Option<Instant>,
    waiting: bool,
    /// What was read is known to have changed since it was asked.
    stale: bool,
}

impl<T> Default for Read<T> {
    fn default() -> Self {
        Self {
            value: None,
            failure: None,
            asked: None,
            answered: None,
            waiting: false,
            stale: false,
        }
    }
}

impl<T> Read<T> {
    /// What was last read, which a later failure does not take away.
    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// Why the last read failed; `None` once one succeeds.
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// Whether to ask now. `arriving`: it was not on screen before.
    fn is_due(&self, arriving: bool, limit: Duration, now: Instant) -> bool {
        if self.waiting {
            return false;
        }
        let Some(answered) = self.answered else {
            return true;
        };
        if self.stale {
            return true;
        }
        // Asking an older server again changes nothing.
        let old = now.saturating_duration_since(answered) >= limit;
        arriving && self.failure != Some(Failure::OldServer) && (old || self.failure.is_some())
    }

    fn sent(&mut self, now: Instant) {
        self.asked = Some(now);
        self.waiting = true;
        self.stale = false;
    }

    fn settle(&mut self, result: Result<T, Failure>, now: Instant) {
        self.waiting = false;
        self.answered = Some(now);
        match result {
            Ok(value) => {
                self.value = Some(value);
                self.failure = None;
            }
            Err(failure) => self.failure = Some(failure),
        }
    }

    /// The connection is gone, and with it what was on its way. The server that comes back may
    /// have been brought up to date, or its tools set up: what failed is asked again.
    fn lost(&mut self) {
        self.stale |= self.waiting || self.failure.is_some();
        self.waiting = false;
    }
}

/// What is known of an issue that was opened.
#[derive(Debug)]
pub struct Known {
    pub reference: Reference,
    pub detail: Read<Arc<Detail>>,
    pub threads: Read<Arc<Vec<LinkedThread>>>,
    pub conversation: Conversation,
    /// When the request left whose answer `detail` is.
    read_at: Option<Instant>,
    /// The same, when that request was for the tracker itself: the server keeps what it read.
    fresh_at: Option<Instant>,
    /// Nobody knows what was done to it: it is read from its tracker itself, by a request that
    /// leaves after this.
    doubted: Option<Instant>,
    /// What the list said of it, to show before the rest comes.
    listed: Option<Arc<Summary>>,
    seen: Instant,
}

impl Known {
    /// Whether what a write left to be read was, by a request that left after it. What was done is
    /// over once the server answered, even that the issue cannot be read: the page says so, and
    /// offers to try again. A doubt stays until it was read. A change of the labels or the people
    /// waits for more than this (`is_fresh`).
    pub fn has_read(&self, unread: &Unread) -> bool {
        let read = self.read_at.is_some_and(|at| at >= unread.since);
        let answered = self.detail.asked.is_some_and(|at| at >= unread.since);
        match unread.doubt {
            true => self.doubted.is_none() && read,
            false => read || answered && self.is_unreadable(),
        }
    }

    /// Whether the issue is as its tracker had it at the last request, as far as this client knows.
    pub fn is_current(&self) -> bool {
        self.detail.failure.is_none() && !self.detail.waiting && !self.detail.stale
    }

    /// Whether it is as its tracker itself said to a request that left after `since`. The labels
    /// and the people are sent back whole: made to an older read, a change of them would undo what
    /// somebody else did meanwhile.
    pub fn is_fresh(&self, since: Instant) -> bool {
        self.is_current() && self.fresh_at.is_some_and(|at| at >= since)
    }

    /// Whether the last read of it failed, and no other is on its way or about to be.
    pub fn is_unreadable(&self) -> bool {
        self.detail.failure.is_some() && !self.detail.waiting && !self.detail.stale
    }

    /// Lets go of the comments posted from here that were read since, by an answer that left after
    /// they were.
    fn look_for_posted(&mut self) {
        if self.is_current() {
            self.conversation.look_for_posted();
        }
    }

    /// What its row or its page last said.
    pub fn summary(&self) -> Option<&Summary> {
        match self.detail.value() {
            Some(detail) => Some(&detail.summary),
            None => self.listed.as_deref(),
        }
    }
}

/// How an issue that a thread names stands, for its row.
#[derive(Debug, Default)]
struct Linked {
    read: Read<Option<Arc<Summary>>>,
    on_screen: bool,
}

/// What is on screen.
#[derive(Clone, Copy, Default)]
pub struct Screen<'a> {
    pub list: bool,
    pub issue: Option<&'a Reference>,
    /// The issues of a thread whose rows show.
    pub links: &'a [Reference],
    /// The filters' menu is open.
    pub filters: bool,
    /// The repository whose labels and people are picked from.
    pub picked_from: Option<&'a Scope>,
    /// The one that a new issue is written for.
    pub written_for: Option<&'a Scope>,
    /// The window is not the one that is used: what the server tells waits until it is.
    pub away: bool,
    pub projects: &'a [Project],
}

/// What a request on its way is for.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    First {
        refresh: bool,
    },
    /// The page after these cursors: of a tracker whose next page was asked for, or, when `deep`,
    /// of a list that is read again as far as it was.
    More {
        asked: Cursors,
        deep: bool,
    },
    Detail {
        issue: Reference,
        refresh: bool,
    },
    Threads(Reference),
    Comments {
        issue: Reference,
        cursor: String,
    },
    Standings {
        issues: Vec<Reference>,
        payload: Value,
    },
    Candidates(Scope),
    Templates(Scope),
}

impl Part {
    fn method(&self) -> &'static str {
        match self {
            Self::First { .. } | Self::More { .. } => "issues.list",
            Self::Detail { .. } => "issues.detail",
            Self::Threads(_) => "issues.linkedThreads",
            Self::Comments { .. } => "issues.comments",
            Self::Standings { payload, .. } if payload["keys"].is_array() => "issues.summaries",
            Self::Standings { .. } => "issues.detail",
            Self::Candidates(_) => "issues.candidates",
            Self::Templates(_) => "issues.templates",
        }
    }
}

/// The list: the pages read, and where its reading is.
#[derive(Debug, Default)]
struct List {
    /// Its first page. The rows are in `held`.
    first: Read<()>,
    held: Option<Held>,
    /// A newer first page came, under which the pages that were read after the older one are read
    /// again; until then the older rows stay (`rereadIssuePage`).
    rereading: Option<(Held, HashMap<String, u32>)>,
    /// The host whose next page is on its way.
    loading: Option<String>,
    /// The server told of a change since the first page was asked.
    changed: bool,
    on_screen: bool,
}

/// The labels and the people that the list can be narrowed by, and those to give to an issue.
#[derive(Debug, Default)]
struct Narrowing {
    /// The repositories that the list is of.
    scopes: Vec<Scope>,
    read: HashMap<Scope, Read<Arc<Candidates>>>,
    all: Arc<Candidates>,
    on_screen: bool,
    /// The repository whose own are picked from.
    picked_from: Option<Scope>,
}

#[derive(Debug, Default)]
pub struct Cache {
    filters: Filters,
    list: List,
    /// The rows of what is held, laid out once for each answer.
    groups: Option<Arc<Vec<Group>>>,
    /// The trackers that the last answer named, which stay while another list is read.
    trackers: Vec<Tracker>,
    /// Where a new issue can go: there may be hundreds of projects, and a frame asks for it twice.
    places: Option<Arc<Vec<Place>>>,
    narrowing: Narrowing,
    /// Those of the repository that a new issue was last written for.
    templates: Option<(Scope, Read<Arc<Templates>>)>,
    known: Vec<Known>,
    opened: Option<Reference>,
    /// By project and place.
    links: HashMap<String, Linked>,
    /// A serial is never given twice: the answer to one that was forgotten meets nothing.
    asked: HashMap<u64, Part>,
    serial: u64,
    /// The methods this server does not have.
    missing: HashSet<&'static str>,
    /// When the server was asked to tell which threads are linked, until its first word of it.
    followed: Option<Instant>,
}

fn link_key(issue: &Reference) -> String {
    let host = issue.host.as_deref().unwrap_or_default();
    let place = format!("{host}\0{}\0{}", issue.scope, issue.key).to_lowercase();
    format!("{}\0{}\0{place}", issue.project, issue.tracker)
}

impl Cache {
    // What is on screen.

    /// What to ask for what is on screen, to be called as often as wished.
    pub fn look(&mut self, screen: Screen<'_>, offers: Offers, now: Instant) -> Vec<Request> {
        if !offers.issues {
            return Vec::new();
        }
        let mut due = Vec::new();
        self.look_at_list(screen, now, &mut due);
        self.look_at_filters(screen, now, &mut due);
        self.look_at_writing(screen, now, &mut due);
        self.look_at_issue(screen, offers, now, &mut due);
        self.look_at_links(screen, offers, now, &mut due);
        due.into_iter()
            .filter_map(|part| self.ask(part, screen.projects, now))
            .collect()
    }

    fn look_at_list(&mut self, screen: Screen<'_>, now: Instant, due: &mut Vec<Part>) {
        let arriving = screen.list && !self.list.on_screen;
        self.list.on_screen = screen.list;
        if !screen.list || self.filters.hides_all(screen.projects) {
            // There is no list to read again.
            self.list.changed = false;
            return;
        }
        let told = !screen.away && self.next(now) == Some(Duration::ZERO);
        if told || self.list.first.is_due(arriving, STALE, now) {
            due.push(Part::First { refresh: false });
            return;
        }
        let on_its_way = |part: &Part| matches!(part, Part::More { deep: true, .. });
        if let Some((held, depth)) = &self.list.rereading
            && !self.asked.values().any(on_its_way)
        {
            let asked = held.cursors_to(depth);
            due.push(Part::More { asked, deep: true });
        }
    }

    /// How long until the list is read again for what the server told; `None` when it told nothing.
    /// It speaks each time an agent works on a thread that names an issue, and the server asks the
    /// trackers for each list anew: one is `STALE` before it makes way for the next.
    pub fn next(&self, now: Instant) -> Option<Duration> {
        let List { first, changed, .. } = &self.list;
        let answered = first.answered.filter(|_| *changed && !self.reading())?;
        (self.list.on_screen && first.failure != Some(Failure::OldServer))
            .then(|| STALE.saturating_sub(now.saturating_duration_since(answered)))
    }

    fn look_at_filters(&mut self, screen: Screen<'_>, now: Instant, due: &mut Vec<Part>) {
        let arriving = screen.filters && !self.narrowing.on_screen;
        self.narrowing.on_screen = screen.filters;
        if !screen.filters {
            return;
        }
        if arriving {
            // What was read when they last showed is read again as a whole or not at all.
            for read in self.narrowing.read.values_mut() {
                read.stale |= read.is_due(true, CANDIDATES_STALE, now);
            }
        }
        let read = &self.narrowing.read;
        let free = AT_ONCE.saturating_sub(read.values().filter(|read| read.waiting).count());
        let unread = self.narrowing.scopes.iter().filter(|scope| {
            read.get(*scope)
                .is_none_or(|read| read.is_due(false, CANDIDATES_STALE, now))
        });
        due.extend(unread.take(free).cloned().map(Part::Candidates));
    }

    /// What can be given to an issue, and what a new one can start from.
    fn look_at_writing(&mut self, screen: Screen<'_>, now: Instant, due: &mut Vec<Part>) {
        let arriving = self.narrowing.picked_from.as_ref() != screen.picked_from;
        if arriving {
            self.narrowing.picked_from = screen.picked_from.cloned();
        }
        if let Some(scope) = screen.picked_from {
            let read = self.narrowing.read.get(scope);
            let part = Part::Candidates(scope.clone());
            // The filters' menu may be asking for the same.
            if read.is_none_or(|read| read.is_due(arriving, CANDIDATES_STALE, now))
                && !due.contains(&part)
            {
                due.push(part);
            }
        }
        let Some(scope) = screen.written_for else {
            return;
        };
        let held = self.templates.as_ref();
        // They seldom change: the ones of this repository serve until another is written for.
        if held.is_none_or(|(of, read)| of != scope || read.is_due(false, STALE, now)) {
            due.push(Part::Templates(scope.clone()));
        }
    }

    fn look_at_issue(
        &mut self,
        screen: Screen<'_>,
        offers: Offers,
        now: Instant,
        due: &mut Vec<Part>,
    ) {
        let Some(issue) = screen.issue else {
            self.opened = None;
            return;
        };
        let arriving = self.opened.as_ref() != Some(issue);
        if arriving {
            self.opened = Some(issue.clone());
        }
        let known = self.place(issue, now);
        known.seen = now;
        if known.detail.is_due(arriving, STALE, now) {
            due.push(Part::Detail {
                issue: issue.clone(),
                refresh: known.doubted.is_some(),
            });
        } else if !known.detail.waiting
            && let Some(cursor) = known.conversation.due()
        {
            due.push(Part::Comments {
                issue: issue.clone(),
                cursor,
            });
        }
        let waits = screen.away && known.threads.answered.is_some();
        // A link names its host: nothing could be asked of an issue without one.
        if offers.threads
            && issue.host.is_some()
            && !waits
            && known.threads.is_due(arriving, Duration::ZERO, now)
        {
            due.push(Part::Threads(issue.clone()));
        }
    }

    fn look_at_links(
        &mut self,
        screen: Screen<'_>,
        offers: Offers,
        now: Instant,
        due: &mut Vec<Part>,
    ) {
        let on_its_way = |part: &&Part| matches!(part, Part::Standings { .. });
        let mut free = AT_ONCE.saturating_sub(self.asked.values().filter(on_its_way).count());
        if screen.links.is_empty() && self.links.is_empty() {
            return;
        }
        let keys: Vec<String> = screen.links.iter().map(link_key).collect();
        let mut unread = Vec::new();
        for (key, issue) in keys.iter().zip(screen.links) {
            let linked = self.links.entry(key.clone()).or_default();
            let arriving = !std::mem::replace(&mut linked.on_screen, true);
            // It is asked once there is room for it, whenever that is.
            linked.read.stale |= linked.read.is_due(arriving, STALE, now);
            if linked.read.stale {
                unread.push(issue.clone());
            }
        }
        for (issues, payload) in standings(unread, offers) {
            if free == 0 {
                break;
            }
            free -= 1;
            due.push(Part::Standings { issues, payload });
        }
        if self
            .links
            .values()
            .filter(|linked| linked.on_screen)
            .count()
            > keys.len()
        {
            let keys: HashSet<&String> = keys.iter().collect();
            for (key, linked) in &mut self.links {
                linked.on_screen = keys.contains(key);
            }
        }
        if self.links.len() > KEPT_LINKS {
            self.links.retain(|_, linked| linked.on_screen);
        }
    }

    /// The place of an issue, which is made when there is none. The one seen the longest ago leaves
    /// it.
    fn place(&mut self, issue: &Reference, now: Instant) -> &mut Known {
        let place = self.known.iter().position(|one| one.reference == *issue);
        let place = place.unwrap_or_else(|| {
            let oldest = self
                .known
                .iter()
                .enumerate()
                .min_by_key(|(_, one)| one.seen);
            if self.known.len() >= KEPT
                && let Some((oldest, _)) = oldest
            {
                self.known.swap_remove(oldest);
            }
            self.known.push(Known {
                reference: issue.clone(),
                detail: Read::default(),
                threads: Read::default(),
                conversation: Conversation::default(),
                read_at: None,
                fresh_at: None,
                doubted: None,
                listed: None,
                seen: now,
            });
            self.known.len() - 1
        });
        &mut self.known[place]
    }

    // What the owner asks for.

    pub fn filters(&self) -> &Filters {
        &self.filters
    }

    /// Another list: nothing of the one before is of it.
    pub fn narrow(&mut self, filters: Filters) {
        if filters == self.filters {
            return;
        }
        self.filters = filters;
        self.list = List {
            on_screen: self.list.on_screen,
            ..List::default()
        };
        self.groups = None;
        self.asked
            .retain(|_, part| !matches!(part, Part::First { .. } | Part::More { .. }));
    }

    /// Reads the list again, the trackers' side included.
    pub fn refresh(&mut self, projects: &[Project], now: Instant) -> Option<Request> {
        let idle = !self.reading() && !self.filters.hides_all(projects);
        idle.then(|| self.ask(Part::First { refresh: true }, projects, now))?
    }

    /// The next issues of one tracker.
    pub fn load_more(&mut self, host: &str, projects: &[Project], now: Instant) -> Option<Request> {
        if self.reading() || self.list.loading.is_some() {
            return None;
        }
        let asked = self.list.held.as_ref()?.cursors_of(host);
        if asked.is_empty() {
            return None;
        }
        self.list.loading = Some(host.to_owned());
        self.ask(Part::More { asked, deep: false }, projects, now)
    }

    /// An issue is about to show; `listed` is its row, when it has one.
    pub fn open(&mut self, issue: &Reference, listed: Option<Arc<Summary>>, now: Instant) {
        let known = self.place(issue, now);
        known.seen = now;
        if listed.is_some() {
            known.listed = listed;
        }
    }

    /// Reads an issue again from its tracker.
    pub fn refresh_issue(&mut self, issue: &Reference, now: Instant) -> Option<Request> {
        if self.known(issue)?.detail.waiting {
            return None;
        }
        let part = Part::Detail {
            issue: issue.clone(),
            refresh: true,
        };
        self.ask(part, &[], now)
    }

    /// The next comments of an issue.
    pub fn load_comments(&mut self, issue: &Reference, now: Instant) -> Option<Request> {
        let known = self.known(issue)?;
        // They are asked under the answer that is on its way, which has another cursor.
        let cursor = known
            .conversation
            .next()
            .filter(|_| !known.detail.waiting)?;
        let issue = issue.clone();
        self.ask(Part::Comments { issue, cursor }, &[], now)
    }

    /// The labels and the people of a repository, read again.
    pub fn refresh_candidates(&mut self, scope: &Scope) {
        if let Some(read) = self.narrowing.read.get_mut(scope) {
            read.stale |= !read.waiting;
        }
    }

    /// The same of what a new issue can start from.
    pub fn refresh_templates(&mut self) {
        if let Some((_, read)) = &mut self.templates {
            read.stale |= !read.waiting;
        }
    }

    /// Something was done to an issue from here, or may have been when it is in `doubt`: what was
    /// read of it is old, and so is the list when it shows the change.
    pub fn written(&mut self, issue: &Reference, doubt: bool, listed: bool, now: Instant) {
        for known in &mut self.known {
            if known.reference.same_place(issue) {
                known.detail.stale = true;
                known.doubted = known.doubted.or(doubt.then_some(now));
            }
        }
        if listed {
            self.list.first.stale |= self.list.held.is_some();
            for linked in self.links.values_mut() {
                let shown = linked.read.value().and_then(Option::as_ref);
                linked.read.stale |= shown.is_some_and(|one| one.reference.same_place(issue));
            }
        }
    }

    /// A comment was posted on an issue from here. A tracker that gives the oldest first may have it
    /// past those that were read: it is kept until it is among them.
    pub fn posted(&mut self, issue: &Reference, body: &str, at: DateTime<Utc>) {
        if !reads_onwards(&issue.tracker) {
            return;
        }
        for known in &mut self.known {
            let detail = known.detail.value();
            let viewer = detail.and_then(|detail| detail.summary.unread.get("viewer")?.as_str());
            if known.reference.same_place(issue)
                && let Some(viewer) = viewer
            {
                known.conversation.post(viewer, body, at);
            }
        }
    }

    /// An issue was created from here, or may have been.
    pub fn filed(&mut self) {
        self.list.first.stale |= self.list.held.is_some();
    }

    /// A thread was linked to this issue from here, or no longer is.
    pub fn relinked(&mut self, issue: &Reference) {
        for known in &mut self.known {
            known.threads.stale |= known.reference.same_place(issue);
        }
    }

    // What is known.

    /// The first page of the list is on its way, or the pages after it are read again.
    pub fn reading(&self) -> bool {
        self.list.first.waiting || self.list.rereading.is_some()
    }

    /// Something of the list was read, be it that there is no tracker.
    pub fn has_list(&self) -> bool {
        self.list.held.is_some()
    }

    pub fn list_failure(&self) -> Option<&Failure> {
        self.list.first.failure()
    }

    /// The host whose next page is on its way.
    pub fn loading(&self) -> Option<&str> {
        self.list.loading.as_deref()
    }

    /// The rows by tracker, and how many issues came that this version cannot read. The projects
    /// are read when an answer is laid out: they tell which tracker a project's failure is of.
    pub fn groups(&mut self, projects: &[Project]) -> (Arc<Vec<Group>>, usize) {
        let Some(held) = &self.list.held else {
            return Default::default();
        };
        let groups = self
            .groups
            .get_or_insert_with(|| Arc::new(held.groups(&self.filters, projects)));
        (groups.clone(), held.lost())
    }

    /// The trackers that the list can be narrowed to.
    pub fn trackers(&self) -> &[Tracker] {
        &self.trackers
    }

    /// The labels and the people to narrow the list by.
    pub fn candidates(&self) -> &Arc<Candidates> {
        &self.narrowing.all
    }

    /// Some of them are still to come; some could not be read.
    pub fn candidates_state(&self) -> (bool, bool) {
        let read = |scope| self.narrowing.read.get(scope);
        let scopes = &self.narrowing.scopes;
        let waiting = |scope| read(scope).is_none_or(|read| read.waiting || read.stale);
        let failed = |scope| read(scope).is_some_and(|read| read.failure.is_some());
        (scopes.iter().any(waiting), scopes.iter().any(failed))
    }

    /// The labels and the people that an issue of `scope` can be given.
    pub fn candidates_of(&self, scope: &Scope) -> Option<&Read<Arc<Candidates>>> {
        self.narrowing.read.get(scope)
    }

    /// What a new issue of `scope` can start from.
    pub fn templates_of(&self, scope: &Scope) -> Option<&Read<Arc<Templates>>> {
        let (of, read) = self.templates.as_ref()?;
        (of == scope).then_some(read)
    }

    /// The repositories that a new issue can be written in, worked out again when the list says
    /// others and after `projects_changed`.
    pub fn places(&mut self, projects: &[Project]) -> Arc<Vec<Place>> {
        let places = self.places.get_or_insert_with(|| {
            let named = self.list.held.as_ref().map_or(&[][..], Held::named);
            Arc::new(Place::all(projects, named, &self.trackers))
        });
        places.clone()
    }

    /// The projects of the server may be others from now on.
    pub fn projects_changed(&mut self) {
        self.places = None;
    }

    /// Whether the server said that this account may not give labels, and people, to the issues of
    /// `scope`. It tells it with an issue that it read, and never with the repository.
    pub fn withholds(&self, scope: &Scope) -> (bool, bool) {
        let read = self.known.iter().filter(|known| {
            known.detail.value.is_some() && Scope::of(&known.reference).same_place(scope)
        });
        let last = read.max_by_key(|known| known.read_at);
        let last = last.and_then(|known| known.detail.value());
        let may = last.and_then(|detail| detail.summary.unread.get("viewerPermissions"));
        let refuses = |what: &str| may.is_some_and(|may| may[what] == false);
        (refuses("labels"), refuses("assignees"))
    }

    pub fn known(&self, issue: &Reference) -> Option<&Known> {
        self.known.iter().find(|one| one.reference == *issue)
    }

    /// How an issue that a thread names stands, when it was read.
    pub fn linked_summary(&self, issue: &Reference) -> Option<&Arc<Summary>> {
        self.links.get(&link_key(issue))?.read.value()?.as_ref()
    }

    // The requests and their answers.

    fn ask(&mut self, part: Part, projects: &[Project], now: Instant) -> Option<Request> {
        let payload = match &part {
            Part::First { refresh } => {
                let mut payload = self.filters.payload(projects);
                if *refresh {
                    payload["refresh"] = json!(true);
                }
                payload
            }
            Part::More { asked, .. } => {
                let mut payload = self.filters.payload(projects);
                payload["cursors"] = json!(asked);
                payload
            }
            Part::Detail { issue, refresh } => {
                let mut payload = issue.payload();
                if *refresh {
                    payload["refresh"] = json!(true);
                }
                payload
            }
            Part::Threads(issue) => issue.place()?,
            Part::Comments { issue, cursor } => {
                let mut payload = issue.payload();
                payload["cursor"] = json!(cursor);
                payload
            }
            Part::Standings { payload, .. } => payload.clone(),
            Part::Candidates(scope) | Part::Templates(scope) => scope.payload(),
        };
        match &part {
            Part::First { .. } => {
                self.list.first.sent(now);
                self.list.changed = false;
            }
            Part::More { .. } => {}
            Part::Detail { issue, .. } => self.place(issue, now).detail.sent(now),
            Part::Threads(issue) => self.place(issue, now).threads.sent(now),
            Part::Comments { issue, .. } => self.place(issue, now).conversation.sent(),
            Part::Standings { issues, .. } => {
                for issue in issues {
                    self.links
                        .entry(link_key(issue))
                        .or_default()
                        .read
                        .sent(now);
                }
            }
            Part::Candidates(scope) => {
                let read = &mut self.narrowing.read;
                read.entry(scope.clone()).or_default().sent(now);
            }
            Part::Templates(scope) => match &mut self.templates {
                Some((of, read)) if of == scope => read.sent(now),
                held => {
                    let (_, read) = held.insert((scope.clone(), Read::default()));
                    read.sent(now);
                }
            },
        }
        let method = part.method();
        if self.missing.contains(method) {
            self.settle(part, &Err(UNKNOWN_REQUEST.to_owned()), now);
            return None;
        }
        self.serial += 1;
        self.asked.insert(self.serial, part);
        Some(Request {
            key: format!("{KEY}{}", self.serial),
            method,
            payload,
        })
    }

    /// The answer to a request of this cache's; whether it was one.
    pub fn answer(&mut self, key: &str, result: &Result<Value, String>, now: Instant) -> bool {
        let Some(serial) = key.strip_prefix(KEY) else {
            return false;
        };
        let asked = serial
            .parse()
            .ok()
            .and_then(|serial| self.asked.remove(&serial));
        // Nothing waits any more for one asked of another server, or for another list.
        if let Some(part) = asked {
            if result.as_ref().is_err_and(|said| said == UNKNOWN_REQUEST) {
                self.missing.insert(part.method());
            }
            self.settle(part, result, now);
        }
        true
    }

    fn settle(&mut self, part: Part, result: &Result<Value, String>, now: Instant) {
        match part {
            Part::First { .. } => match read(result, Page::read) {
                Ok(page) => {
                    self.list.first.settle(Ok(()), now);
                    self.take_first(page);
                }
                Err(failure) => self.list.first.settle(Err(failure), now),
            },
            Part::More { asked, deep } => {
                let page = read(result, Page::read).map_err(|why| why.words().to_owned());
                self.take_more(&asked, deep, page);
            }
            Part::Detail { issue, refresh } => {
                let detail = read(result, Detail::read).map(Arc::new);
                let brings = |detail: &Arc<Detail>| !detail.comments_unavailable;
                let brings_comments = detail.as_ref().is_ok_and(brings);
                if brings_comments {
                    // A page of comments on its way is of the answer before this one.
                    let of_it = |part: &Part| matches!(part, Part::Comments { issue: of, .. } if *of == issue);
                    self.asked.retain(|_, part| !of_it(part));
                }
                if let Ok(detail) = &detail
                    && let Some(linked) = self.links.get_mut(&link_key(&issue))
                {
                    let summary = Some(Arc::new(detail.summary.clone()));
                    linked.read.settle(Ok(summary), now);
                }
                if let Some(known) = self.known_mut(&issue) {
                    if let Ok(detail) = &detail {
                        known.read_at = known.detail.asked;
                        known.fresh_at = known.read_at.filter(|_| refresh);
                        // One that left before the doubt says nothing of it.
                        known.doubted = known
                            .doubted
                            .filter(|since| !refresh || known.read_at.is_none_or(|at| at < *since));
                        if brings_comments {
                            known.conversation.begin(&detail.comments);
                        }
                    }
                    known.detail.settle(detail, now);
                    if brings_comments {
                        known.look_for_posted();
                    }
                }
            }
            Part::Comments { issue, .. } => {
                let page = read(result, Comments::read);
                if let Some(known) = self.known_mut(&issue) {
                    known.conversation.take(page, reads_onwards(&issue.tracker));
                    known.look_for_posted();
                }
            }
            Part::Threads(issue) => {
                let threads = read(result, LinkedThread::read_all).map(Arc::new);
                if let Some(known) = self.known_mut(&issue) {
                    known.threads.settle(threads, now);
                }
            }
            Part::Standings { issues, payload } => {
                let together = payload["keys"].is_array();
                let read = read(result, |value| match together {
                    true => Summary::read_all(value, &issues[0].project),
                    false => Detail::read(value).map(|detail| vec![detail.summary]),
                });
                let found = read.map(|all| all.into_iter().map(Arc::new).collect::<Vec<_>>());
                for issue in &issues {
                    let Some(linked) = self.links.get_mut(&link_key(issue)) else {
                        continue;
                    };
                    let one = found.as_ref().map(|all| {
                        let of = |one: &&Arc<Summary>| one.reference.same_place(issue);
                        all.iter().find(of).cloned()
                    });
                    linked.read.settle(one.map_err(Clone::clone), now);
                }
            }
            Part::Candidates(scope) => {
                if let Some(of) = self.narrowing.read.get_mut(&scope) {
                    of.settle(read(result, Candidates::read).map(Arc::new), now);
                }
                self.gather_candidates();
            }
            Part::Templates(scope) => {
                if let Some((of, templates)) = &mut self.templates
                    && *of == scope
                {
                    templates.settle(read(result, Templates::read).map(Arc::new), now);
                }
            }
        }
    }

    fn known_mut(&mut self, issue: &Reference) -> Option<&mut Known> {
        self.known.iter_mut().find(|one| one.reference == *issue)
    }

    /// A first page. It is shown at once, unless pages had been read after the one before it: those
    /// are read again first, so that no row that the owner reached goes away.
    fn take_first(&mut self, page: Page) {
        let held = Held::new(page);
        let mut depth = self
            .list
            .held
            .as_ref()
            .map_or_else(HashMap::new, |held| held.depth.clone());
        // The page that was being loaded was after the older one: it is read under this one.
        self.asked.retain(|_, part| match part {
            Part::More { asked, deep } => {
                for name in asked.keys().filter(|_| !*deep) {
                    *depth.entry(name.clone()).or_default() += 1;
                }
                false
            }
            _ => true,
        });
        match held.cursors_to(&depth).is_empty() {
            true => self.show(held),
            false => self.list.rereading = Some((held, depth)),
        }
    }

    fn take_more(&mut self, asked: &Cursors, deep: bool, page: Result<Page, String>) {
        if !deep {
            self.list.loading = None;
            if let Some(held) = &mut self.list.held {
                held.carry_on(asked, page);
                self.groups = None;
            }
            return;
        }
        let Some((mut held, depth)) = self.list.rereading.take() else {
            return;
        };
        let failed = page.is_err();
        held.carry_on(asked, page);
        match failed || held.cursors_to(&depth).is_empty() {
            true => self.show(held),
            false => self.list.rereading = Some((held, depth)),
        }
    }

    fn show(&mut self, held: Held) {
        self.trackers = held.trackers().to_vec();
        self.narrowing.scopes = held.scopes(&self.filters);
        self.list.held = Some(held);
        self.list.loading = None;
        self.groups = None;
        self.places = None;
        self.gather_candidates();
    }

    /// Those of the repositories that the list has now.
    fn gather_candidates(&mut self) {
        let Narrowing { scopes, read, .. } = &self.narrowing;
        let known = scopes
            .iter()
            .filter_map(|scope| read.get(scope)?.value.as_deref());
        self.narrowing.all = Arc::new(Candidates::all(known));
    }

    // The server.

    /// The server was asked to tell which threads are linked from now on.
    pub fn followed(&mut self, now: Instant) {
        self.followed = Some(now);
    }

    /// A signal of `pullRequests.subscribeLinkedThreadRefreshes`, which tells of the issues' links
    /// too (`linkedThreads.ts`). The server repeats its last one to whoever subscribes, unless
    /// there was none: past the first ever, the first to come is no news to what was asked since.
    pub fn linked(&mut self, signal: &Value) {
        let repeated = signal.as_u64().is_some_and(|nth| nth > 1);
        let since = self.followed.take().filter(|_| repeated);
        let is_news = |asked: Option<Instant>| match (asked, since) {
            (Some(asked), Some(since)) => asked < since,
            (asked, _) => asked.is_some(),
        };
        self.list.changed |= is_news(self.list.first.asked);
        for known in &mut self.known {
            known.threads.stale |= is_news(known.threads.asked);
        }
    }

    /// The connection is gone. What was read stays; what was on its way is asked again, and what
    /// the server refused for being older than it.
    pub fn lost(&mut self) {
        self.asked.clear();
        self.missing.clear();
        self.followed = None;
        let list = &mut self.list;
        list.first.stale |= list.rereading.take().is_some();
        list.first.lost();
        list.loading = None;
        // What shows once the connection is back arrives: it is read again when it is old.
        list.on_screen = false;
        for known in &mut self.known {
            known.detail.lost();
            // Whatever its age: what is written on it may replace what somebody wrote meanwhile.
            known.detail.stale = true;
            known.threads.lost();
            known.conversation.lost();
        }
        if let Some((_, templates)) = &mut self.templates {
            templates.lost();
        }
        for linked in self.links.values_mut() {
            linked.read.lost();
            linked.on_screen = false;
        }
        for read in self.narrowing.read.values_mut() {
            read.lost();
        }
    }

    /// Another server knows nothing of what this one said. What the list is narrowed to stays.
    pub fn forget(&mut self) {
        *self = Self {
            serial: self.serial,
            filters: std::mem::take(&mut self.filters),
            ..Self::default()
        };
    }
}

/// Whether a tracker gives the comments of an issue from the oldest on, the next page being of
/// newer ones; the others start with the newest (`commentsCursor`).
pub fn reads_onwards(tracker: &str) -> bool {
    tracker == "gitlab"
}

/// What `reader` makes of an answer, or why there is none.
fn read<T>(
    result: &Result<Value, String>,
    reader: impl FnOnce(&Value) -> Result<T, String>,
) -> Result<T, Failure> {
    let read = result.as_ref().map_err(Clone::clone).and_then(reader);
    read.map_err(|said| Failure::of(&said))
}
