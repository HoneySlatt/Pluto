//! What a reader does to an issue, sent once and followed to its end, and a new issue
//! (`issues.comment`, `.update`, `.setState`, `.react`, `.create`). It follows what is done to a
//! pull request (`pull_requests::writes`).
//!
//! A write is never sent twice. One at a time leaves for an issue, and the next one waits until
//! what the last did was read (`Unread`). When an answer is lost, with the connection or by its
//! time, nobody knows whether it was done: the page says so, and reads the issue again from its
//! tracker.

use std::time::Instant;

use serde_json::{Value, json};

use super::cache::Request;
use super::list::{Candidates, Scope};
use super::rights::Move;
use super::{Category, Detail, Reference};
use crate::forge::{Feeling, filled, line_of, readable_failure, says_nothing, without_blank_lines};
use crate::protocol::{NO_RECEIPT, UNKNOWN_REQUEST, UNNAMED_ERROR};

/// What starts the key of a write.
pub const KEY: &str = "issue-write:";
/// How many labels and people an issue may have for the server to write them (`IssueUpdateInput`).
const LABELS: usize = 50;
const PEOPLE: usize = 25;
/// How many issues keep what came of their last write.
const TOLD: usize = 32;

/// Labels or people given to an issue and taken from it, by the names that the issue has for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

impl Changes {
    /// What `held` is once they are made: the server is always sent the whole.
    pub fn made_to(&self, held: &[String]) -> Vec<String> {
        let kept = held.iter().filter(|one| !self.remove.contains(one));
        let mut all: Vec<String> = kept.cloned().collect();
        for one in &self.add {
            if !all.contains(one) {
                all.push(one.clone());
            }
        }
        all
    }

    /// The same, or that there is nothing left to do: somebody else did it since it was picked.
    fn made_anew(&self, held: &[String], what: &str) -> Result<Vec<String>, String> {
        let all = self.made_to(held);
        match all == held {
            true => Err(format!("The {what} are already as you picked them.")),
            false => Ok(all),
        }
    }
}

/// One thing to do to an issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    Comment(String),
    React {
        /// The comment; `None` for the text of the issue.
        subject: Option<String>,
        feeling: Feeling,
        given: bool,
    },
    Move(Move),
    Title(String),
    Description(String),
    Labels(Changes),
    Assignees(Changes),
}

/// How the tracker is sent the people called `logins`: by the id that it gave with them, or by
/// their login. GitLab takes a number for an id: someone whose login is one is only sent by theirs.
fn addressed(
    tracker: &str,
    logins: &[String],
    known: Option<&Candidates>,
) -> Result<Vec<String>, String> {
    let ids = logins.iter().map(|login| {
        let mut known = known.into_iter().flat_map(|known| &known.people);
        let id = known.find(|one| one.login == *login).map(|one| &one.id);
        match id {
            Some(id) => Ok(id.clone()),
            None if tracker == "gitlab" && login.bytes().all(|b| b.is_ascii_digit()) => Err(
                format!("GitLab would take the name {login} for somebody else's number."),
            ),
            None => Ok(login.clone()),
        }
    });
    ids.collect()
}

fn few(all: Vec<String>, most: usize, what: &str) -> Result<Vec<String>, String> {
    match all.len() <= most {
        true => Ok(all),
        false => Err(format!(
            "An issue is given {most} {what} at most from here."
        )),
    }
}

impl Write {
    /// The request it takes, without what names the issue; or why it cannot be made. `known` are
    /// the people that the repository offers.
    fn request(
        &self,
        issue: &Detail,
        known: Option<&Candidates>,
    ) -> Result<(&'static str, Value), String> {
        let update = |name: &str, value: Value| ("issues.update", json!({name: value}));
        Ok(match self {
            Self::Comment(body) => ("issues.comment", json!({"body": without_blank_lines(body)})),
            Self::React {
                subject,
                feeling,
                given,
            } => {
                let mut fields = json!({"content": feeling.word(), "reacted": given});
                if let Some(subject) = subject {
                    fields["subjectId"] = json!(subject);
                }
                ("issues.react", fields)
            }
            Self::Move(to) => ("issues.setState", json!({"state": to.name})),
            Self::Title(title) => update("title", json!(title.trim())),
            Self::Description(body) => update("body", json!(body)),
            Self::Labels(changes) => {
                let all = changes.made_anew(&issue.label_names, "labels")?;
                update("labels", json!(few(all, LABELS, "labels")?))
            }
            Self::Assignees(changes) => {
                let all = changes.made_anew(&issue.assignee_logins, "people")?;
                let all = few(all, PEOPLE, "people")?;
                let tracker = &issue.summary.reference.tracker;
                update("assignees", json!(addressed(tracker, &all, known)?))
            }
        })
    }

    /// Whether a list shows what it did.
    pub fn is_listed(&self) -> bool {
        !matches!(self, Self::React { .. } | Self::Description(_))
    }

    /// While it is on its way.
    pub fn doing(&self) -> &'static str {
        match self {
            Self::Comment(_) => "Posting...",
            Self::Move(to) if to.closes() => "Closing...",
            Self::Move(_) => "Moving...",
            _ => "Saving...",
        }
    }

    /// What is said once it is done.
    pub fn done(&self) -> String {
        match self {
            Self::Comment(_) => "Comment posted".into(),
            Self::React { .. } => "Reaction saved".into(),
            Self::Move(to) => match to.state.category {
                Category::Closed => "Issue closed".into(),
                _ => format!("Issue moved to {}", to.state.name),
            },
            Self::Title(_) => "Title saved".into(),
            Self::Description(_) => "Description saved".into(),
            Self::Labels(_) => "Labels updated".into(),
            Self::Assignees(_) => "Assignees updated".into(),
        }
    }

    /// Small enough that the page alone tells that it is done.
    pub fn shows_by_itself(&self) -> bool {
        matches!(
            self,
            Self::React { .. } | Self::Title(_) | Self::Description(_)
        )
    }

    /// What is said when it was refused (`IssueDetailPanel.tsx`).
    fn not_done(&self) -> &'static str {
        match self {
            Self::Comment(_) => "The comment could not be posted",
            Self::React { .. } => "The reaction could not be saved",
            Self::Move(_) => "The state could not be changed",
            Self::Title(_) | Self::Description(_) => "The issue could not be updated",
            Self::Labels(_) => "Could not change labels",
            Self::Assignees(_) => "Could not change assignees",
        }
    }

    /// What nobody knows, once its answer is lost.
    fn whether(&self) -> &'static str {
        match self {
            Self::Comment(_) => "whether the comment was posted",
            Self::React { .. } => "whether the reaction was saved",
            Self::Move(to) if to.closes() => "whether the issue was closed",
            Self::Move(_) => "whether the state was changed",
            Self::Title(_) => "whether the title was saved",
            Self::Description(_) => "whether the description was saved",
            Self::Labels(_) => "whether the labels were updated",
            Self::Assignees(_) => "whether the assignees were updated",
        }
    }

    /// What to look at when the tracker failed without a word of why.
    fn check(&self) -> &'static str {
        match self {
            Self::Comment(_) | Self::Title(_) | Self::Description(_) => STILL_HERE,
            Self::Move(_) => "Check that you have write access, or that you opened it.",
            _ => "Check that you have write access to this repository.",
        }
    }
}

const STILL_HERE: &str = "What you wrote is still here to try again.";

/// A new issue, as it leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New {
    pub scope: Scope,
    pub title: String,
    pub body: String,
    /// By the names that the tracker knows them by.
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
}

impl New {
    fn payload(&self, known: Option<&Candidates>) -> Result<Value, String> {
        let people = few(self.assignees.clone(), PEOPLE, "people")?;
        let mut payload = self.scope.payload();
        payload["title"] = json!(self.title.trim());
        payload["body"] = json!(without_blank_lines(&self.body));
        payload["labels"] = json!(few(self.labels.clone(), LABELS, "labels")?);
        payload["assignees"] = json!(addressed(&self.scope.tracker, &people, known)?);
        Ok(payload)
    }

    /// The issue that it became, as far as the answer says; `None` when that cannot be read. It is
    /// on the tracker all the same.
    fn created(&self, answer: &Value) -> Option<Created> {
        let key = filled(&answer["key"])?;
        let shown = line_of(&answer["displayKey"]);
        Some(Created {
            label: if shown.is_empty() {
                format!("#{}", crate::forge::one_line(&key))
            } else {
                shown
            },
            url: filled(&answer["url"]).unwrap_or_default(),
            reference: self.scope.issue(key),
        })
    }
}

/// An issue that was just created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    pub reference: Reference,
    /// `#12`.
    pub label: String,
    pub url: String,
}

/// How a write ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Done,
    /// The tracker or the server said no, in these words.
    Refused(String),
    /// It may have been done. What was said instead of an answer, when something was.
    Unknown(String),
}

impl Ending {
    fn of(said: &str) -> Self {
        match said {
            NO_RECEIPT | UNNAMED_ERROR => Self::Unknown(String::new()),
            _ if leaves_doubt(said) => Self::Unknown(said.to_owned()),
            _ => Self::Refused(said.to_owned()),
        }
    }

    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown(_))
    }
}

/// What is said of a write that was not done, and why: plain text, however long the tracker's words
/// are. `check` is what to look at when it gave none.
fn told(ending: &Ending, not_done: &str, whether: &str, check: &str) -> (String, Option<String>) {
    const ONCE: &str = "It was sent once and is not sent again. Look before doing it over.";
    match ending {
        Ending::Done => (String::new(), None),
        Ending::Refused(said) if said == UNKNOWN_REQUEST => (
            not_done.to_owned(),
            Some("This server is too old for it. Update it first.".to_owned()),
        ),
        Ending::Refused(said) => (not_done.to_owned(), Some(readable_failure(said))),
        Ending::Unknown(said) => {
            let said = readable_failure(said);
            let (lost, why) = match (said.is_empty(), without_reason(&said)) {
                (true, _) => ("The answer was lost", ONCE.to_owned()),
                // A refusal without a word is the likeliest: what to look at is told as well.
                (_, true) => (
                    "No clear answer came",
                    format!("The tracker failed without a reason. {ONCE} {check}"),
                ),
                _ => ("No clear answer came", format!("{said} {ONCE}")),
            };
            (format!("{lost}: it is not known {whether}"), Some(why))
        }
    }
}

/// A write that is over, on its issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    pub reference: Reference,
    pub write: Write,
    pub ending: Ending,
}

impl Settled {
    pub fn told(&self) -> (String, Option<String>) {
        match self.ending {
            Ending::Done => (self.write.done(), None),
            _ => told(
                &self.ending,
                self.write.not_done(),
                self.write.whether(),
                self.write.check(),
            ),
        }
    }
}

/// How a new issue ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filed {
    pub new: New,
    pub ending: Ending,
    /// What it became, when it was created and the answer could be read.
    pub created: Option<Created>,
}

impl Filed {
    pub fn told(&self) -> (String, Option<String>) {
        match (&self.ending, &self.created) {
            (Ending::Done, Some(created)) => (format!("Issue {} created", created.label), None),
            (Ending::Done, None) => ("Issue created".to_owned(), None),
            (ending, _) => Self::not_done(ending),
        }
    }

    /// What is said of one that was sent by a client that stopped before its answer.
    pub fn unheard() -> (String, Option<String>) {
        Self::not_done(&Ending::Unknown(String::new()))
    }

    fn not_done(ending: &Ending) -> (String, Option<String>) {
        told(
            ending,
            "The issue could not be created",
            "whether the issue was created",
            STILL_HERE,
        )
    }
}

/// Whether a `readable_failure` says that something failed, and nothing of why. GitHub's issues have
/// one sentence for all that goes wrong (`FAILURE_DETAIL` of `GitHubIssueTracker.ts`), and so has
/// the server for a tracker that gave none (`trackerDetail` of `IssueService.ts`).
fn without_reason(said: &str) -> bool {
    says_nothing(said)
        || said
            .to_lowercase()
            .trim_end_matches('.')
            .ends_with("request failed")
}

/// Whether what the server says of a failure leaves open what was done: a host that was not reached
/// to the end, broke as it worked or gave an answer that was not read, and one that gave no reason.
/// `pull_requests::writes` has the same question, for more hosts.
fn leaves_doubt(said: &str) -> bool {
    /// What the issue trackers of the three hosts say of it, with their tools (`GitLabCli.ts`,
    /// `ForgejoCli.ts`). A word too many costs the reader a look at the page, one that is missing
    /// an issue created twice.
    const CUT: [&str; 10] = [
        "request failed",
        "command failed",
        "could not reach",
        "timed out",
        "timeout",
        "without an http status",
        "after the server answered",
        "unreadable",
        "invalid response",
        "exceeded the output",
    ];
    let words = said.to_lowercase();
    match answered(&words) {
        // It answered that it did not do it, unless it gave up waiting for the request.
        Some(status) => !(400..500).contains(&status) || status == 408,
        None => {
            without_reason(&readable_failure(said)) || CUT.iter().any(|cut| words.contains(cut))
        }
    }
}

/// The status that a host answered with, when `words` say it: "(HTTP 502)".
fn answered(words: &str) -> Option<u16> {
    words.split("http ").skip(1).find_map(|rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        (digits == 3).then(|| rest[..digits].parse().ok())?
    })
}

/// What has to be read of an issue before anything more is done to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unread {
    pub since: Instant,
    /// It is not known what was done: it is read again from the tracker itself.
    pub doubt: bool,
}

/// What an answer brings.
#[derive(Debug, PartialEq)]
pub enum Answered {
    Settled(Box<Settled>),
    Filed(Box<Filed>),
    /// It is for a write that nobody waits for any more.
    Nobody,
}

/// What was on its way when nobody can answer it any more.
#[derive(Debug, Default)]
pub struct Lost {
    pub settled: Vec<Settled>,
    pub filed: Option<Filed>,
}

/// The writes on their way, and what came of the last one for each issue.
#[derive(Debug, Default)]
pub struct Writes {
    going: Vec<(u64, Reference, Write)>,
    told: Vec<(Settled, Option<Unread>)>,
    /// The new issue on its way: there is one at a time.
    filing: Option<(u64, New)>,
    /// Never given twice: a late answer meets nothing.
    serial: u64,
}

impl Writes {
    /// The request that makes `write` to an issue read as `issue`; why there is none, in words,
    /// and most often that another is on its way or was not read yet.
    pub fn start(
        &mut self,
        issue: &Detail,
        known: Option<&Candidates>,
        write: Write,
    ) -> Result<Request, String> {
        let reference = &issue.summary.reference;
        if !issue.may(&write) {
            return Err("It has changed since: this can no longer be done.".into());
        }
        if self.waits(reference) {
            return Err("Another change is on its way. Try again once it is done.".into());
        }
        let (method, fields) = write.request(issue, known)?;
        let mut payload = reference.payload();
        for (name, value) in fields.as_object().into_iter().flatten() {
            payload[name] = value.clone();
        }
        self.dismiss(reference);
        self.serial += 1;
        self.going.push((self.serial, reference.clone(), write));
        Ok(self.sent(method, payload))
    }

    /// The request that creates `new`, or why there is none: another is on its way, or the server
    /// would not take it.
    pub fn file(&mut self, new: New, known: Option<&Candidates>) -> Result<Request, String> {
        if self.filing.is_some() {
            return Err("Another new issue is on its way.".into());
        }
        let payload = new.payload(known)?;
        self.serial += 1;
        self.filing = Some((self.serial, new));
        Ok(self.sent("issues.create", payload))
    }

    /// The new issue whose request was made and never left: nothing is unknown of it.
    pub fn withdraw(&mut self) -> Option<New> {
        self.filing.take().map(|(_, new)| new)
    }

    fn sent(&self, method: &'static str, payload: Value) -> Request {
        Request {
            key: format!("{KEY}{}", self.serial),
            method,
            payload,
        }
    }

    /// The new issue on its way.
    pub fn filing(&self) -> Option<&New> {
        self.filing.as_ref().map(|(_, new)| new)
    }

    fn of(&self, issue: &Reference) -> Option<&(Settled, Option<Unread>)> {
        self.told
            .iter()
            .find(|(settled, _)| settled.reference.same_place(issue))
    }

    /// The write on its way for an issue, or done and not yet read.
    pub fn busy(&self, issue: &Reference) -> Option<&Write> {
        let mut going = self.going.iter();
        let going = going.find(|(_, of, _)| of.same_place(issue));
        going.map(|(.., write)| write).or_else(|| {
            let (settled, unread) = self.of(issue)?;
            (unread.is_some() && settled.ending == Ending::Done).then_some(&settled.write)
        })
    }

    /// Whether nothing more may be done to it yet.
    pub fn waits(&self, issue: &Reference) -> bool {
        self.busy(issue).is_some() || self.unread(issue).is_some()
    }

    /// What came of the last one when it was not done, until it is dismissed or another starts.
    pub fn told(&self, issue: &Reference) -> Option<&Settled> {
        let (settled, _) = self.of(issue)?;
        (settled.ending != Ending::Done).then_some(settled)
    }

    /// What is to be read before the next one.
    pub fn unread(&self, issue: &Reference) -> Option<Unread> {
        self.of(issue)?.1
    }

    /// What was to be read has been.
    pub fn read(&mut self, issue: &Reference) {
        for (settled, unread) in &mut self.told {
            if settled.reference.same_place(issue) {
                *unread = None;
            }
        }
    }

    /// Whoever read what came of the last one is done with it; not while it is in doubt.
    pub fn dismiss(&mut self, issue: &Reference) {
        self.told
            .retain(|(settled, unread)| unread.is_some() || !settled.reference.same_place(issue));
    }

    /// The answer to a request; `None` when it is not one of these.
    pub fn answer(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
        now: Instant,
    ) -> Option<Answered> {
        let serial: Option<u64> = key.strip_prefix(KEY)?.parse().ok();
        let ending = match result {
            Ok(_) => Ending::Done,
            Err(said) => Ending::of(said),
        };
        if let Some((_, new)) = self.filing.take_if(|(own, _)| Some(*own) == serial) {
            let created = result.as_ref().ok().and_then(|answer| new.created(answer));
            return Some(Answered::Filed(Box::new(Filed {
                new,
                ending,
                created,
            })));
        }
        let place = self.going.iter().position(|(own, ..)| Some(*own) == serial);
        let Some(place) = place else {
            return Some(Answered::Nobody);
        };
        let (_, reference, write) = self.going.swap_remove(place);
        let settled = self.settle(reference, write, ending, now);
        Some(Answered::Settled(Box::new(settled)))
    }

    fn settle(
        &mut self,
        reference: Reference,
        write: Write,
        ending: Ending,
        now: Instant,
    ) -> Settled {
        let settled = Settled {
            reference,
            write,
            ending,
        };
        // What was refused changed nothing: the reader may try again at once.
        let unread = match settled.ending {
            Ending::Refused(_) => None,
            _ => Some(Unread {
                since: now,
                doubt: settled.ending.is_unknown(),
            }),
        };
        if self.told.len() >= TOLD {
            self.told.remove(0);
        }
        self.told.push((settled.clone(), unread));
        settled
    }

    /// The connection is gone, and the answers with it: none of what was on its way is sent again.
    pub fn lost(&mut self, now: Instant) -> Lost {
        let unknown = || Ending::Unknown(String::new());
        let going = std::mem::take(&mut self.going).into_iter();
        Lost {
            settled: going
                .map(|(_, reference, write)| self.settle(reference, write, unknown(), now))
                .collect(),
            filed: self.filing.take().map(|(_, new)| Filed {
                new,
                ending: unknown(),
                created: None,
            }),
        }
    }

    /// Another server has none of these issues. What was on its way for the last one is given back,
    /// its end unknown.
    pub fn forget(&mut self, now: Instant) -> Lost {
        let lost = self.lost(now);
        self.told.clear();
        lost
    }
}
