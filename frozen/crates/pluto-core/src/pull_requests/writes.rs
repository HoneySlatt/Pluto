//! What a reader does to a pull request, sent once and followed to its end (T3's
//! `usePullRequestActions.ts` and the writes of `pullRequests.*`).
//!
//! A write is never sent twice. One at a time leaves for a pull request, and the next one waits
//! until what the last did was read (`Unread`): a page from before a merge would offer it again.
//! When an answer is lost, with the connection or by its time, nobody knows whether it was done: the
//! page says so, and reads everything again from the forge.

use std::time::Instant;

use serde_json::{Value, json};

use super::Reference;
use super::cache::Request;
use super::rights::{Method, Ruling, Update};
use super::stacks::Scope;
use super::viewed::Press;
use crate::forge::{
    CommentKind, Feeling, Terms, readable_failure, says_nothing, without_blank_lines,
};
use crate::protocol::{NO_RECEIPT, UNKNOWN_REQUEST, UNNAMED_ERROR};

/// What starts the key of a write.
pub const KEY: &str = "pull-request-write:";
/// How many people or labels one request changes, by the contract.
const BATCH: usize = 25;
/// How many files, for what was read of them.
const MARKS: usize = 500;
/// How many pull requests keep what came of their last write.
const TOLD: usize = 32;

/// What follows a comment once it is posted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Close,
    Reopen,
}

/// Someone who can be asked for a review: their id on the forge, and whether it is a team.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub id: String,
    pub team: bool,
}

/// A comment on lines that goes with a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineComment {
    /// The name that it is kept by until the forge has it, and what is kept.
    pub kept: (String, String),
    /// As it is sent (`Remark::payload`).
    pub payload: Value,
}

/// One thing to do to a pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// `sha` is the commit that was read: the server refuses for any other.
    Merge {
        method: Method,
        sha: String,
    },
    /// It merges by itself once it can.
    Arm {
        method: Method,
        sha: String,
    },
    /// No longer by itself; out of the queue when it waits there.
    Disarm,
    /// It is merged with those below it in its stack: now, or by itself (`auto`) once all can be.
    MergeStack {
        method: Method,
        sha: String,
        auto: bool,
        scope: Scope,
    },
    /// The same for `Disarm`, by the number of the stack.
    DisarmStack(u64),
    /// The branches of a stack are written again, each on top of the one below it. It is asked of
    /// `top`, the last pull request of the stack.
    RebaseStack {
        top: u64,
        scope: Scope,
    },
    /// The branch takes what its base has since. `sha` is the commit that was read, when it is
    /// written again on top of it: a server that knows no such thing leaves it aside.
    Update {
        how: Update,
        sha: Option<String>,
    },
    Ready,
    Draft,
    Close,
    Reopen,
    Revert,
    DeleteBranch,
    ApproveWorkflows {
        sha: String,
    },
    /// Whether the maintainers may push to its branch.
    Maintainers(bool),
    Comment {
        body: String,
        after: Option<After>,
    },
    /// `Detail::review` makes it.
    Review {
        ruling: Ruling,
        body: String,
        sha: String,
        comments: Vec<LineComment>,
        /// The forge gets it in several requests, such as the summary as a comment of its own, then
        /// the verdict: it may refuse one after it took others.
        in_parts: bool,
    },
    Reply {
        thread: String,
        body: String,
    },
    /// The text of a comment that this account wrote.
    Edit {
        comment: String,
        kind: CommentKind,
        body: String,
    },
    Resolve {
        thread: String,
        resolved: bool,
    },
    React {
        /// The comment; `None` for the description.
        subject: Option<String>,
        feeling: Feeling,
        given: bool,
    },
    Title(String),
    Description(String),
    Reviewers {
        ask: Vec<Asked>,
        withdraw: Vec<Asked>,
    },
    /// By their names.
    Labels {
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// The files that the reader has read. They are the reader's own: the pull request stays as it
    /// was, and nothing of it is to be read again before the next write.
    Viewed(Vec<Press>),
}

type Step = (&'static str, Value);

fn action(name: &str, more: Value) -> Step {
    let mut fields = more;
    fields["action"] = json!(name);
    ("pullRequests.runAction", fields)
}

impl Write {
    /// The requests it takes, one after the other, without what names the pull request.
    fn steps(&self) -> Vec<Step> {
        let one = |method: &'static str, fields: Value| vec![(method, fields)];
        let act = |name: &str| vec![action(name, json!({}))];
        match self {
            Self::Merge { method, sha } => vec![action(
                "merge",
                json!({"mergeMethod": method.word(), "expectedHeadSha": sha}),
            )],
            Self::Arm { method, sha } => vec![action(
                "enable-auto-merge",
                json!({"mergeMethod": method.word(), "expectedHeadSha": sha}),
            )],
            Self::Disarm => act("disable-auto-merge"),
            Self::MergeStack {
                method,
                sha,
                auto,
                scope,
            } => {
                let mut fields = json!({"mergeMethod": method.word(), "expectedHeadSha": sha});
                scope.add_to(&mut fields);
                let name = if *auto { "enable-auto-merge" } else { "merge" };
                vec![action(name, fields)]
            }
            Self::DisarmStack(stack) => {
                vec![action("disable-auto-merge", json!({"stackNumber": stack}))]
            }
            Self::RebaseStack { top, scope } => {
                let mut fields = json!({"number": top, "updateMethod": "rebase"});
                scope.add_to(&mut fields);
                vec![action("update-branch", fields)]
            }
            Self::Update { how, sha } => {
                let mut fields = json!({"updateMethod": how.word()});
                if let Some(sha) = sha {
                    fields["expectedHeadSha"] = json!(sha);
                }
                vec![action("update-branch", fields)]
            }
            Self::Ready => act("ready"),
            Self::Draft => act("draft"),
            Self::Close => act("close"),
            Self::Reopen => act("reopen"),
            Self::Revert => act("revert"),
            Self::DeleteBranch => act("delete-branch"),
            Self::ApproveWorkflows { sha } => {
                vec![action("approve-workflows", json!({"expectedHeadSha": sha}))]
            }
            Self::Maintainers(may) => {
                one("pullRequests.update", json!({"maintainerCanModify": may}))
            }
            Self::Comment { body, after } => {
                let body = without_blank_lines(body);
                let mut steps = one("pullRequests.comment", json!({"body": body}));
                match after {
                    Some(After::Close) => steps.extend(act("close")),
                    Some(After::Reopen) => steps.extend(act("reopen")),
                    None => {}
                }
                steps
            }
            Self::Review {
                ruling,
                body,
                sha,
                comments,
                ..
            } => {
                let comments: Vec<&Value> = comments.iter().map(|one| &one.payload).collect();
                one(
                    "pullRequests.submitReview",
                    json!({"verdict": ruling.word(), "body": without_blank_lines(body),
                        "comments": comments, "expectedHeadSha": sha}),
                )
            }
            Self::Edit {
                comment,
                kind,
                body,
            } => one(
                "pullRequests.updateComment",
                json!({"commentId": comment, "kind": kind.word(), "body": body}),
            ),
            Self::Reply { thread, body } => one(
                "pullRequests.replyToThread",
                json!({"threadId": thread, "body": without_blank_lines(body)}),
            ),
            Self::Resolve { thread, resolved } => one(
                "pullRequests.setThreadResolution",
                json!({"threadId": thread, "resolved": resolved}),
            ),
            Self::React {
                subject,
                feeling,
                given,
            } => {
                let mut fields = json!({"content": feeling.word(), "reacted": given});
                if let Some(subject) = subject {
                    fields["subjectId"] = json!(subject);
                }
                one("pullRequests.setReaction", fields)
            }
            Self::Title(title) => one("pullRequests.update", json!({"title": title.trim()})),
            Self::Description(body) => one("pullRequests.update", json!({"body": body})),
            Self::Reviewers { ask, withdraw } => {
                // Those taken off first, as in T3: a forge may have room for so many.
                let some = |people: &[Asked], requested: bool| {
                    let batches = people.chunks(BATCH).map(move |people| {
                        let people: Vec<Value> = people
                            .iter()
                            .map(|one| {
                                let kind = if one.team { "team" } else { "user" };
                                json!({"id": one.id, "kind": kind})
                            })
                            .collect();
                        (
                            "pullRequests.requestReviewers",
                            json!({"reviewers": people, "requested": requested}),
                        )
                    });
                    batches.collect::<Vec<Step>>()
                };
                [some(withdraw, false), some(ask, true)].concat()
            }
            Self::Labels { add, remove } => {
                let some = |labels: &[String], applied: bool| {
                    let batches = labels.chunks(BATCH).map(move |labels| {
                        (
                            "pullRequests.setLabels",
                            json!({"labels": labels, "applied": applied}),
                        )
                    });
                    batches.collect::<Vec<Step>>()
                };
                [some(add, true), some(remove, false)].concat()
            }
            Self::Viewed(files) => {
                let batches = files.chunks(MARKS).map(|files| {
                    let files = files.iter().map(|file| {
                        let mut fields = json!({"path": file.path, "viewed": file.viewed});
                        if let Some(revision) = &file.revision {
                            fields["revision"] = json!(revision);
                        }
                        fields
                    });
                    let files: Vec<Value> = files.collect();
                    ("pullRequests.setFilesViewed", json!({"files": files}))
                });
                batches.collect()
            }
        }
    }

    /// Whether it may leave only for a server that holds it to the commit that was read.
    pub fn is_tied(&self) -> bool {
        matches!(
            self,
            Self::Merge { .. }
                | Self::Arm { .. }
                | Self::MergeStack { .. }
                | Self::RebaseStack { .. }
                | Self::Review { .. }
                | Self::ApproveWorkflows { .. }
        )
    }

    /// The pull requests that it changes together, when they are several.
    pub fn scope(&self) -> Option<&Scope> {
        match self {
            Self::MergeStack { scope, .. } | Self::RebaseStack { scope, .. } => Some(scope),
            _ => None,
        }
    }

    /// Whether a refusal may come after the forge took a part of it. The branches of a stack are
    /// written again one after the other (`cascadeRebaseStack`).
    fn is_half_sent(&self) -> bool {
        matches!(
            self,
            Self::Review { in_parts: true, .. } | Self::RebaseStack { .. }
        )
    }

    /// Whether the forge may be doing it though `said` is a refusal. It merges a stack by itself once
    /// that has started, and the server asks it how that goes (`runGitHubStackAction`): a question
    /// that is refused says nothing of the merge.
    fn may_have_started(&self, said: &str) -> bool {
        let refused = said.contains("refused the stack merge") || said == UNKNOWN_REQUEST;
        matches!(self, Self::MergeStack { auto: false, .. }) && !refused && !changed_nothing(said)
    }

    /// Whether the forge itself has to be read again after it: what the server keeps is dropped by
    /// a write of its own, but an updated branch gets its commit a moment later
    /// (`pullRequestActionNeedsHostRefresh`).
    pub fn needs_the_host(&self) -> bool {
        matches!(self, Self::Update { .. } | Self::RebaseStack { .. })
    }

    /// What shows what it did: the detail, the activity.
    fn shows_in(&self) -> (bool, bool) {
        match self {
            Self::Comment { after, .. } => (after.is_some(), true),
            Self::Review { .. } => (true, true),
            Self::Reply { .. } | Self::Edit { .. } | Self::Resolve { .. } | Self::React { .. } => {
                (false, true)
            }
            Self::Viewed(_) => (false, false),
            _ => (true, false),
        }
    }

    /// While it is on its way.
    pub fn doing(&self) -> &'static str {
        match self {
            Self::Merge { .. } | Self::MergeStack { auto: false, .. } => "Merging...",
            Self::Arm { .. } | Self::MergeStack { .. } => "Enabling...",
            Self::Disarm | Self::DisarmStack(_) => "Disabling...",
            Self::RebaseStack { .. } => "Rebasing...",
            Self::Update { .. } => "Updating...",
            Self::Ready | Self::Draft => "Updating...",
            Self::Close => "Closing...",
            Self::Reopen => "Reopening...",
            Self::Revert => "Reverting...",
            Self::DeleteBranch => "Deleting...",
            Self::ApproveWorkflows { .. } => "Approving...",
            Self::Comment { after, .. } => match after {
                None => "Posting...",
                Some(After::Close) => "Closing...",
                Some(After::Reopen) => "Reopening...",
            },
            Self::Review { .. } => "Submitting...",
            Self::Reply { .. } => "Replying...",
            Self::Maintainers(_)
            | Self::Edit { .. }
            | Self::Resolve { .. }
            | Self::React { .. }
            | Self::Title(_)
            | Self::Description(_)
            | Self::Reviewers { .. }
            | Self::Labels { .. }
            | Self::Viewed(_) => "Saving...",
        }
    }

    /// What is said once it is done.
    pub fn done(&self, terms: Terms) -> String {
        match self {
            // The forge may put it in its queue instead.
            Self::Merge { .. } => "Merge requested".into(),
            Self::Arm { .. } => "Auto-merge enabled".into(),
            Self::Disarm => "Auto-merge disabled".into(),
            // Merged, or put in the queue.
            Self::MergeStack { auto: false, .. } => "Stack merge requested".into(),
            Self::MergeStack { .. } => "Stack auto-merge enabled".into(),
            Self::DisarmStack(_) => "Stack auto-merge disabled".into(),
            Self::RebaseStack { .. } => "Stack rebased".into(),
            Self::Update { .. } => "Branch updated with the base branch".into(),
            Self::Ready => "Marked ready for review".into(),
            Self::Draft => "Converted to draft".into(),
            Self::Close => format!("{} closed", terms.title()),
            Self::Reopen => format!("{} reopened", terms.title()),
            Self::Revert => format!("Revert {} opened", terms.singular),
            Self::DeleteBranch => "Branch deleted".into(),
            Self::ApproveWorkflows { .. } => "Workflows approved".into(),
            Self::Maintainers(true) => "Maintainers can edit".into(),
            Self::Maintainers(false) => "Maintainers can no longer edit".into(),
            Self::Comment { after, .. } => match after {
                None => "Comment posted".into(),
                Some(After::Close) => format!("Comment posted, {} closed", terms.singular),
                Some(After::Reopen) => format!("Comment posted, {} reopened", terms.singular),
            },
            Self::Review { ruling, .. } => match ruling {
                Ruling::RequestChanges => "Changes requested".into(),
                _ => "Review submitted".into(),
            },
            Self::Reply { .. } => "Reply posted".into(),
            Self::Edit { .. } => "Comment saved".into(),
            Self::Resolve { resolved: true, .. } => "Conversation resolved".into(),
            Self::Resolve { .. } => "Conversation opened again".into(),
            Self::React { .. } => "Reaction saved".into(),
            Self::Title(_) => "Title saved".into(),
            Self::Description(_) => "Description saved".into(),
            Self::Reviewers { .. } => "Reviewers updated".into(),
            Self::Labels { .. } => "Labels updated".into(),
            Self::Viewed(_) => "Viewed files updated".into(),
        }
    }

    /// Small enough that the page alone tells that it is done.
    pub fn shows_by_itself(&self) -> bool {
        matches!(
            self,
            Self::Edit { .. }
                | Self::Resolve { .. }
                | Self::React { .. }
                | Self::Title(_)
                | Self::Description(_)
        )
    }

    /// What is said when it was refused.
    fn not_done(&self, terms: Terms) -> String {
        let one = terms.singular;
        match self {
            Self::Merge { .. } => format!("Could not merge this {one}"),
            Self::Arm { .. } => "Could not enable auto-merge".into(),
            Self::Disarm => "Could not disable auto-merge".into(),
            Self::MergeStack { auto: false, .. } => "Could not merge the stack".into(),
            Self::MergeStack { .. } => "Could not enable stack auto-merge".into(),
            Self::DisarmStack(_) => "Could not disable stack auto-merge".into(),
            Self::RebaseStack { .. } => "Could not rebase the stack".into(),
            Self::Update { .. } => "Could not update this branch".into(),
            Self::Ready => "Could not mark this ready for review".into(),
            Self::Draft => "Could not convert this to a draft".into(),
            Self::Close => format!("Could not close this {one}"),
            Self::Reopen => format!("Could not reopen this {one}"),
            Self::Revert => format!("Could not open a revert {one}"),
            Self::DeleteBranch => "Could not delete this branch".into(),
            Self::ApproveWorkflows { .. } => "Could not approve workflows".into(),
            Self::Maintainers(_) => "Could not save maintainer access".into(),
            Self::Comment { .. } => "Could not post the comment".into(),
            Self::Review { .. } => "The review could not be submitted".into(),
            Self::Reply { .. } => "The reply could not be posted".into(),
            Self::Edit { .. } => "The comment could not be saved".into(),
            Self::Resolve { .. } => "The conversation could not be updated".into(),
            Self::React { .. } => "The reaction could not be saved".into(),
            Self::Title(_) => "The title could not be saved".into(),
            Self::Description(_) => "Could not save the description".into(),
            Self::Reviewers { .. } => "Could not update the reviewers".into(),
            Self::Labels { .. } => "Could not update the labels".into(),
            Self::Viewed(_) => "Could not update viewed files".into(),
        }
    }

    /// What to look at when the forge's tool failed without a word of why (T3's hints).
    fn check(&self, terms: Terms) -> String {
        match self {
            Self::Merge { .. } | Self::MergeStack { auto: false, .. } => "Check that you have \
                write access, that the checks it requires have passed, and that the branch is not \
                conflicting."
                .into(),
            Self::RebaseStack { .. } => {
                "A rebase stops at the first commit that does not apply cleanly.".into()
            }
            Self::Arm { .. } | Self::MergeStack { .. } => {
                "Check that auto-merge is enabled for this repository and that \
                you have write access."
                    .into()
            }
            Self::Update {
                how: Update::Rebase,
                ..
            } => "A rebase stops at the first commit that does not \
                apply cleanly; updating with a merge commit may still work."
                .into(),
            Self::Update { .. } => {
                "Check that you have write access, and that the base branch has not \
                diverged in a way the host cannot merge."
                    .into()
            }
            Self::Close => "Check that you have write access, or that you opened it.".into(),
            Self::Reopen => {
                "Check that you have write access, and that the branch still exists.".into()
            }
            Self::Revert => format!(
                "Check that you have write access and that this {} was merged on the host.",
                terms.singular
            ),
            Self::DeleteBranch => "Check that you have write access to the source repository and \
                that the branch has not moved since this page loaded."
                .into(),
            Self::ApproveWorkflows { .. } => "Check that you have Actions write access and that \
                these workflow runs are still awaiting approval."
                .into(),
            Self::Review { .. }
            | Self::Comment { .. }
            | Self::Reply { .. }
            | Self::Edit { .. }
            | Self::Title(_)
            | Self::Description(_) => "What you wrote is still here to try again.".into(),
            _ => "Check that you have write access to this repository.".into(),
        }
    }

    /// What nobody knows, once its answer is lost.
    fn whether(&self, terms: Terms) -> String {
        let one = terms.singular;
        match self {
            Self::Merge { .. } => format!("whether the {one} was merged"),
            Self::Arm { .. } => "whether auto-merge was enabled".into(),
            Self::Disarm => "whether auto-merge was disabled".into(),
            Self::MergeStack { auto: false, .. } => "whether the stack was merged".into(),
            Self::MergeStack { .. } => "whether stack auto-merge was enabled".into(),
            Self::DisarmStack(_) => "whether stack auto-merge was disabled".into(),
            Self::RebaseStack { .. } => "whether the stack was rebased".into(),
            Self::Update { .. } => "whether the branch was updated".into(),
            Self::Ready => "whether it was marked ready for review".into(),
            Self::Draft => "whether it was converted to a draft".into(),
            Self::Close => format!("whether the {one} was closed"),
            Self::Reopen => format!("whether the {one} was reopened"),
            Self::Revert => format!("whether a revert {one} was opened"),
            Self::DeleteBranch => "whether the branch was deleted".into(),
            Self::ApproveWorkflows { .. } => "whether the workflows were approved".into(),
            Self::Maintainers(_) => "whether maintainer access was saved".into(),
            Self::Comment { .. } => "whether the comment was posted".into(),
            Self::Review { .. } => "whether the review was submitted".into(),
            Self::Reply { .. } => "whether the reply was posted".into(),
            Self::Edit { .. } => "whether the comment was saved".into(),
            Self::Resolve { .. } => "whether the conversation was updated".into(),
            Self::React { .. } => "whether the reaction was saved".into(),
            Self::Title(_) => "whether the title was saved".into(),
            Self::Description(_) => "whether the description was saved".into(),
            Self::Reviewers { .. } => "whether the reviewers were updated".into(),
            Self::Labels { .. } => "whether the labels were updated".into(),
            Self::Viewed(_) => "whether the viewed files were updated".into(),
        }
    }
}

/// How a write ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Done,
    /// The forge or the server said no, in these words.
    Refused(String),
    /// The forge said no, in these words, but a part may have been done before.
    Partly(String),
    /// It may have been done. What was said instead of an answer, when something was.
    Unknown(String),
}

/// A write that is over, on its pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    pub reference: Reference,
    pub write: Write,
    pub ending: Ending,
    /// How many of its requests were done before the last one.
    pub steps: usize,
}

impl Settled {
    /// The comment of a "Close with comment" is posted, whatever became of the rest.
    fn comment_posted(&self) -> Option<After> {
        match &self.write {
            Write::Comment { after, .. } if self.steps > 0 => *after,
            _ => None,
        }
    }

    /// Nobody knows what was done.
    pub fn in_doubt(&self) -> bool {
        matches!(self.ending, Ending::Unknown(_))
    }

    /// Whether the words that it carried are on the forge.
    pub fn words_sent(&self) -> bool {
        self.ending == Ending::Done || self.comment_posted().is_some()
    }

    /// What is said of it, and why: plain text, however long the forge's words are.
    pub fn told(&self, terms: Terms) -> (String, Option<String>) {
        let half = self.comment_posted().map(|after| match after {
            After::Close => (Write::Close, "close"),
            After::Reopen => (Write::Reopen, "reopen"),
        });
        match (&self.ending, half) {
            (Ending::Done, _) => (self.write.done(terms), None),
            (Ending::Refused(said), Some((_, verb))) => (
                format!(
                    "The comment was posted, but the host did not {verb} this {}",
                    terms.singular
                ),
                Some(why(said)),
            ),
            (Ending::Refused(said), None) => {
                let mut why = why(said);
                if self.steps > 0 {
                    why.push_str(" Some of the changes were made before.");
                }
                (self.write.not_done(terms), Some(why))
            }
            (Ending::Partly(said), _) if self.write.scope().is_some() => (
                "The stack was not rebased whole: some of its branches may already be".into(),
                Some(format!("{} Look at them before you do it over.", why(said))),
            ),
            (Ending::Partly(said), _) => {
                let on_lines =
                    matches!(&self.write, Write::Review { comments, .. } if !comments.is_empty());
                let title = match on_lines {
                    true => "The review was not submitted whole: some of it may already be posted",
                    false => {
                        "The review was not submitted, but its summary may already be posted as a \
                         comment"
                    }
                };
                let look = "Look at the comments before you send it again.";
                (title.into(), Some(format!("{} {look}", why(said))))
            }
            (Ending::Unknown(said), half) => {
                let (posted, rest) = match &half {
                    Some((rest, _)) => ("The comment was posted. ", rest),
                    None => ("", &self.write),
                };
                let said = readable_failure(said);
                let lost = if said.is_empty() {
                    "The answer was lost"
                } else {
                    "No clear answer came"
                };
                let title = format!("{posted}{lost}: it is not known {}", rest.whether(terms));
                const ONCE: &str =
                    "It was sent once and is not sent again. Look before doing it over.";
                let why = match (said.is_empty(), says_nothing(&said)) {
                    (true, _) => ONCE.to_owned(),
                    // A refusal without a word is the likeliest: what to look at is told as well.
                    (_, true) => format!(
                        "The host's tool failed without a reason. {ONCE} {}",
                        rest.check(terms)
                    ),
                    _ => format!("{said} {ONCE}"),
                };
                (title, Some(why))
            }
        }
    }
}

fn why(said: &str) -> String {
    match said == UNKNOWN_REQUEST {
        true => "This server is too old for it. Update it first.".into(),
        false => readable_failure(said),
    }
}

/// Whether what the server says of a failure leaves open what was done: a forge that was not reached
/// to the end, broke as it worked or gave an answer that was not read, and a tool that gave no
/// reason. For a tool, the server has the same words for a refusal and for the time it cuts it at
/// (`GitLabCliCommandError.fromVcsError`).
fn leaves_doubt(said: &str) -> bool {
    /// What is said of it by the hosts of T3's server (`source-control-*/src/server/`), then by the
    /// forges themselves. A word too many costs the reader a look at the page, one that is missing
    /// a comment posted twice.
    const CUT: [&str; 27] = [
        // It goes on without the server (`GitHubStackMergePendingError`).
        "still running",
        // On its way.
        "could not reach",
        "failed to send",
        "api request failed",
        "timed out",
        "timeout",
        "deadline exceeded",
        "respond to your request",
        "connection reset",
        "connection closed",
        "socket hang up",
        // On the way back.
        "after the server answered",
        "size limit",
        "oversized",
        "too large to read",
        "cannot read",
        "unreadable",
        "invalid response",
        "returned invalid",
        "returned no ",
        "did not return",
        "response pointed at",
        // At the forge.
        "something went wrong",
        "server error",
        "bad gateway",
        "service unavailable",
        "temporarily unavailable",
    ];
    let words = said.to_lowercase();
    match answered(&words) {
        // It answered that it did not do it, unless it gave up waiting for the request.
        Some(status) => !(400..500).contains(&status) || status == 408,
        None => says_nothing(&readable_failure(said)) || CUT.iter().any(|cut| words.contains(cut)),
    }
}

/// The status that a forge answered with, when `words` say it: "HTTP 502".
fn answered(words: &str) -> Option<u16> {
    words.split("http ").skip(1).find_map(|rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        (digits == 3).then(|| rest[..digits].parse().ok())?
    })
}

/// Whether it was refused before the forge was asked to change anything: the commit is no longer the
/// last one (`pinnedHead` of `PullRequestService.ts`), or the stack is another one, or its first
/// branch already stands in the way (`githubStackActions.ts`, `githubStackRebase.ts`, `runStackAction`
/// of `GitCafePullRequestProvider.ts`).
fn changed_nothing(said: &str) -> bool {
    const BEFORE: [&str; 6] = [
        "Review the new commits first.",
        "The stack changed. Refresh it",
        "The stack changed since it was read.",
        "You cannot update every branch in this stack.",
        "This operation is not supported for this stack.",
        " 0 layers",
    ];
    BEFORE.iter().any(|words| said.contains(words))
}

/// A write on its way.
#[derive(Debug)]
struct Going {
    reference: Reference,
    write: Write,
    steps: Vec<Step>,
    at: usize,
    serial: u64,
}

/// What has to be read of a pull request before anything more is done to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unread {
    pub since: Instant,
    /// It is not known what was done: all of it is read again, from the forge itself.
    pub doubt: bool,
    pub detail: bool,
    pub activity: bool,
}

/// What came of a write, kept for the pages that tell it.
#[derive(Debug)]
struct Told {
    settled: Settled,
    /// The pull requests that these are of, and what is to be read of each before anything more is
    /// done to it: the one that it was asked from, and the others of its stack when nobody knows
    /// what became of them.
    pages: Vec<(Reference, Option<Unread>)>,
}

/// What an answer brings.
#[derive(Debug, PartialEq)]
pub enum Answered {
    /// The next of its requests.
    Next(Request),
    Settled(Box<Settled>),
    /// It is for a write that nobody waits for any more.
    Nobody,
}

/// The writes on their way, and what came of the last one for each pull request.
#[derive(Debug, Default)]
pub struct Writes {
    going: Vec<Going>,
    told: Vec<Told>,
    /// Never given twice: a late answer meets nothing.
    serial: u64,
}

impl Writes {
    /// The request that starts `write`; `None` while another is on its way for this pull request,
    /// or as long as what the last one did was not read.
    pub fn start(&mut self, reference: &Reference, write: Write) -> Option<Request> {
        // Marks leave by themselves, and whatever the last write did says nothing of them.
        let marks = matches!(write, Write::Viewed(_));
        let changed = changed_by(reference, &write);
        let mut going = self.going.iter();
        if going.any(|one| changed.iter().any(|reference| one.changes(reference)))
            || !marks && self.unread(reference).is_some()
            || !marks && changed.iter().any(|one| self.in_doubt(one))
        {
            return None;
        }
        let steps = write.steps();
        if steps.is_empty() {
            return None;
        }
        // What the reader is told of the last write stays.
        if !marks {
            self.dismiss(reference);
        }
        self.serial += 1;
        let going = Going {
            reference: reference.clone(),
            write,
            steps,
            at: 0,
            serial: self.serial,
        };
        let request = going.request();
        self.going.push(going);
        request
    }

    /// The write on its way for a pull request, or done and not yet read.
    pub fn busy(&self, reference: &Reference) -> Option<&Write> {
        let going = self.going.iter().find(|one| one.changes(reference));
        going.map(|one| &one.write).or_else(|| {
            let (settled, unread) = self.of(reference)?;
            (unread.is_some() && settled.ending == Ending::Done).then_some(&settled.write)
        })
    }

    /// What its page tells: what is to be read first, if anything is.
    fn of(&self, reference: &Reference) -> Option<(&Settled, Option<Unread>)> {
        let pages = self.told.iter().flat_map(|told| {
            let pages = told.pages.iter();
            pages.map(|(of, unread)| (of, (&told.settled, *unread)))
        });
        let own = pages.filter(|(of, _)| of.same_place(reference));
        own.map(|(_, told)| told)
            .min_by_key(|(_, unread)| unread.is_none())
    }

    /// What came of the last one when it was not done, until it is dismissed or another starts.
    pub fn told(&self, reference: &Reference) -> Option<&Settled> {
        let (settled, _) = self.of(reference)?;
        (settled.ending != Ending::Done).then_some(settled)
    }

    /// What is to be read before the next one.
    pub fn unread(&self, reference: &Reference) -> Option<Unread> {
        self.of(reference)?.1
    }

    /// Nobody knows what the last one did to it, and its page was not read since.
    pub fn in_doubt(&self, reference: &Reference) -> bool {
        self.unread(reference).is_some_and(|unread| unread.doubt)
    }

    /// What was to be read has been.
    pub fn read(&mut self, reference: &Reference) {
        for (of, unread) in self.told.iter_mut().flat_map(|told| &mut told.pages) {
            if of.same_place(reference) {
                *unread = None;
            }
        }
    }

    /// Whoever read what came of the last one is done with it; not while it is in doubt.
    pub fn dismiss(&mut self, reference: &Reference) {
        for told in &mut self.told {
            let done = |of: &Reference| of.same_place(reference);
            told.pages
                .retain(|(of, unread)| unread.is_some() || !done(of));
        }
        self.told.retain(|told| !told.pages.is_empty());
    }

    /// The answer to a request; `None` when it is not one of these.
    pub fn answer(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
        now: Instant,
    ) -> Option<Answered> {
        let serial: Option<u64> = key.strip_prefix(KEY)?.parse().ok();
        let place = self.going.iter().position(|one| Some(one.serial) == serial);
        let Some(place) = place else {
            return Some(Answered::Nobody);
        };
        let ending = match result {
            Ok(_) => {
                self.going[place].at += 1;
                self.serial += 1;
                self.going[place].serial = self.serial;
                if let Some(next) = self.going[place].request() {
                    return Some(Answered::Next(next));
                }
                Ending::Done
            }
            Err(said) if said == NO_RECEIPT || said == UNNAMED_ERROR => {
                Ending::Unknown(String::new())
            }
            Err(said) if leaves_doubt(said) || self.going[place].write.may_have_started(said) => {
                Ending::Unknown(said.clone())
            }
            Err(said) if self.going[place].write.is_half_sent() && !changed_nothing(said) => {
                Ending::Partly(said.clone())
            }
            Err(said) => Ending::Refused(said.clone()),
        };
        let going = self.going.swap_remove(place);
        Some(Answered::Settled(Box::new(self.settle(going, ending, now))))
    }

    fn settle(&mut self, going: Going, ending: Ending, now: Instant) -> Settled {
        let settled = Settled {
            steps: match ending {
                Ending::Done => going.steps.len(),
                _ => going.at,
            },
            reference: going.reference,
            write: going.write,
            ending,
        };
        if matches!(settled.write, Write::Viewed(_)) {
            return settled;
        }
        let doubt = settled.in_doubt();
        let half = matches!(settled.ending, Ending::Partly(_));
        let (detail, activity) = settled.write.shows_in();
        let unread = Unread {
            since: now,
            doubt,
            detail: detail || doubt,
            activity: activity || doubt,
        };
        if self.told.len() >= TOLD {
            self.told.remove(0);
        }
        // What was refused changed nothing: the reader may try again at once.
        let own = (doubt || half || settled.steps > 0).then_some(unread);
        let mut changed = changed_by(&settled.reference, &settled.write);
        if !doubt && !half {
            changed.truncate(1);
        }
        self.told.push(Told {
            pages: changed.into_iter().map(|of| (of, own)).collect(),
            settled: settled.clone(),
        });
        settled
    }

    /// The connection is gone, and the answers with it: none of what was on its way is sent again.
    pub fn lost(&mut self, now: Instant) -> Vec<Settled> {
        let going = std::mem::take(&mut self.going);
        going
            .into_iter()
            .map(|one| self.settle(one, Ending::Unknown(String::new()), now))
            .collect()
    }

    /// Another server has none of these pull requests. What was on its way for the last one is
    /// given back, its end unknown.
    pub fn forget(&mut self, now: Instant) -> Vec<Settled> {
        let settled = self.lost(now);
        self.told.clear();
        settled
    }
}

/// The pull requests that `write` changes: the one that it is for, then the others of its stack.
pub fn changed_by(reference: &Reference, write: &Write) -> Vec<Reference> {
    let others = write.scope().into_iter().flat_map(|scope| &scope.heads);
    let others = others.map(|(number, _)| Reference {
        number: *number,
        ..reference.clone()
    });
    let mut changed = vec![reference.clone()];
    changed.extend(others.filter(|other| other.number != reference.number));
    changed
}

impl Going {
    fn changes(&self, reference: &Reference) -> bool {
        let own = &self.reference;
        own.same_place(reference)
            || self
                .write
                .scope()
                .is_some_and(|scope| scope.holds(reference.number))
                && own.beside(reference.host.as_deref(), &reference.repository)
    }

    fn request(&self) -> Option<Request> {
        let (method, fields) = self.steps.get(self.at)?;
        let mut payload = self.reference.payload();
        for (name, value) in fields.as_object()? {
            payload[name] = value.clone();
        }
        Some(Request {
            key: format!("{KEY}{}", self.serial),
            method,
            payload,
        })
    }
}
