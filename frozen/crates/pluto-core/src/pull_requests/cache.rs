//! What the client has read of pull requests, for every place that shows one: the list, the rows, a
//! thread's links and the tab. It says what to ask and when, and asks one thing once at a time; the
//! interface sends the requests, tells it the time, and says what is on screen.
//!
//! Nothing is asked for what is not on screen, and nothing again while the window has not the focus.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::activity::{Activity, Reviewer, Row, reviewers};
use super::artifacts::{Artifact, Artifacts, Source, Wanted};
use super::refreshes::{Change, Refreshes};
use super::stacks::Stack;
use super::viewed::{Marks, Press, Presses, Viewed};
use super::writes::Unread;
use super::{
    Breakdown, CheckStatus, Checks, Detail, Failure, Reference, Standing, State, UNREADABLE,
};
use crate::forge::{Candidates, instant, line_of, looked_for};

/// Past it, what is opened is read again (`staleTimeMs`).
const STALE: Duration = Duration::from_secs(60);
/// The list's.
const LIST_STALE: Duration = Duration::from_secs(30);
/// Which files were read: the server itself keeps them for as long.
const MARKS_STALE: Duration = Duration::from_secs(15);
/// How often an open pull request on screen is read again.
const PERIOD: Duration = Duration::from_secs(65);
/// How often its checks are, once they are all done, and before
/// (`pullRequestChecksRefreshIntervalMs`).
const CHECKS_DONE: Duration = Duration::from_secs(60);
const CHECKS_RUNNING: Duration = Duration::from_secs(45);
/// How many pull requests are kept: the one looked at the longest ago goes first.
pub(super) const KEPT: usize = 16;
/// `pullRequests.list` pages that far.
pub const LISTED: u32 = 99;

/// A request to send. The answer comes back with its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub key: String,
    pub method: &'static str,
    pub payload: Value,
}

/// What starts the key of a request of the cache's.
pub const KEY: &str = "pull-requests:";

/// One thing read from the server.
#[derive(Debug)]
pub struct Read<T> {
    value: Option<T>,
    failure: Option<Failure>,
    /// When the last request left.
    asked: Option<Instant>,
    /// When the last answer came.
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

    /// A request is on its way.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// An answer came since then.
    pub fn answered_since(&self, since: Instant) -> bool {
        self.answered.is_some_and(|at| at >= since)
    }

    /// How long ago the last answer came.
    pub fn age(&self, now: Instant) -> Option<Duration> {
        Some(now.saturating_duration_since(self.answered?))
    }

    /// How long until it is to be asked, when it may grow as old as `limit`.
    fn left(&self, now: Instant, limit: Option<Duration>) -> Option<Duration> {
        if self.waiting {
            return None;
        }
        let Some(age) = self.age(now) else {
            return Some(Duration::ZERO);
        };
        if self.stale {
            return Some(Duration::ZERO);
        }
        // Asking again changes nothing to these.
        if matches!(
            self.failure,
            Some(Failure::OldServer | Failure::Unsupported)
        ) {
            return None;
        }
        Some(limit?.saturating_sub(age))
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

    /// It is read again: what was asked before the server started to tell its changes, when `since`
    /// says when that was, or whatever was asked.
    fn outdate(&mut self, since: Option<Instant>) {
        self.stale |= match (self.asked, since) {
            (None, _) => false,
            (Some(asked), Some(since)) => asked < since,
            (Some(_), None) => true,
        };
    }

    /// The connection is gone, and with it what was on its way. The server that comes back may
    /// have been brought up to date, or its tools set up: what failed is asked again.
    fn lost(&mut self) {
        self.stale |= self.waiting || self.failure.is_some();
        self.waiting = false;
        if self.answered.is_none() {
            self.asked = None;
            self.stale = false;
        }
    }
}

/// A thread that names a pull request (`PullRequestLinkedThread`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedThread {
    pub id: String,
    pub title: String,
}

/// What is known of one pull request.
#[derive(Debug)]
pub struct Known {
    pub reference: Reference,
    /// The checks read since are in it.
    pub detail: Read<Arc<Detail>>,
    pub activity: Read<Arc<Activity>>,
    /// Shown when they are pointed at, and asked then.
    pub breakdown: Read<Option<Breakdown>>,
    pub threads: Read<Arc<Vec<LinkedThread>>>,
    /// Who can be asked for a review, by the words last looked for, and the repository's labels:
    /// asked when they are picked from.
    pub people: Read<Arc<Candidates>>,
    pub labels: Read<Arc<Candidates>>,
    /// Those it is merged with, on a forge that has stacks; `Some(None)` when it is in none.
    pub stack: Read<Option<Arc<Stack>>>,
    /// The files that the reader has read: asked as what it changes shows.
    pub marks: Read<Marks>,
    /// The page last asked of what is kept with it, and the source of the one that its reader has
    /// opened: its number, and when it was changed.
    artifacts: Read<Arc<Artifacts>>,
    wanted: Wanted,
    source: Read<Arc<Source>>,
    source_of: (u64, String),
    presses: Presses,
    looked_for: String,
    /// The rows of the timeline and who reviews, for the detail and the activity held.
    pub timeline: Arc<Vec<Row>>,
    pub reviewers: Arc<Vec<Reviewer>>,
    checks: Read<()>,
    /// The forge has nothing more to say of the checks.
    checks_over: bool,
    /// When the server read the detail held, by its own clock.
    observed: Option<f64>,
    /// A refresh was asked for, and its answer is not here yet.
    refreshing: bool,
    /// When the forge was last asked for everything again, once it answered.
    renewed_at: Option<Instant>,
    renewing: Option<Instant>,
    /// The reader has just done something to it: it is read again even without the focus.
    written: bool,
    /// The connection went since its detail was asked. Nobody tells what was done to it on its
    /// forge meanwhile, which a text that is saved would replace: it is read again once it is old,
    /// be it over.
    missed: bool,
    seen: Instant,
}

impl Known {
    fn new(reference: Reference, now: Instant) -> Self {
        Self {
            reference,
            detail: Read::default(),
            activity: Read::default(),
            breakdown: Read::default(),
            threads: Read::default(),
            people: Read::default(),
            labels: Read::default(),
            stack: Read::default(),
            marks: Read::default(),
            artifacts: Read::default(),
            wanted: Wanted::default(),
            source: Read::default(),
            source_of: Default::default(),
            presses: Presses::default(),
            looked_for: String::new(),
            timeline: Arc::default(),
            reviewers: Arc::default(),
            checks: Read::default(),
            checks_over: false,
            observed: None,
            refreshing: false,
            renewed_at: None,
            renewing: None,
            written: false,
            missed: false,
            seen: now,
        }
    }

    /// Whether what a write left to be read was read since. What was done is over once the forge
    /// answered, even that it cannot be read: the page says so where it shows, and offers to try
    /// again. A doubt stays until it was read.
    pub fn has_read(&self, unread: &Unread) -> bool {
        fn read<T>(of: &Read<T>, asked_after: Instant, doubt: bool) -> bool {
            let asked = of.asked.is_some_and(|asked| asked >= asked_after);
            asked && !of.waiting && !of.stale && !(doubt && of.failure.is_some())
        }
        let since = match unread.doubt {
            true => self.renewed_at.filter(|at| *at >= unread.since),
            false => Some(unread.since),
        };
        since.is_some_and(|since| {
            (!unread.detail || read(&self.detail, since, unread.doubt))
                && (!unread.activity || read(&self.activity, since, unread.doubt))
        })
    }

    /// Whether the last read of the page failed, and no other is on its way.
    pub fn is_unreadable(&self) -> bool {
        fn failed<T>(of: &Read<T>) -> bool {
            of.failure.is_some() && !of.waiting && !of.stale
        }
        !self.refreshing && (failed(&self.detail) || failed(&self.activity))
    }

    /// Whether the forge is still to be asked for all of it again since then. One that failed waits
    /// for the reader, who is offered to try again.
    pub fn to_renew(&self, since: Instant) -> bool {
        !self.refreshing && self.renewed_at.is_none_or(|at| at < since)
    }

    /// The refresh that the owner asked for is not over.
    pub fn refreshing(&self) -> bool {
        self.refreshing
    }

    /// Which files were read, with what was pressed since.
    pub fn viewed(&self) -> Viewed<'_> {
        Viewed {
            marks: self.marks.value(),
            presses: &self.presses,
        }
    }

    /// What was read of the page `wanted` of what is kept with it, once it was asked.
    pub fn artifacts(&self, wanted: &Wanted) -> Option<&Read<Arc<Artifacts>>> {
        (self.wanted == *wanted).then_some(&self.artifacts)
    }

    /// The source of `artifact` as it is now, once its reader asked for it.
    pub fn source(&self, artifact: &Artifact) -> Option<&Read<Arc<Source>>> {
        let (number, at) = &self.source_of;
        let own = *number == artifact.number && artifact.html.as_deref() == Some(at);
        own.then_some(&self.source)
    }

    /// The words that `people` were last looked for by.
    pub fn looked_for(&self) -> &str {
        &self.looked_for
    }

    /// The last read of the checks failed: those shown are from before.
    pub fn checks_old(&self) -> bool {
        self.checks.failure.is_some()
    }

    fn open(&self) -> bool {
        let detail = self.detail.value.as_ref();
        detail.is_some_and(|detail| detail.state == State::Open)
    }

    /// What to hold for `detail`, just read, and what of the rest is old by it.
    fn fresher(&mut self, detail: Detail) -> Arc<Detail> {
        let Some(old) = &self.detail.value else {
            return Arc::new(detail);
        };
        // The same words again keep what was laid out for them.
        if **old == detail {
            return old.clone();
        }
        if old.updated_at != detail.updated_at {
            self.activity.outdate(None);
            self.stack.outdate(None);
        }
        let lines = |of: &Detail| (of.additions, of.deletions, of.files);
        if lines(old) != lines(&detail) {
            self.breakdown.outdate(None);
        }
        if old.sha != detail.sha {
            self.marks.outdate(None);
        }
        Arc::new(detail)
    }

    /// Works out what the page shows of the detail and the activity together, once for each change
    /// of them.
    fn lay_out(&mut self) {
        let Some(detail) = &self.detail.value else {
            return;
        };
        let activity = self.activity.value.as_deref();
        let rows = activity.map(|activity| activity.timeline(detail));
        let rows = rows.unwrap_or_default();
        if *self.timeline != rows {
            self.timeline = Arc::new(rows);
        }
        let reviewers = reviewers(detail, activity);
        if *self.reviewers != reviewers {
            self.reviewers = Arc::new(reviewers);
        }
    }
}

/// What the server offers, by its capabilities.
#[derive(Clone, Copy, Debug, Default)]
pub struct Offers {
    /// `pullRequestChecks`.
    pub checks: bool,
    /// `linkedThreadRefreshes`: it says when a thread is linked.
    pub linked_signals: bool,
}

/// What of pull requests is on screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Screen<'a> {
    pub list: bool,
    pub pull_request: Option<&'a Reference>,
    /// The threads that name it are shown.
    pub threads: bool,
    /// So are the files that it changes, with what its reader has read of them.
    pub marks: bool,
    /// The page of what is kept with it that shows, if any does.
    pub artifacts: Option<&'a Wanted>,
    pub focused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    /// Of one pull request, or of the list.
    Invalidate,
    List,
    Detail,
    Activity,
    Checks,
    Breakdown,
    Threads,
    People,
    Labels,
    Stack,
    Marks,
    Artifacts,
    Source,
}

impl Part {
    fn method(self) -> &'static str {
        match self {
            Self::Invalidate => "pullRequests.invalidate",
            Self::List => "pullRequests.list",
            Self::Detail => "pullRequests.detail",
            Self::Activity => "pullRequests.activity",
            Self::Checks => "pullRequests.checks",
            Self::Breakdown => "pullRequests.changeBreakdown",
            Self::Threads => "pullRequests.linkedThreads",
            Self::People => "pullRequests.reviewerCandidates",
            Self::Labels => "pullRequests.labelCandidates",
            Self::Stack => "pullRequests.stack",
            Self::Marks => "pullRequests.filesViewed",
            Self::Artifacts | Self::Source => "pullRequests.artifacts",
        }
    }
}

/// What an entry of the list last said of where it stands.
#[derive(Debug)]
struct Listed {
    reference: Reference,
    standing: Standing,
    updated_at: String,
}

#[derive(Debug, Default)]
pub struct Cache {
    pub list: Read<Arc<Value>>,
    /// By their numbers.
    listed: HashMap<u64, Vec<Listed>>,
    refreshing_list: bool,
    known: Vec<Known>,
    /// What each request on its way is for. A serial is never given twice: the answer to one that
    /// was forgotten meets nothing.
    asked: HashMap<u64, (Option<Reference>, Part)>,
    serial: u64,
    /// The methods this server does not have.
    missing: HashSet<&'static str>,
    /// What was on screen when it was last looked at with the focus.
    list_opened: bool,
    opened: Option<Reference>,
    marks_shown: bool,
    /// How long until something on screen is to be asked.
    next: Option<Duration>,
    refreshes: Refreshes,
    links: Option<Value>,
    /// When the server was asked to tell its changes, and which threads are linked, until its first
    /// word of each.
    followed: Option<Instant>,
    links_followed: Option<Instant>,
}

/// When what was asked is sure to have seen the change that the first signal since `followed` is
/// about. The server repeats its last one to whoever subscribes, and is silent when there was none:
/// its first ever is thus news, or may be. An older server sends a number that does not count
/// from one, which tells nothing.
fn seen_since(followed: &mut Option<Instant>, revision: Option<u64>) -> Option<Instant> {
    followed
        .take()
        .filter(|_| revision.is_some_and(|nth| nth > 1))
}

impl Cache {
    /// What to ask for what is on screen, to be called as often as wished.
    pub fn look(&mut self, screen: Screen<'_>, offers: Offers, now: Instant) -> Vec<Request> {
        self.next = None;
        let mut due: Vec<(Option<Reference>, Part)> = Vec::new();
        if screen.list {
            let arriving = !self.list_opened;
            if screen.focused || self.list.asked.is_none() {
                self.list_opened = true;
                if self.is_due(self.list.left(now, arriving.then_some(LIST_STALE))) {
                    due.push((None, Part::List));
                }
            }
        } else {
            self.list_opened = false;
        }
        match screen.pull_request {
            Some(reference) => self.look_at(reference, screen, offers, now, &mut due),
            None => self.opened = None,
        }
        due.into_iter()
            .filter_map(|(reference, part)| self.ask(reference, part, now))
            .collect()
    }

    fn look_at(
        &mut self,
        reference: &Reference,
        screen: Screen<'_>,
        offers: Offers,
        now: Instant,
        due: &mut Vec<(Option<Reference>, Part)>,
    ) {
        let place = self.place(reference, now);
        self.known[place].seen = now;
        let known = &mut self.known[place];
        known.written &= known.detail.stale || known.activity.stale;
        if !screen.focused && !known.written && known.detail.asked.is_some() {
            return;
        }
        let arriving = self.opened.as_ref() != Some(reference);
        if arriving {
            self.opened = Some(reference.clone());
            self.known[place].checks_over = false;
            self.marks_shown = false;
        }
        let turned_to_marks = !std::mem::replace(&mut self.marks_shown, screen.marks);
        if let Some(wanted) = screen.artifacts
            && self.known[place].wanted != *wanted
        {
            self.known[place].wanted = wanted.clone();
            self.known[place].artifacts = Read::default();
            self.give_up(Part::Artifacts, reference);
        }
        let known = &self.known[place];
        // A failure is asked again by whoever comes back to it.
        let limit = |failed: bool, period: Option<Duration>| match arriving {
            true if failed => Some(Duration::ZERO),
            true => Some(STALE),
            false => period,
        };
        let alive = known.open() || known.detail.value.is_none();
        let period = alive.then_some(PERIOD);
        let missed = known.missed.then_some(STALE);
        let failed = |failure: &Option<Failure>| failure.is_some();
        let mut parts = vec![
            (
                Part::Detail,
                known
                    .detail
                    .left(now, limit(failed(&known.detail.failure), missed.or(period))),
            ),
            (
                Part::Activity,
                known
                    .activity
                    .left(now, limit(failed(&known.activity.failure), None)),
            ),
        ];
        let detail = known.detail.value.as_ref();
        if detail.is_some_and(|detail| detail.rights.stacks) {
            let limit = limit(failed(&known.stack.failure), None);
            parts.push((Part::Stack, known.stack.left(now, limit)));
        }
        if offers.checks && known.open() && !known.checks_over && !known.checks.waiting {
            let last = known.checks.answered.max(known.detail.answered);
            let every = match known.detail.value.as_ref().is_some_and(|detail| {
                let moving = |check: &super::Check| {
                    let status = &check.status;
                    matches!(status, CheckStatus::Pending | CheckStatus::ActionRequired)
                };
                detail.checks.is_empty() || detail.checks.iter().any(moving)
            }) {
                true => CHECKS_RUNNING,
                false => CHECKS_DONE,
            };
            let left = last.map(|last| every.saturating_sub(now.saturating_duration_since(last)));
            parts.push((Part::Checks, left));
        }
        if screen.threads {
            let period = period.filter(|_| !offers.linked_signals);
            let left = known
                .threads
                .left(now, limit(failed(&known.threads.failure), period));
            parts.push((Part::Threads, left));
        }
        if screen.marks {
            // T3 reads them every 15 seconds: here, when the reader turns to them.
            let limit = match known.marks.failure {
                Some(_) => Duration::ZERO,
                None => MARKS_STALE,
            };
            let left = known.marks.left(now, turned_to_marks.then_some(limit));
            parts.push((Part::Marks, left));
        }
        if screen.artifacts.is_some() {
            let limit = limit(failed(&known.artifacts.failure), None);
            parts.push((Part::Artifacts, known.artifacts.left(now, limit)));
        }
        for (part, left) in parts {
            if self.is_due(left) {
                due.push((Some(reference.clone()), part));
            }
        }
    }

    /// Whether `left` is over; when it is not, it is kept for the next look.
    fn is_due(&mut self, left: Option<Duration>) -> bool {
        match left {
            None => false,
            Some(Duration::ZERO) => true,
            Some(left) => {
                self.next = Some(self.next.map_or(left, |next| next.min(left)));
                false
            }
        }
    }

    /// How long until `look` has something to ask, when time alone brings it.
    pub fn next(&self) -> Option<Duration> {
        self.next
    }

    /// The place of a pull request, which is made when there is none. The one seen the longest ago
    /// leaves it.
    fn place(&mut self, reference: &Reference, now: Instant) -> usize {
        if let Some(place) = self
            .known
            .iter()
            .position(|one| one.reference == *reference)
        {
            return place;
        }
        if self.known.len() >= KEPT
            && let Some((oldest, _)) = self
                .known
                .iter()
                .enumerate()
                .min_by_key(|(_, one)| one.seen)
        {
            let gone = self.known.swap_remove(oldest).reference;
            self.asked.retain(|_, (of, _)| of.as_ref() != Some(&gone));
        }
        self.known.push(Known::new(reference.clone(), now));
        self.known.len() - 1
    }

    fn known_mut(&mut self, reference: &Reference) -> Option<&mut Known> {
        self.known
            .iter_mut()
            .find(|one| one.reference == *reference)
    }

    pub fn known(&self, reference: &Reference) -> Option<&Known> {
        self.known.iter().find(|one| one.reference == *reference)
    }

    fn ask(&mut self, of: Option<Reference>, part: Part, now: Instant) -> Option<Request> {
        let payload = match (&of, part) {
            (Some(reference), Part::Invalidate) => json!({"reference": reference.payload()}),
            (None, Part::Invalidate) => json!({}),
            (None, _) => json!({"state": "open", "limit": LISTED}),
            (Some(reference), Part::Detail) => {
                let mut payload = reference.payload();
                payload["allowStale"] = json!(false);
                payload
            }
            (Some(reference), Part::People) => {
                let mut payload = reference.payload();
                let query = &self.known(reference)?.looked_for;
                if !query.is_empty() {
                    payload["query"] = json!(query);
                }
                payload
            }
            (Some(reference), Part::Artifacts | Part::Source) => {
                let mut payload = reference.payload();
                let known = self.known(reference)?;
                known.wanted.add_to(&mut payload);
                if part == Part::Source {
                    let (number, at) = &known.source_of;
                    payload["html"] = json!({"number": number, "updatedAt": at});
                }
                payload
            }
            (Some(reference), _) => reference.payload(),
        };
        match (&of, part) {
            (None, Part::List) => self.list.sent(now),
            (Some(reference), part) => {
                let known = self.known_mut(reference)?;
                match part {
                    Part::Detail => {
                        known.detail.sent(now);
                        known.missed = false;
                    }
                    Part::Activity => known.activity.sent(now),
                    Part::Checks => known.checks.sent(now),
                    Part::Breakdown => known.breakdown.sent(now),
                    Part::Threads => known.threads.sent(now),
                    Part::People => known.people.sent(now),
                    Part::Labels => known.labels.sent(now),
                    Part::Stack => known.stack.sent(now),
                    Part::Marks => known.marks.sent(now),
                    Part::Artifacts => known.artifacts.sent(now),
                    Part::Source => known.source.sent(now),
                    Part::Invalidate => known.renewing = Some(now),
                    Part::List => {}
                }
            }
            _ => {}
        }
        if self.missing.contains(part.method()) {
            let refused = Err(crate::protocol::UNKNOWN_REQUEST.to_owned());
            self.settle(of.as_ref(), part, &refused, now);
            return None;
        }
        self.serial += 1;
        self.asked.insert(self.serial, (of, part));
        Some(Request {
            key: format!("{KEY}{}", self.serial),
            method: part.method(),
            payload,
        })
    }

    /// Reads all of it again, the forge's side included.
    pub fn refresh(&mut self, reference: &Reference, now: Instant) -> Option<Request> {
        let known = self.known_mut(reference)?;
        if std::mem::replace(&mut known.refreshing, true) {
            return None;
        }
        self.ask(Some(reference.clone()), Part::Invalidate, now)
    }

    pub fn refresh_list(&mut self, now: Instant) -> Option<Request> {
        if std::mem::replace(&mut self.refreshing_list, true) {
            return None;
        }
        self.ask(None, Part::Invalidate, now)
    }

    pub fn refreshing_list(&self) -> bool {
        self.refreshing_list
    }

    /// The lines by kind, for a pointer that rests on them.
    pub fn ask_breakdown(&mut self, reference: &Reference, now: Instant) -> Option<Request> {
        let known = self.known_mut(reference)?;
        let due = known.breakdown.left(now, None) == Some(Duration::ZERO);
        due.then(|| self.ask(Some(reference.clone()), Part::Breakdown, now))?
    }

    /// Who can be asked for a review: those the forge finds for `query`, or its first ones. The
    /// answer to an earlier search is no longer waited for.
    pub fn ask_people(
        &mut self,
        reference: &Reference,
        query: &str,
        now: Instant,
    ) -> Option<Request> {
        let query = looked_for(query);
        let known = self.known_mut(reference)?;
        if known.people.waiting && known.looked_for == query {
            return None;
        }
        if query.is_empty() && !known.looked_for.is_empty() {
            // Those found for some words are not all there are.
            known.people = Read::default();
        }
        known.looked_for = query;
        self.give_up(Part::People, reference);
        self.ask(Some(reference.clone()), Part::People, now)
    }

    /// Nobody waits any more for the `part` of a pull request that is on its way.
    fn give_up(&mut self, part: Part, reference: &Reference) {
        self.asked
            .retain(|_, (of, one)| *one != part || of.as_ref() != Some(reference));
    }

    /// The source of a page of HTML, which its reader has just opened. One is kept, for all of the
    /// pull requests: it may weigh megabytes.
    pub fn ask_source(
        &mut self,
        reference: &Reference,
        artifact: &Artifact,
        now: Instant,
    ) -> Option<Request> {
        let of = (artifact.number, artifact.html.clone()?);
        let known = self.known_mut(reference)?;
        let held = known.source.waiting || known.source.value.is_some();
        if known.source_of == of && held {
            return None;
        }
        for known in &mut self.known {
            known.source = Read::default();
            known.source_of = Default::default();
        }
        self.asked.retain(|_, (_, part)| *part != Part::Source);
        self.known_mut(reference)?.source_of = of;
        self.ask(Some(reference.clone()), Part::Source, now)
    }

    /// What is kept with a pull request is read once more, after it could not be.
    pub fn artifacts_again(&mut self, reference: &Reference) {
        if let Some(known) = self.known_mut(reference) {
            known.artifacts.outdate(None);
        }
    }

    /// The labels that the repository has.
    pub fn ask_labels(&mut self, reference: &Reference, now: Instant) -> Option<Request> {
        let waiting = self.known(reference)?.labels.waiting;
        (!waiting).then(|| self.ask(Some(reference.clone()), Part::Labels, now))?
    }

    /// Those it is merged with, once more: for who is about to merge it, or when they could not be
    /// read.
    pub fn ask_stack(&mut self, reference: &Reference, now: Instant) -> Option<Request> {
        let waiting = self.known(reference)?.stack.waiting;
        (!waiting).then(|| self.ask(Some(reference.clone()), Part::Stack, now))?
    }

    /// Files were marked as read, or not: it shows at once.
    pub fn press(&mut self, reference: &Reference, files: Vec<Press>, now: Instant) {
        if let Some(known) = self.known_mut(reference) {
            known.presses.press(files, now);
            known.presses.count(known.marks.value.as_ref());
        }
    }

    /// The marks that are to be sent, and how long they still wait for another press: only on the
    /// page that is `shown`.
    pub fn pressed(&self, shown: Option<&Reference>, now: Instant) -> Vec<(Reference, Duration)> {
        let known = self.known.iter().filter_map(|known| {
            let shown = shown == Some(&known.reference);
            let left = known.presses.left(shown, now)?;
            Some((known.reference.clone(), left))
        });
        known.collect()
    }

    /// What is sent of them.
    pub fn marks_to_send(&self, reference: &Reference) -> Vec<Press> {
        let known = self.known(reference);
        known.map_or_else(Vec::new, |known| known.presses.batch())
    }

    /// Those that `marks_to_send` gave left.
    pub fn marks_sent(&mut self, reference: &Reference) {
        if let Some(known) = self.known_mut(reference) {
            known.presses.sent();
        }
    }

    /// Those that left were taken, or not. How things are is read again.
    pub fn marks_settled(&mut self, reference: &Reference, taken: bool, now: Instant) {
        for known in &mut self.known {
            if known.reference.same_place(reference) {
                known.presses.settled(taken, now);
                known.presses.count(known.marks.value.as_ref());
                known.marks.outdate(None);
            }
        }
    }

    /// It was written to: what is held of it, and its row of the list, is from before. The server
    /// has dropped what it kept of it (`PullRequestService.invalidatedByMutation`).
    pub fn written(&mut self, reference: &Reference) {
        for known in &mut self.known {
            if known.reference.same_place(reference) {
                known.detail.outdate(None);
                known.activity.outdate(None);
                known.stack.outdate(None);
                known.written = true;
            }
        }
        self.list.outdate(None);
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
        // Nothing waits any more for one asked of another server.
        let Some((reference, part)) = asked else {
            return true;
        };
        if result
            .as_ref()
            .is_err_and(|said| said == crate::protocol::UNKNOWN_REQUEST)
        {
            self.missing.insert(part.method());
        }
        self.settle(reference.as_ref(), part, result, now);
        true
    }

    fn settle(
        &mut self,
        of: Option<&Reference>,
        part: Part,
        result: &Result<Value, String>,
        now: Instant,
    ) {
        fn read<T>(
            result: &Result<Value, String>,
            of: impl Fn(&Value) -> Result<T, String>,
        ) -> Result<T, Failure> {
            let value = result.as_ref().map_err(|said| Failure::of(said))?;
            of(value).map_err(Failure::Other)
        }
        let Some(reference) = of else {
            if part == Part::Invalidate {
                // Read again even when the server could not forget what it kept.
                self.list.outdate(None);
                return;
            }
            let list = read(result, |value| match value["entries"].is_array() {
                true => Ok(Arc::new(value.clone())),
                false => Err(UNREADABLE.to_owned()),
            });
            if let Ok(list) = &list {
                self.listed.clear();
                for entry in list["entries"].as_array().into_iter().flatten() {
                    if let Some(reference) = Reference::of(entry, None) {
                        let same_number = self.listed.entry(reference.number).or_default();
                        same_number.push(Listed {
                            reference,
                            standing: Standing::of(entry),
                            updated_at: line_of(&entry["updatedAt"]),
                        });
                    }
                }
            }
            self.refreshing_list = false;
            self.list.settle(list, now);
            return;
        };
        let Some(known) = self.known_mut(reference) else {
            return;
        };
        let observed = result
            .as_ref()
            .ok()
            .and_then(|value| value["observedAt"].as_f64());
        match part {
            Part::List => {}
            Part::Invalidate => {
                known.detail.outdate(None);
                known.activity.outdate(None);
                known.breakdown.outdate(None);
                known.threads.outdate(None);
                known.stack.outdate(None);
                known.marks.outdate(None);
                known.artifacts.outdate(None);
                known.renewed_at = known.renewing.take();
                known.written = true;
            }
            Part::Detail => {
                known.refreshing = false;
                let detail = read(result, Detail::read).map(|detail| {
                    known.observed = observed;
                    known.checks.failure = None;
                    known.fresher(detail)
                });
                known.detail.settle(detail, now);
                known.lay_out();
            }
            Part::Activity => {
                let activity =
                    read(result, Activity::read).map(|new| match &known.activity.value {
                        Some(old) if **old == new => old.clone(),
                        _ => Arc::new(new),
                    });
                known.activity.settle(activity, now);
                known.lay_out();
            }
            Part::Checks => {
                let checks = read(result, Checks::read);
                if let Ok(checks) = &checks {
                    known.checks_over = checks.is_none();
                }
                // Read before the detail that is held, by the server's own clock.
                let older = observed
                    .zip(known.observed)
                    .is_some_and(|(own, held)| own < held);
                if let (Ok(Some(checks)), Some(detail), false) =
                    (&checks, &known.detail.value, older)
                    && let Some(detail) = detail.with_checks(checks)
                {
                    known.detail.value = Some(known.fresher(detail));
                    known.lay_out();
                }
                known.checks.settle(checks.map(|_| ()), now);
            }
            Part::Breakdown => {
                let breakdown = read(result, |value| Ok(Breakdown::read(value)));
                known.breakdown.settle(breakdown, now);
            }
            Part::Threads => known.threads.settle(
                read(result, |value| {
                    let threads = value["threads"].as_array().ok_or(UNREADABLE)?;
                    let threads = threads.iter().filter_map(|thread| {
                        Some(LinkedThread {
                            id: thread["id"].as_str()?.to_owned(),
                            title: line_of(&thread["title"]),
                        })
                    });
                    Ok(Arc::new(threads.collect()))
                }),
                now,
            ),
            Part::People | Part::Labels => {
                let candidates = |of: fn(&Value) -> Option<Candidates>| {
                    read(result, |value| {
                        of(value).map(Arc::new).ok_or(UNREADABLE.to_owned())
                    })
                };
                match part {
                    Part::People => known.people.settle(candidates(Candidates::people), now),
                    _ => known.labels.settle(candidates(Candidates::labels), now),
                }
            }
            Part::Stack => {
                let stack = read(result, |value| match value.is_null() {
                    true => Ok(None),
                    false => match Stack::read(value, reference.number) {
                        Some(stack) => Ok(Some(Arc::new(stack))),
                        None => Err(UNREADABLE.to_owned()),
                    },
                });
                known.stack.settle(stack, now);
            }
            Part::Marks => {
                let marks = read(result, Marks::read);
                if marks.is_ok() {
                    known.presses.read_back(known.marks.asked);
                }
                known.marks.settle(marks, now);
                known.presses.count(known.marks.value.as_ref());
            }
            Part::Artifacts => {
                let artifacts = read(result, Artifacts::read);
                known.artifacts.settle(artifacts.map(Arc::new), now);
            }
            Part::Source => {
                let source = read(result, Source::read);
                known.source.settle(source.map(Arc::new), now);
            }
        }
    }

    /// The server was asked to tell what changes from now on.
    pub fn followed(&mut self, now: Instant) {
        self.followed = Some(now);
        self.links_followed = Some(now);
        self.links = None;
    }

    /// A signal of `pullRequests.subscribeRefreshes`.
    pub fn changed(&mut self, signal: &Value) {
        let since = seen_since(&mut self.followed, signal["revision"].as_u64());
        if let Some(change) = self.refreshes.take(signal) {
            self.outdate(&change, since);
        }
    }

    fn outdate(&mut self, change: &Change, since: Option<Instant>) {
        for known in &mut self.known {
            let detail = known.detail.value.as_ref();
            let served = detail.map(|detail| detail.project.as_str());
            if change.covers(&known.reference, served) {
                known.detail.outdate(since);
                known.activity.outdate(since);
                known.stack.outdate(since);
                known.breakdown.outdate(since);
                known.artifacts.outdate(since);
            }
        }
        if !change.turn {
            self.list.outdate(since);
        }
    }

    /// A signal of `pullRequests.subscribeLinkedThreadRefreshes`.
    pub fn linked(&mut self, signal: &Value) {
        let since = seen_since(&mut self.links_followed, signal.as_u64());
        if self.links.as_ref() == Some(signal) {
            return;
        }
        self.links = Some(signal.clone());
        for known in &mut self.known {
            known.threads.outdate(since);
        }
    }

    /// The connection is gone. What was read stays; what was on its way is asked again, and what
    /// the server refused for being older than it.
    pub fn lost(&mut self) {
        self.asked.clear();
        self.missing.clear();
        self.refreshing_list = false;
        self.list.lost();
        for known in &mut self.known {
            known.missed = known.detail.value.is_some();
            known.refreshing = false;
            known.renewing = None;
            known.people.lost();
            known.labels.lost();
            known.stack.lost();
            known.marks.lost();
            known.artifacts.lost();
            known.source.lost();
            known.detail.lost();
            known.activity.lost();
            known.breakdown.lost();
            known.threads.lost();
            known.checks.lost();
        }
    }

    /// Another server knows nothing of what this one said.
    pub fn forget(&mut self) {
        *self = Self {
            serial: self.serial,
            ..Self::default()
        };
    }

    /// Where a pull request stands by the freshest read of it there is, its detail or its entry in
    /// the list, when that is no older than `updated_at`.
    pub fn standing(&self, reference: &Reference, updated_at: Option<&str>) -> Option<Standing> {
        let detail = self
            .known
            .iter()
            .find(|one| one.reference.same_place(reference))
            .and_then(|one| one.detail.value.as_ref())
            .map(|detail| (instant(&detail.updated_at), detail.standing()));
        let listed = self
            .listed
            .get(&reference.number)
            .into_iter()
            .flatten()
            .find(|one| one.reference.same_place(reference))
            .map(|one| (instant(&one.updated_at), one.standing.clone()));
        let fresh = match (detail, listed) {
            (Some(detail), Some(listed)) if listed.0 > detail.0 => Some(listed),
            (detail, listed) => detail.or(listed),
        };
        let (at, standing) = fresh?;
        (at >= updated_at.and_then(instant)).then_some(standing)
    }
}
