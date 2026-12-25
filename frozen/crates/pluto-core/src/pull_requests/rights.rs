//! What may be done to a pull request: what its forge can do and this account is let do, by the words
//! of both (`PullRequestCapabilities`, `PullRequestViewerPermissions`). What either does not say is
//! not offered, and a word that this version does not know is no action at all.

use serde_json::Value;

use super::stacks::same_commit;
use super::viewed::Keeper;
use super::writes::{After, LineComment, Write};
use super::{ChecksState, Detail, Mergeability, State};
use crate::forge::{Comment, Person, line_of, words};
use crate::version::server_behind;

words! {
    /// `PullRequestAction`.
    Action {
        Merge = "merge",
        Ready = "ready",
        Draft = "draft",
        Close = "close",
        Reopen = "reopen",
        DeleteBranch = "delete-branch",
        UpdateBranch = "update-branch",
        EnableAutoMerge = "enable-auto-merge",
        DisableAutoMerge = "disable-auto-merge",
        Revert = "revert",
        ApproveWorkflows = "approve-workflows",
    }
}
words! {
    /// How the commits land (`PullRequestMergeMethod`).
    Method {
        Merge = "merge",
        Squash = "squash",
        Rebase = "rebase",
        FastForward = "fast-forward",
    }
}
words! {
    /// How a branch takes what its base has since (`PullRequestUpdateMethod`).
    Update { Merge = "merge", Rebase = "rebase" }
}
words! {
    /// What a review says (`PullRequestReviewVerdict`).
    Ruling {
        Comment = "comment",
        Approve = "approve",
        RequestChanges = "request-changes",
    }
}

impl Method {
    /// "Squash and merge".
    pub fn label(&self) -> &str {
        match self {
            Self::Merge => "Merge",
            Self::Squash => "Squash and merge",
            Self::Rebase => "Rebase and merge",
            Self::FastForward => "Fast-forward merge",
            Self::Unknown(word) => word,
        }
    }

    /// What becomes of the commits, for who is asked.
    pub fn about(&self) -> &str {
        match self {
            Self::Merge => "Every commit, joined by a merge commit",
            Self::Squash => "All the commits as a single one",
            Self::Rebase => "Every commit again, on top of the base",
            Self::FastForward => "Every commit as it is, without a merge commit",
            Self::Unknown(_) => "",
        }
    }
}

impl Ruling {
    pub fn label(&self) -> &str {
        match self {
            Self::Comment => "Comment",
            Self::Approve => "Approve",
            Self::RequestChanges => "Request changes",
            Self::Unknown(word) => word,
        }
    }
}

/// The first release sure to refuse a write made for other commits than its head (`expectedHeadSha`):
/// 0.1.12 brought it, and one of its nightlies may come before that. No capability tells it.
const PINS: &str = "0.1.13";

/// Whether the server of `config` ties a merge and a review to the commit that was read. An older
/// one ignores what it is told of it, and one that does not say its version may be either.
pub fn pins_commits(config: &Value) -> bool {
    let version = config["environment"]["serverVersion"].as_str();
    version.is_some_and(|version| !version.trim().is_empty() && !server_behind(version, PINS))
}

/// What the forge can do and the account may, of the words that this version knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    actions: Vec<Action>,
    /// Those the forge has and the repository allows, in the forge's order.
    pub methods: Vec<Method>,
    pub updates: Vec<Update>,
    /// The forge gives what the pull request changes.
    pub diff: bool,
    /// Who keeps which files were read.
    pub viewed: Option<Keeper>,
    pub comment: bool,
    pub reply: bool,
    /// A thread may still say that it is not to be resolved.
    pub resolve: bool,
    pub rulings: Vec<Ruling>,
    /// A review takes comments on lines, and on several of them at once.
    pub comment_lines: bool,
    pub comment_ranges: bool,
    /// The forge lets comments be changed: which ones, `edits` says.
    pub edit_comments: bool,
    /// Who this account is on the forge.
    viewer: String,
    /// The forge keeps the approval of this account without counting it.
    pub advisory: bool,
    pub reviewers: bool,
    /// The forge looks for people by itself, past those it sent.
    pub search_people: bool,
    pub labels: bool,
    pub edit: bool,
    pub maintainers: bool,
    pub reactions: bool,
    /// The forge has pull requests that go into one another, and merges those below with one.
    pub stacks: bool,
    /// It does so when it is told which ones; else a merge brings them by itself.
    pub stack_merges: bool,
    /// It may do it by itself, once they all can be.
    pub stack_arms: bool,
    /// Their branches can all be written again at once.
    pub stack_rebases: bool,
    /// The forge keeps things with a pull request, which the server reads.
    pub(super) artifacts: bool,
}

/// The words of a list that `of` knows, each once.
fn known<T: PartialEq>(value: &Value, of: impl Fn(&str) -> Option<T>) -> Vec<T> {
    let mut all = Vec::new();
    for word in value.as_array().into_iter().flatten() {
        if let Some(one) = word.as_str().and_then(&of)
            && !all.contains(&one)
        {
            all.push(one);
        }
    }
    all
}

/// The words that both lists hold, in the order of the first.
fn both<T: PartialEq>(one: Vec<T>, other: &[T]) -> Vec<T> {
    one.into_iter()
        .filter(|word| other.contains(word))
        .collect()
}

impl Rights {
    /// Of a `PullRequestDetail`.
    pub(super) fn read(value: &Value) -> Self {
        let (host, own) = (&value["capabilities"], &value["viewerPermissions"]);
        let action = |word: &str| match Action::of(word) {
            Action::Unknown(_) => None,
            action => Some(action),
        };
        let method = |word: &str| match Method::of(word) {
            Method::Unknown(_) => None,
            method => Some(method),
        };
        let update = |word: &str| match Update::of(word) {
            Update::Unknown(_) => None,
            update => Some(update),
        };
        let ruling = |word: &str| match Ruling::of(word) {
            Ruling::Unknown(_) => None,
            ruling => Some(ruling),
        };
        let actions = both(
            known(&host["actions"], action),
            &known(&own["actions"], action),
        );
        let allowed = &value["mergeCapabilities"];
        let mut methods = known(&host["mergeMethods"], method);
        methods.retain(|method| allowed[method.word()] == true);
        // `canEditPullRequest`: a forge that does not say lets its author, and who may merge.
        let login = line_of(&value["viewer"]);
        let author = Person::read(&value["author"]).map(|author| author.login);
        let author = author.is_some_and(|author| author.eq_ignore_ascii_case(&login));
        let edits = match own["editChangeRequest"].as_bool() {
            Some(edits) => edits,
            None => author || actions.contains(&Action::Merge),
        };
        let comment = host["comment"] == true && own["comment"] == true;
        let stacks_act = host["stacks"] == true && host["stackActions"] == true;
        Self {
            comment_lines: host["review"]["inlineComment"] == true && own["comment"] == true,
            comment_ranges: host["review"]["rangeComment"] == true,
            edit_comments: host["edit"]["comment"] == true,
            viewer: login,
            methods,
            updates: both(
                known(&host["updateMethods"], update),
                &known(&own["updateMethods"], update),
            ),
            diff: host["diff"] == true,
            viewed: match host["viewedFiles"].as_str().map(Keeper::of) {
                Some(Keeper::Unknown(_)) | None => None,
                keeper => keeper,
            },
            comment,
            reply: host["review"]["reply"] == true && own["comment"] == true,
            resolve: host["review"]["resolve"] == true && own["resolve"] == true,
            rulings: both(
                known(&host["review"]["verdicts"], ruling),
                &known(&own["verdicts"], ruling),
            ),
            advisory: own["approvalAdvisory"] == true,
            reviewers: host["reviewers"]["request"] == true
                && host["reviewers"]["listCandidates"] == true
                && own["requestReviewers"] == true,
            search_people: host["reviewers"]["searchCandidates"] == true,
            // Absent, a permission on labels is not refused (`viewerPermissions.labels !== false`):
            // the forge has then said who the account is at least.
            labels: host["labels"] == true && own.is_object() && own["labels"] != false,
            edit: host["edit"]["changeRequest"] == true && own.is_object() && edits,
            maintainers: host["edit"]["maintainerEdits"] == true && own["maintainerEdits"] == true,
            reactions: host["reactions"] == true && own.is_object(),
            stacks: host["stacks"] == true,
            stack_merges: stacks_act,
            stack_arms: stacks_act && host["stackAutoMerge"] == true,
            stack_rebases: stacks_act && own["stackRebase"] == true,
            artifacts: host["artifacts"] == true,
            actions,
        }
    }

    pub fn can(&self, action: &Action) -> bool {
        self.actions.contains(action)
    }

    /// Whether this account may change the text of `comment`: what the forge says of it, or its own
    /// ones (`canEditPullRequestComment`).
    pub fn edits(&self, comment: &Comment) -> bool {
        let own = || {
            let author = comment.author.as_ref();
            !self.viewer.is_empty()
                && author.is_some_and(|author| author.login.eq_ignore_ascii_case(&self.viewer))
        };
        self.edit_comments && comment.kind.is_some() && comment.editable.unwrap_or_else(own)
    }
}

/// What the button of a pull request does (`resolvePullRequestPrimaryControl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    Resolve,
    Ready,
    /// It merges by itself, or waits in the queue: there is nothing to press.
    Armed,
    Arm,
    Merge,
}

impl Detail {
    /// What comes next for it, by T3's order: its conflicts, its draft, then its merge.
    pub fn primary(&self) -> Option<Primary> {
        if self.state != State::Open {
            return None;
        }
        if self.conflicts() {
            return Some(Primary::Resolve);
        }
        if self.draft {
            return self.rights.can(&Action::Ready).then_some(Primary::Ready);
        }
        if self.armed() {
            return Some(Primary::Armed);
        }
        if self.rights.methods.is_empty() {
            return None;
        }
        let waits = !matches!(
            self.checks_sum.state,
            ChecksState::None | ChecksState::Passing
        );
        if self.auto_merge_off && waits && self.rights.can(&Action::EnableAutoMerge) {
            return Some(Primary::Arm);
        }
        self.rights.can(&Action::Merge).then_some(Primary::Merge)
    }

    /// It merges by itself once it can.
    pub fn armed(&self) -> bool {
        self.auto_merge.is_some() || self.queue.is_some()
    }

    /// Nothing but its checks and its reviews stands before its merge.
    fn lands(&self) -> bool {
        self.state == State::Open && !self.draft && !self.conflicts()
    }

    /// Whether `write` may be sent for it as it was last read: a page or a dialog may be older than
    /// what the forge has said since.
    pub fn may(&self, write: &Write) -> bool {
        let rights = &self.rights;
        let open = self.state == State::Open;
        let can = |action: Action| rights.can(&action);
        let at = |sha: &str| self.sha.as_deref() == Some(sha);
        match write {
            Write::Merge { method, sha } => {
                self.lands()
                    && self.queue.is_none()
                    && can(Action::Merge)
                    && rights.methods.contains(method)
                    && at(sha)
            }
            Write::Arm { method, sha } => {
                self.lands()
                    && !self.armed()
                    && can(Action::EnableAutoMerge)
                    && rights.methods.contains(method)
                    && at(sha)
            }
            Write::Disarm => open && self.armed() && can(Action::DisableAutoMerge),
            Write::MergeStack {
                method,
                sha,
                auto,
                scope,
            } => {
                let allowed = match auto {
                    true => rights.stack_arms && !self.armed() && can(Action::EnableAutoMerge),
                    false => rights.stack_merges && self.queue.is_none() && can(Action::Merge),
                };
                // The last of those that it names is this one, at the commit that was read.
                let own = scope
                    .heads
                    .last()
                    .is_some_and(|(number, head)| *number == self.number && same_commit(head, sha));
                self.lands() && allowed && rights.methods.contains(method) && at(sha) && own
            }
            Write::DisarmStack(_) => {
                open && self.armed() && rights.stack_arms && can(Action::DisableAutoMerge)
            }
            Write::RebaseStack { scope, .. } => rights.stack_rebases && !scope.heads.is_empty(),
            Write::Update { how, sha } => {
                open && self.behind.is_some()
                    && self.mergeability == Mergeability::Mergeable
                    && can(Action::UpdateBranch)
                    && rights.updates.contains(how)
                    && sha.as_ref().is_none_or(|sha| at(sha))
            }
            Write::Ready => open && self.draft && can(Action::Ready),
            Write::Draft => open && !self.draft && can(Action::Draft),
            Write::Close => open && can(Action::Close),
            Write::Reopen => self.state == State::Closed && can(Action::Reopen),
            Write::Revert => self.state == State::Merged && can(Action::Revert),
            Write::DeleteBranch => {
                matches!(self.state, State::Closed | State::Merged)
                    && self.deletes_branch
                    && can(Action::DeleteBranch)
            }
            Write::ApproveWorkflows { sha } => {
                open && self.approvals > 0 && can(Action::ApproveWorkflows) && at(sha)
            }
            Write::Maintainers(_) => open && rights.maintainers && self.maintainers_push.is_some(),
            Write::Comment { after, .. } => {
                rights.comment
                    && match after {
                        None => true,
                        Some(After::Close) => self.may(&Write::Close),
                        Some(After::Reopen) => self.may(&Write::Reopen),
                    }
            }
            Write::Review {
                ruling,
                sha,
                comments,
                ..
            } => {
                open && rights.rulings.contains(ruling)
                    && at(sha)
                    && (comments.is_empty() || rights.comment_lines)
            }
            Write::Reply { .. } => rights.reply,
            Write::Edit { .. } => rights.edit_comments,
            Write::Resolve { .. } => rights.resolve,
            Write::React { .. } => rights.reactions,
            Write::Title(_) | Write::Description(_) => rights.edit,
            Write::Reviewers { .. } => rights.reviewers,
            Write::Labels { .. } => rights.labels,
            Write::Viewed(_) => rights.viewed.is_some(),
        }
    }

    /// A review of the commit `sha`, as its forge takes it.
    pub fn review(
        &self,
        ruling: Ruling,
        body: String,
        sha: String,
        comments: Vec<LineComment>,
    ) -> Write {
        // One request takes all of it, for these (`submitReview` of each host's provider).
        let at_once = match self.provider.as_str() {
            "github" | "forgejo" | "gitcafe" | "tanstack-source" | "cursor-origin" => true,
            // It asks for changes before it comments, line by line then as a whole, and approves
            // after.
            "gitlab" => ruling == Ruling::RequestChanges && comments.is_empty(),
            // Bitbucket comments, then gives the verdict. Another one may do the same.
            _ => false,
        };
        // A comment alone is a single request everywhere.
        let several = !comments.is_empty() || ruling != Ruling::Comment && !body.trim().is_empty();
        Write::Review {
            in_parts: several && !at_once,
            ruling,
            body,
            sha,
            comments,
        }
    }

    /// Whether its forge refuses that verdict without a summary, whatever is said of the lines
    /// (`reviewSummaryRequired`).
    pub fn needs_summary(&self, ruling: &Ruling) -> bool {
        self.provider == "forgejo" && *ruling == Ruling::RequestChanges
    }

    /// Whether what this account may do is tied to a commit: a server that cannot do that offers
    /// none of it.
    pub fn acts_on_commits(&self) -> bool {
        let can = |action: Action| self.rights.can(&action);
        self.state == State::Open
            && (can(Action::Merge)
                || can(Action::EnableAutoMerge)
                || !self.rights.rulings.is_empty()
                || self.approvals > 0 && can(Action::ApproveWorkflows))
    }
}
