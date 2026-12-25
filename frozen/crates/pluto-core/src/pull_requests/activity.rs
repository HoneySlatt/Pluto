//! What was said and done on a pull request (`PullRequestActivity`), in the order its pages show it
//! (`pullRequestConversationItems`, `buildPullRequestTimeline`).

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{Detail, UNREADABLE};
use crate::diff::Side;
use crate::forge::{Comment, CommentKind, Outcome, Person, Reaction, filled, instant, line_of};

/// A remark and what was answered to it (`PullRequestReviewThread`, or one of the whole request).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub path: Option<String>,
    pub line: Option<u64>,
    /// The side of the diff that the line is on.
    pub side: Side,
    pub resolved: bool,
    /// The forge does not say that this account may not resolve it, or open it again.
    pub resolvable: bool,
    pub outdated: bool,
    /// The remark, then its answers: never empty.
    pub comments: Vec<Comment>,
    /// The answers the forge has and did not send: how many, when it says.
    pub more: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Comment(Comment),
    Thread(Thread),
}

impl Item {
    pub fn comments(&self) -> &[Comment] {
        match self {
            Self::Comment(comment) => std::slice::from_ref(comment),
            Self::Thread(thread) => &thread.comments,
        }
    }

    pub fn first(&self) -> &Comment {
        match self {
            Self::Comment(comment) => comment,
            Self::Thread(thread) => &thread.comments[0],
        }
    }

    pub fn thread(&self) -> Option<&Thread> {
        match self {
            Self::Comment(_) => None,
            Self::Thread(thread) => Some(thread),
        }
    }

    /// `filterPullRequestConversationItems`: one comment that passes keeps the whole, so that a
    /// finding stays beside the answer to it. A bot's verdict is not chatter.
    pub fn passes(&self, filter: Filter) -> bool {
        let resolved = self.thread().is_some_and(|thread| thread.resolved);
        self.comments().iter().any(|comment| {
            let outcome = comment.outcome();
            let verdict = matches!(outcome, Some(Outcome::Approved | Outcome::ChangesRequested));
            let finished = resolved || outcome == Some(Outcome::Dismissed);
            (filter.bots || !comment.by_bot() || verdict) && (filter.resolved || !finished)
        })
    }
}

/// Which comments the summary shows besides the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    pub bots: bool,
    /// The resolved and the dismissed.
    pub resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub headline: String,
    pub at: String,
    pub authors: Vec<Person>,
    /// The lines added and removed, when the forge counts them.
    pub lines: Option<(u64, u64)>,
}

/// Where someone who reviewed stands (`latestPullRequestReviewOutcomes`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// `None` for an account that is gone.
    pub person: Option<Person>,
    pub outcome: Outcome,
    /// Given before the latest commits.
    pub stale: bool,
}

/// Someone who reviews, and what they said last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewer {
    pub person: Option<Person>,
    /// With whether it was before the latest commits; `None` until they say something.
    pub said: Option<(Outcome, bool)>,
}

/// Who gave a review of `detail` and who is asked for one, each once.
pub(super) fn reviewers(detail: &Detail, activity: Option<&Activity>) -> Vec<Reviewer> {
    let verdicts = activity.map(Activity::verdicts).unwrap_or_default();
    let mut all: Vec<Reviewer> = verdicts
        .into_iter()
        .map(|verdict| Reviewer {
            person: verdict.person,
            said: Some((verdict.outcome, verdict.stale)),
        })
        .collect();
    let mut known: HashSet<String> = all
        .iter()
        .filter_map(|one| Some(one.person.as_ref()?.login.to_ascii_lowercase()))
        .collect();
    let asked = activity.and_then(|activity| activity.reviewers.as_ref());
    for person in asked.unwrap_or(&detail.reviewers) {
        if known.insert(person.login.to_ascii_lowercase()) {
            all.push(Reviewer {
                person: Some(person.clone()),
                said: None,
            });
        }
    }
    all
}

/// Comments that follow each other in the timeline, and what their row says of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Their places in `Activity::items`, the newest first: never empty.
    pub items: Vec<usize>,
    /// The first of them in the conversation, which stays when a later one joins them.
    pub oldest: usize,
    /// Who wrote them, or how many did.
    pub who: String,
}

impl Group {
    fn of(items: Vec<usize>, activity: &Activity) -> Self {
        let author = |&at: &usize| {
            let author = activity.items[at].first().author.as_ref();
            author.map_or("ghost", |author| author.login.as_str())
        };
        let authors: HashSet<&str> = items.iter().map(author).collect();
        Self {
            oldest: items.iter().min().copied().unwrap_or_default(),
            who: match authors.len() {
                1 => author(&items[0]).to_owned(),
                many => format!("{many} authors"),
            },
            items,
        }
    }
}

/// A row of the timeline; the numbers are places in `Activity::items` and `Activity::commits`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Opened,
    Commit(usize),
    /// A verdict, or a remark with its answers.
    Item(usize),
    Comments(Group),
    Merged,
    Closed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub author: Option<Person>,
    pub reviewers: Option<Vec<Person>>,
    /// The conversation, the oldest first.
    pub items: Vec<Item>,
    /// How many comments the forge counts, and how many are here.
    pub count: u64,
    pub loaded: usize,
    /// The forge has more than it sent.
    pub truncated: bool,
    pub commits: Vec<Commit>,
    pub reactions: Vec<Reaction>,
    newest_commit: Option<i64>,
}

impl Activity {
    pub fn read(value: &Value) -> Result<Self, String> {
        let list = |key: &str| value[key].as_array().into_iter().flatten();
        if !value["comments"].is_array() {
            return Err(UNREADABLE.to_owned());
        }
        let comments: Vec<Comment> = list("comments").filter_map(Comment::read).collect();
        let threads = list("reviewThreads").chain(list("overviewThreads"));
        let commits: Vec<Commit> = list("commits").filter_map(read_commit).collect();
        let count = value["commentCount"].as_u64();
        let count = count.unwrap_or(comments.len() as u64);
        let items = conversation(comments, threads);
        Ok(Self {
            author: Person::read(&value["author"]),
            reviewers: value["reviewers"]
                .is_array()
                .then(|| Person::read_all(&value["reviewers"])),
            count,
            loaded: items.iter().map(|item| item.comments().len()).sum(),
            truncated: value["commentsTruncated"] == true
                || value["reviewThreadsTruncated"] == true,
            items,
            reactions: Reaction::read_all(&value["reactions"]),
            newest_commit: commits
                .iter()
                .filter_map(|commit| instant(&commit.at))
                .max(),
            commits,
        })
    }

    /// Whether a review was given before the latest commits (`isPullRequestVerdictStale`).
    pub fn stale(&self, comment: &Comment) -> bool {
        match (instant(&comment.created_at), self.newest_commit) {
            (Some(at), Some(newest)) => at < newest,
            _ => false,
        }
    }

    /// The places of the items that pass, for as long as neither changes.
    pub fn filtered(&self, filter: Filter) -> Vec<usize> {
        let items = self.items.iter().enumerate();
        items
            .filter(|(_, item)| item.passes(filter))
            .map(|(place, _)| place)
            .collect()
    }

    /// The last verdict of each person, the dismissed ones left out.
    pub(super) fn verdicts(&self) -> Vec<Verdict> {
        let mut latest: Vec<(&Comment, Outcome)> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        for comment in self.items.iter().flat_map(Item::comments) {
            let Some(outcome) = comment.outcome() else {
                continue;
            };
            // Two accounts that are gone are not known to be the same one.
            let who = comment
                .author
                .as_ref()
                .map_or(comment.id.as_str(), |a| &a.login);
            match places.get(who) {
                // The forges may send the reviews out of order.
                Some(&place) => {
                    let earlier = instant(&latest[place].0.created_at);
                    if earlier <= instant(&comment.created_at) {
                        latest[place] = (comment, outcome);
                    }
                }
                None => {
                    places.insert(who, latest.len());
                    latest.push((comment, outcome));
                }
            }
        }
        let standing = latest.into_iter();
        standing
            .filter(|(_, outcome)| *outcome != Outcome::Dismissed)
            .map(|(comment, outcome)| Verdict {
                person: comment.author.clone(),
                outcome,
                stale: self.stale(comment),
            })
            .collect()
    }

    /// Everything that happened, the newest first, comments that follow each other in one row
    /// (`groupPullRequestTimelineConversations`).
    pub(super) fn timeline(&self, detail: &Detail) -> Vec<Row> {
        let mut events = vec![(detail.created_at.as_str(), Event::Row(Row::Opened))];
        let commits = self.commits.iter().enumerate();
        events.extend(commits.map(|(place, commit)| {
            let row = Row::Commit(place);
            (commit.at.as_str(), Event::Row(row))
        }));
        let items = self.items.iter().enumerate();
        events.extend(items.map(|(place, item)| {
            let first = item.first();
            let event = match item.thread().is_none() && first.outcome().is_none() {
                true => Event::Comment(place),
                false => Event::Row(Row::Item(place)),
            };
            (first.created_at.as_str(), event)
        }));
        if let Some(at) = &detail.merged_at {
            events.push((at, Event::Row(Row::Merged)));
        } else if let Some(at) = &detail.closed_at {
            events.push((at, Event::Row(Row::Closed)));
        }
        let mut events: Vec<(i64, Event)> = events
            .into_iter()
            .map(|(at, event)| (instant(at).unwrap_or(0), event))
            .collect();
        events.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let mut rows: Vec<Row> = Vec::new();
        let mut together: Vec<usize> = Vec::new();
        for (_, event) in events {
            match event {
                Event::Comment(place) => together.push(place),
                Event::Row(row) => {
                    self.group(&mut together, &mut rows);
                    rows.push(row);
                }
            }
        }
        self.group(&mut together, &mut rows);
        rows
    }

    fn group(&self, together: &mut Vec<usize>, rows: &mut Vec<Row>) {
        if !together.is_empty() {
            let group = Group::of(std::mem::take(together), self);
            rows.push(Row::Comments(group));
        }
    }
}

/// What the timeline is made of, before the comments that follow each other are one row.
enum Event {
    Row(Row),
    Comment(usize),
}

fn read_commit(commit: &Value) -> Option<Commit> {
    let added = commit["additions"].as_u64();
    let removed = commit["deletions"].as_u64();
    Some(Commit {
        id: Some(line_of(&commit["oid"])).filter(|id| !id.is_empty())?,
        headline: line_of(&commit["messageHeadline"]),
        at: line_of(&commit["committedDate"]),
        authors: Person::read_all(&commit["authors"]),
        lines: (added.is_some() || removed.is_some())
            .then(|| (added.unwrap_or(0), removed.unwrap_or(0))),
    })
}

/// The comments with each thread at the time of its remark. A forge sends the comments of a thread
/// among the others too, or in their thread alone.
fn conversation<'a>(comments: Vec<Comment>, threads: impl Iterator<Item = &'a Value>) -> Vec<Item> {
    let known: HashMap<&str, &Comment> = comments.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut threads: Vec<(Option<i64>, Thread)> = threads
        .filter_map(|thread| read_thread(thread, &known))
        .map(|thread| (instant(&thread.comments[0].created_at), thread))
        .collect();
    threads.sort_by_key(|(at, _)| *at);
    let claimed: HashSet<String> = threads
        .iter()
        .flat_map(|(_, thread)| thread.comments.iter().map(|comment| comment.id.clone()))
        .collect();
    let mut items = Vec::with_capacity(comments.len());
    let mut threads = threads.into_iter().peekable();
    for comment in comments {
        if claimed.contains(&comment.id) {
            continue;
        }
        let at = instant(&comment.created_at);
        while let Some((_, thread)) =
            threads.next_if(|(then, _)| matches!((then, at), (Some(then), Some(at)) if *then < at))
        {
            items.push(Item::Thread(thread));
        }
        items.push(Item::Comment(comment));
    }
    items.extend(threads.map(|(_, thread)| Item::Thread(thread)));
    items
}

fn read_thread(value: &Value, known: &HashMap<&str, &Comment>) -> Option<Thread> {
    let path = Some(line_of(&value["path"])).filter(|path| !path.is_empty());
    let mut comments: Vec<Comment> = value["comments"]
        .as_array()?
        .iter()
        .filter_map(|comment| match known.get(comment["id"].as_str()?.trim()) {
            Some(comment) => Some((*comment).clone()),
            None => Some(Comment {
                path: path.clone(),
                // A thread says no kind of its comments (`pullRequestConversationItems`).
                kind: Some(CommentKind::Review),
                ..Comment::read(comment)?
            }),
        })
        .collect();
    if comments.is_empty() {
        return None;
    }
    comments.sort_by_cached_key(|comment| instant(&comment.created_at));
    let count = value["commentCount"].as_u64().unwrap_or(0);
    let left = count.saturating_sub(comments.len() as u64);
    Some(Thread {
        id: filled(&value["id"])?,
        path,
        line: value["line"].as_u64(),
        side: match value["side"].as_str() {
            Some("left") => Side::Old,
            _ => Side::New,
        },
        resolved: value["isResolved"] == true,
        resolvable: value["canResolve"] != false,
        outdated: value["isOutdated"] == true,
        more: (left > 0 || value["nextCommentsCursor"].is_string()).then_some(left),
        comments,
    })
}

impl Thread {
    /// Where the forge shows it.
    pub fn url(&self) -> Option<&str> {
        self.comments
            .iter()
            .find_map(|comment| comment.url.as_deref())
    }
}
