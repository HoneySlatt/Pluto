//! The issues of the git hosts as the server reads them (T3's `contracts/issue.ts`): an issue, its
//! detail, a page of its comments, and the threads that name it. The list is in `list`, what is
//! asked and when in `cache`, the pages of comments in `conversation`, what may be done to an issue
//! in `rights`, what is done to it in `writes`, and where a new one goes and what it starts from in
//! `places` and `templates`.
//!
//! Pluto reads those of GitHub, GitLab and Forgejo (ADR-0103). One of another tracker that the
//! server sends all the same is read like them, and what nobody here knows of it is kept: a word as
//! it came, a field in `unread`.

pub mod cache;
pub mod conversation;
pub mod list;
pub mod places;
pub mod rights;
pub mod templates;
#[cfg(test)]
mod tests;
pub mod writes;

use std::sync::Arc;

use serde_json::{Map, Value, json};

use self::rights::Rights;
use crate::forge::{
    self, Body, Label, Person, Reaction, Terms, filled, humanized, line_of, readable_failure, words,
};
use crate::model::command;
use crate::protocol::UNKNOWN_REQUEST;

/// What a payload that makes no sense is said to be.
const UNREADABLE: &str = "The server's answer could not be read.";
/// How many issues one `issues.summaries` may name (`ISSUE_SUMMARY_BATCH_LIMIT`).
const BATCH: usize = 64;

/// What names an issue to the server (`IssueRef`): the project it is read through, and where it is.
/// Its words are kept as they came: they are sent back.
#[derive(Clone, Debug)]
pub struct Reference {
    pub project: String,
    /// `github`, `gitlab`, `forgejo`, or the word for a tracker that this version does not know.
    pub tracker: String,
    /// `None` for the tracker's public host.
    pub host: Option<String>,
    /// The repository, `owner/name`.
    pub scope: String,
    pub key: String,
}

impl Reference {
    /// From an entry of a list, a thread's link or a saved tab.
    pub fn of(entry: &Value) -> Option<Self> {
        Self::within(entry, &filled(&entry["projectId"])?)
    }

    /// From what is read through `project` and does not say so (`IssueSummary`).
    fn within(entry: &Value, project: &str) -> Option<Self> {
        Some(Self {
            project: project.to_owned(),
            tracker: filled(&entry["tracker"])?,
            host: filled(&entry["host"]),
            scope: filled(&entry["scope"])?,
            key: filled(&entry["key"])?,
        })
    }

    /// The payload of a read.
    pub fn payload(&self) -> Value {
        let mut payload = json!({
            "projectId": self.project,
            "tracker": self.tracker,
            "scope": self.scope,
            "key": self.key,
        });
        if let Some(host) = &self.host {
            payload["host"] = json!(host);
        }
        payload
    }

    /// Where it is, whatever project it is read through (`ThreadIssueKey`). `None` without a host,
    /// which a link always names.
    pub fn place(&self) -> Option<Value> {
        Some(json!({
            "tracker": self.tracker,
            "host": self.host.as_ref()?,
            "scope": self.scope,
            "key": self.key,
        }))
    }

    /// Two that differ in capitals are the same issue (`threadIssueKeyOf`). One without a host is
    /// on whichever host the other is.
    pub fn same_place(&self, other: &Self) -> bool {
        let hosts = match (&self.host, &other.host) {
            (Some(one), Some(other)) => same(one, other),
            _ => true,
        };
        hosts
            && self.tracker == other.tracker
            && same(&self.scope, &other.scope)
            && same(&self.key, &other.key)
    }
}

impl PartialEq for Reference {
    fn eq(&self, other: &Self) -> bool {
        self.project == other.project
            && self.host.is_some() == other.host.is_some()
            && self.same_place(other)
    }
}

impl Eq for Reference {}

/// Whether two words of a tracker are the same one: it takes no notice of capitals.
fn same(one: &str, other: &str) -> bool {
    one == other || one.to_lowercase() == other.to_lowercase()
}

/// A tracker's own name. The two that Pluto connects to no more are still named, the server being
/// able to send an issue of theirs.
pub fn tracker_name(tracker: &str) -> String {
    match tracker {
        "linear" => "Linear".to_owned(),
        "jira" => "Jira".to_owned(),
        _ => match Terms::of(tracker).forge {
            Some(name) if !tracker.is_empty() => name.to_owned(),
            _ => humanized(&forge::one_line(tracker)),
        },
    }
}

words! {
    /// The two kinds of states that every tracker has (`IssueStateCategory`).
    Category { Open = "open", Closed = "closed" }
}

/// Where an issue stands (`IssueState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub category: Category,
    /// The tracker's own name for it, such as "Closed as not planned".
    pub name: String,
    pub close_reason: Option<String>,
}

/// What the mark of an issue shows (`issueStatePresentation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Open,
    Done,
    /// Closed without being done.
    Dropped,
    Unknown,
}

impl State {
    fn read(value: &Value) -> Option<Self> {
        let category = Category::of(value["category"].as_str()?);
        let name = Some(line_of(&value["name"])).filter(|name| !name.is_empty());
        Some(Self {
            name: name.unwrap_or_else(|| humanized(category.word())),
            category,
            close_reason: Some(line_of(&value["closeReason"])).filter(|reason| !reason.is_empty()),
        })
    }

    pub fn standing(&self) -> Standing {
        match (&self.category, self.close_reason.as_deref()) {
            (Category::Open, _) => Standing::Open,
            (Category::Closed, None | Some("completed")) => Standing::Done,
            (Category::Closed, Some(_)) => Standing::Dropped,
            (Category::Unknown(_), _) => Standing::Unknown,
        }
    }
}

/// The fields of `value` that are not in `read`, as they came.
fn unread(value: &Value, read: &[&str]) -> Map<String, Value> {
    let fields = value.as_object().into_iter().flatten();
    fields
        .filter(|(name, _)| !read.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

const SUMMARY: [&str; 17] = [
    "projectId",
    "projectTitle",
    "tracker",
    "host",
    "scope",
    "key",
    "displayKey",
    "title",
    "url",
    "author",
    "state",
    "createdAt",
    "updatedAt",
    "closedAt",
    "assignees",
    "labels",
    "commentCount",
];

/// An issue as a list shows it (`IssueSummary`, `IssueListEntry`).
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub reference: Reference,
    /// Empty when the server did not say it.
    pub project_title: String,
    /// `#12`.
    pub display_key: String,
    pub title: String,
    /// The two above and the address as they came, for a link to say of the issue.
    named: [String; 3],
    pub author: Option<Person>,
    pub state: State,
    pub created_at: String,
    pub updated_at: String,
    pub closed_at: Option<String>,
    pub assignees: Vec<Person>,
    pub labels: Vec<Label>,
    pub comments: u64,
    pub unread: Map<String, Value>,
}

impl Summary {
    /// `None` for what names no issue, or does not say where it stands: nothing could be done with
    /// it.
    pub fn read(value: &Value) -> Option<Self> {
        Self::within(value, &filled(&value["projectId"])?)
    }

    fn within(value: &Value, project: &str) -> Option<Self> {
        let reference = Reference::within(value, project)?;
        let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
        let display_key = line_of(&value["displayKey"]);
        Some(Self {
            state: State::read(&value["state"])?,
            project_title: line_of(&value["projectTitle"]),
            display_key: match display_key.is_empty() {
                true => forge::one_line(&reference.key),
                false => display_key,
            },
            title: line_of(&value["title"]),
            named: [text("displayKey"), text("title"), text("url")],
            author: Person::read(&value["author"]),
            created_at: line_of(&value["createdAt"]),
            updated_at: line_of(&value["updatedAt"]),
            closed_at: filled(&value["closedAt"]),
            assignees: Person::read_all(&value["assignees"]),
            labels: Label::read_all(&value["labels"]),
            comments: value["commentCount"].as_u64().unwrap_or(0),
            unread: unread(value, &SUMMARY),
            reference,
        })
    }

    /// Its page on the tracker.
    pub fn url(&self) -> &str {
        &self.named[2]
    }

    /// Its title as it was written, which an edition starts from.
    pub fn written_title(&self) -> &str {
        &self.named[1]
    }

    /// `issues.summaries`' answer, for references of one repository. One that it leaves out is not
    /// known, and is no failure.
    fn read_all(value: &Value, project: &str) -> Result<Vec<Self>, String> {
        let all = value.as_array().ok_or(UNREADABLE)?;
        Ok(all
            .iter()
            .filter_map(|one| Self::within(one, project))
            .collect())
    }
}

/// An issue as its own page shows it (`IssueDetail`). What the page does not show, such as its
/// events, is in `summary.unread`, beside what `rights` is read from.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub summary: Summary,
    /// False for one outside of every project's repository, which this server only reads.
    pub writable: bool,
    pub body: Option<Body>,
    /// The same as it was written, with what does not show: what an edition starts from.
    pub written_body: Arc<str>,
    pub reactions: Vec<Reaction>,
    /// The first page of them that the server gives.
    pub comments: Comments,
    /// The issue was read and its comments were not.
    pub comments_unavailable: bool,
    pub rights: Rights,
    /// The labels and the people it has, by the names that the tracker knows them by.
    pub label_names: Vec<String>,
    pub assignee_logins: Vec<String>,
}

impl Detail {
    pub fn read(value: &Value) -> Result<Self, String> {
        let mut summary = Summary::read(value).ok_or(UNREADABLE)?;
        for read in [
            "writable",
            "body",
            "comments",
            "commentsCursor",
            "commentsUnavailable",
            "reactions",
        ] {
            summary.unread.remove(read);
        }
        let body = value["body"].as_str().unwrap_or_default();
        // One that could not be read would be lost by the first change of the others: a write names
        // them all.
        let names = |field: &str, name: &str| {
            let all = value[field].as_array().into_iter().flatten();
            let names: Option<Vec<_>> = all.map(|one| filled(&one[name])).collect();
            (names.is_some(), names.unwrap_or_default())
        };
        let (labels, label_names) = names("labels", "name");
        let (people, assignee_logins) = names("assignees", "login");
        Ok(Self {
            summary,
            writable: value["writable"] == true,
            body: Body::read(body),
            // A field has one character at the end of a line, as a browser's.
            written_body: body.replace("\r\n", "\n").into(),
            reactions: Reaction::read_all(&value["reactions"]),
            rights: Rights::read(value, labels, people),
            label_names,
            assignee_logins,
            comments: Comments::of(&value["comments"], &value["commentsCursor"]),
            comments_unavailable: value["commentsUnavailable"] == true,
        })
    }
}

/// A comment (`IssueComment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub said: forge::Comment,
    /// Kept from the customer, on a tracker that has some.
    pub internal: bool,
}

impl Comment {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            said: forge::Comment::read(value)?,
            internal: value["internal"] == true,
        })
    }
}

/// Some comments of an issue, and where the older ones carry on (`IssueCommentsPage`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comments {
    pub all: Vec<Comment>,
    pub cursor: Option<String>,
}

impl Comments {
    /// `issues.comments`' answer.
    pub fn read(value: &Value) -> Result<Self, String> {
        if !value["comments"].is_array() {
            return Err(UNREADABLE.to_owned());
        }
        Ok(Self::of(&value["comments"], &value["nextCursor"]))
    }

    fn of(comments: &Value, cursor: &Value) -> Self {
        let all = comments.as_array().into_iter().flatten();
        Self {
            all: all.filter_map(Comment::read).collect(),
            cursor: filled(cursor),
        }
    }

    /// The payload that reads the ones past these.
    pub fn older(&self, of: &Reference) -> Option<Value> {
        let mut payload = of.payload();
        payload["cursor"] = json!(self.cursor.as_ref()?);
        Some(payload)
    }
}

/// A thread that names an issue (`IssueLinkedThreadsResult`), the last active first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedThread {
    pub id: String,
    pub title: String,
    pub archived: bool,
    pub settled: bool,
}

impl LinkedThread {
    fn read_all(value: &Value) -> Result<Vec<Self>, String> {
        let threads = value["threads"].as_array().ok_or(UNREADABLE)?;
        Ok(threads
            .iter()
            .filter_map(|thread| {
                Some(Self {
                    id: filled(&thread["id"])?,
                    title: line_of(&thread["title"]),
                    archived: thread["archivedAt"].is_string(),
                    settled: thread["settled"] == true,
                })
            })
            .collect())
    }
}

words! {
    /// Who named an issue in a thread (`ThreadIssueLinkSource`). It is unknown, without a word,
    /// when the server did not say.
    Source { Owner = "manual", Agent = "agent" }
}

/// An issue that a thread names (`ThreadIssueLink`), as its tracker called it then.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// `None` when this version cannot tell which issue it is: it is shown, and that is all.
    pub reference: Option<Reference>,
    /// `#12`, or nothing.
    pub display_key: String,
    pub title: String,
    pub url: String,
    pub linked_at: String,
    pub source: Source,
}

impl Link {
    pub fn read(value: &Value) -> Self {
        let reference = Reference::of(value);
        let key = line_of(&value["displayKey"]);
        let title = line_of(&value["title"]);
        let url = value["url"].as_str().unwrap_or_default().to_owned();
        Self {
            display_key: match (&reference, key.is_empty()) {
                (Some(reference), true) => forge::one_line(&reference.key),
                _ => key,
            },
            title: match (title.is_empty(), url.is_empty()) {
                (false, _) => title,
                (true, false) => forge::one_line(&url),
                (true, true) => "An issue that this version cannot read".to_owned(),
            },
            url,
            linked_at: line_of(&value["linkedAt"]),
            source: Source::of(value["source"].as_str().unwrap_or_default()),
            reference,
        }
    }
}

/// Whether one of a thread's links is this issue.
pub fn is_linked(links: &[Value], issue: &Reference) -> bool {
    links
        .iter()
        .filter_map(Reference::of)
        .any(|link| link.same_place(issue))
}

/// The command that names an issue in a thread. It changes the thread alone and starts no turn.
/// `None` for an issue whose host or address the server did not say: it would refuse the link.
pub fn link(thread: &str, issue: &Summary) -> Option<Value> {
    let [display_key, title, url] = issue.named.each_ref().map(|sent| sent.trim());
    if url.is_empty() {
        return None;
    }
    let or_key = |sent: &str| match sent.is_empty() {
        true => issue.display_key.clone(),
        false => sent.to_owned(),
    };
    let mut command = with_place("thread.issue.link", thread, &issue.reference)?;
    command["projectId"] = json!(issue.reference.project);
    command["url"] = json!(url);
    command["displayKey"] = json!(or_key(display_key));
    command["title"] = json!(or_key(title));
    command["source"] = json!("manual");
    Some(command)
}

/// The command that takes an issue off a thread.
pub fn unlink(thread: &str, issue: &Reference) -> Option<Value> {
    with_place("thread.issue.unlink", thread, issue)
}

fn with_place(kind: &str, thread: &str, issue: &Reference) -> Option<Value> {
    let mut command = command(kind, thread);
    let place = issue.place()?;
    for (name, value) in place.as_object()? {
        command[name] = value.clone();
    }
    Some(command)
}

/// What the server can say of issues, by its capabilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// It has issues at all (`issues`).
    pub issues: bool,
    /// It says which threads name one (`issueLinkedThreads`).
    pub threads: bool,
    /// It reads several issues of GitLab at once (`gitLabIssueSummaries`).
    pub summaries: bool,
}

const TOOL_MISSING: &str = "The tool this tracker is read through is not installed or set up.";
const SIGNED_OUT: &str = "This tracker has no working credentials.";
const NOT_READ: &str = "Issues cannot be browsed for this project yet.";

/// The words of a refusal whose sentence T3's client makes by itself, the server sending only its
/// reason (`IssueUnavailableError`).
pub(crate) fn refusal_words(error: &Value) -> Option<String> {
    if error["_tag"] != "IssueUnavailableError" {
        return None;
    }
    let words = match error["reason"].as_str()? {
        "tool-missing" => TOOL_MISSING,
        "unauthenticated" => SIGNED_OUT,
        "tracker-unsupported" => NOT_READ,
        // A later server's reason is still said, being all there is to say.
        other => {
            return Some(format!(
                "This tracker cannot be read: {}.",
                humanized(other)
            ));
        }
    };
    Some(words.to_owned())
}

/// Why something could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server is older than this request: asking again changes nothing.
    OldServer,
    Said(String),
}

impl Failure {
    pub fn of(said: &str) -> Self {
        match said == UNKNOWN_REQUEST {
            true => Self::OldServer,
            false => Self::Said(readable_failure(said)),
        }
    }

    pub fn words(&self) -> &str {
        match self {
            Self::OldServer => "This server is older and cannot read it. Update it first.",
            Self::Said(said) => said,
        }
    }
}

/// The requests that say how some issues stand: those of a repository of GitLab at once where the
/// server can, the others one by one (`useLinkedIssueDetail`).
fn standings(issues: Vec<Reference>, offers: Offers) -> Vec<(Vec<Reference>, Value)> {
    let mut batches: Vec<Vec<Reference>> = Vec::new();
    for issue in issues {
        let beside = |batch: &&mut Vec<Reference>| {
            let first = &batch[0];
            offers.summaries
                && issue.tracker == "gitlab"
                && batch.len() < BATCH
                && first.tracker == issue.tracker
                && first.project == issue.project
                && first.host == issue.host
                && same(&first.scope, &issue.scope)
        };
        match batches.iter_mut().find(beside) {
            Some(batch) => batch.push(issue),
            None => batches.push(vec![issue]),
        }
    }
    let payload = |batch: &Vec<Reference>| {
        let mut payload = batch[0].payload();
        if offers.summaries && batch[0].tracker == "gitlab" {
            let keys: Vec<&str> = batch.iter().map(|issue| issue.key.as_str()).collect();
            payload["keys"] = json!(keys);
            if let Some(fields) = payload.as_object_mut() {
                fields.remove("key");
            }
        }
        payload
    };
    batches
        .into_iter()
        .map(|batch| {
            let payload = payload(&batch);
            (batch, payload)
        })
        .collect()
}
