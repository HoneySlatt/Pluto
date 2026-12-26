//! Client state for orchestration protocol 2: the shell (projects and thread
//! summaries) and the selected thread's projection.
//!
//! Shell rows are presented like upstream `client-runtime/state/models.ts`
//! (`presentThreadShell`) and kept like `state/shellReducer.ts`; the open
//! thread's projection takes events like `state/orchestrationV2Projection.ts`,
//! with the turn item visibility of `shared/orchestrationV2Timeline.ts`.
//! Threads open on a bounded snapshot (the recent turns) and page in older
//! turns on demand, like `state/threads.ts` and `state/threadHistoryMerge.ts`;
//! compact snapshots get their local items back (`boundedSnapshotProjection`).
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};

mod older_threads;
mod open_thread;
pub mod threads;
mod waits;
use crate::listing::{Held, Origin};
use crate::thread_groups::ThreadGroup;
pub use older_threads::OlderSettled;
pub use open_thread::OpenThread;
use open_thread::Selected;
pub use threads::Threads;
pub use waits::needs_user_action;

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelSelection {
    pub instance_id: String,
    pub model: String,
    pub options: Option<Value>,
}

/// `OrchestrationProjectShell`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    pub project_icon: Option<Value>,
    pub favicon_path: Option<String>,
    pub default_model_selection: Option<Value>,
    /// Where new threads start (`ThreadEnvMode`); `None` defers to the
    /// global setting.
    pub default_thread_env_mode: Option<String>,
    pub auto_pull: Option<bool>,
    /// `RepositoryIdentity` (canonical key, root path, names), kept as sent.
    pub repository_identity: Option<Value>,
    pub scripts: Vec<Value>,
    /// `ProjectTrackedFolder`s, kept as sent: the folders the project tracks besides its own.
    /// `None` or empty for a project of a single folder.
    #[serde(deserialize_with = "readable")]
    pub tracked_folders: Option<Vec<Value>>,
    /// Pinned projects lead the project pickers, archived ones leave them.
    #[serde(deserialize_with = "readable")]
    pub pinned_at: Option<String>,
    #[serde(deserialize_with = "readable")]
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// `OrchestrationV2AppThreadLineage`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Lineage {
    pub parent_thread_id: Option<String>,
    /// `fork` or `subagent`.
    pub relationship_to_parent: Option<String>,
    pub root_thread_id: String,
    /// A fork the user asks aside, without adding to its parent.
    #[serde(deserialize_with = "readable")]
    pub side_chat: Option<bool>,
    /// A thread that runs one step of a workflow.
    #[serde(deserialize_with = "readable")]
    pub workflow_step: Option<bool>,
}

/// `OrchestrationV2PendingRuntimeRequestSummary`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PendingRequestSummary {
    pub id: String,
    pub kind: String,
    pub created_at: String,
    /// Only the user can answer it, such as a machine to link; `None` when the server predates it.
    #[serde(deserialize_with = "readable")]
    pub user_only: Option<bool>,
}

impl PendingRequestSummary {
    /// Whether the user answers it on a card: a sign-in to refresh has none.
    pub fn is_card(&self) -> bool {
        self.kind != "auth_refresh"
    }
}

/// `OrchestrationV2LatestVisibleMessageSummary`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LatestVisibleMessage {
    pub id: String,
    pub role: String,
    pub text: String,
    pub updated_at: String,
}

/// `ThreadRunSummary`: the thread's latest run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunSummary {
    pub run_id: String,
    pub status: String,
    pub requested_at: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub assistant_message_id: Option<String>,
}

/// `ThreadRuntimeSummary`: what the thread's provider is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuntimeSummary {
    /// `idle` or a run status.
    pub status: String,
    pub active_run_id: Option<String>,
    /// The activity-owning run's work start; `None` when the server predates it.
    pub activity_started_at: Option<Option<String>>,
    pub provider_instance_id: String,
    pub last_error: Option<String>,
    pub last_error_class: Option<String>,
    pub usage_limit_reset_at: Option<String>,
    pub updated_at: String,
}

impl RuntimeSummary {
    /// `threadRuntimeIsActive`.
    pub fn is_active(&self) -> bool {
        run_status_is_active(&self.status)
    }

    /// `threadRuntimeCanArchive`: queued work may go, a working provider stays.
    pub fn can_archive(&self) -> bool {
        if self.status == "queued" {
            return self.active_run_id.is_none();
        }
        !matches!(self.status.as_str(), "preparing" | "starting" | "running")
    }
}

/// `threadRunStatusIsActive`.
pub fn run_status_is_active(status: &str) -> bool {
    matches!(
        status,
        "preparing" | "queued" | "starting" | "running" | "waiting"
    )
}

fn terminal_run_status(status: &str) -> bool {
    matches!(
        status,
        "completed" | "interrupted" | "failed" | "cancelled" | "rolled_back"
    )
}

/// Distinguishes an absent field (`None`) from a null one (`Some(None)`).
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

/// A field the client can do without: a value it cannot read counts as absent, so that the
/// thread still opens.
fn readable<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// The same for a list, which is then empty.
fn readable_or_empty<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    readable(d).map(Option::unwrap_or_default)
}

/// A shell thread (`EnvironmentThreadShell`), presented from the server's
/// `OrchestrationV2ThreadShell` by [`Thread::from_shell`].
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Thread {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub created_by: String,
    pub creation_source: String,
    pub provider_instance_id: String,
    pub model_selection: ModelSelection,
    pub runtime_mode: String,
    pub interaction_mode: String,
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    pub lineage: Lineage,
    pub forked_from: Option<Value>,
    pub active_provider_thread_id: Option<String>,
    /// `idle` or the latest run's status.
    pub status: String,
    pub latest_run_id: Option<String>,
    pub active_run_id: Option<String>,
    #[serde(deserialize_with = "present")]
    pub activity_run_started_at: Option<Option<String>>,
    #[serde(deserialize_with = "present")]
    pub activity_run_status: Option<Option<String>>,
    pub pending_runtime_request: Option<PendingRequestSummary>,
    pub latest_visible_message: Option<LatestVisibleMessage>,
    pub latest_user_message_at: Option<String>,
    /// The last message the user wrote; `None` when the server predates it.
    #[serde(deserialize_with = "present")]
    pub latest_user_authored_message_at: Option<Option<String>>,
    pub has_actionable_proposed_plan: bool,
    /// `OrchestrationV2PendingBackgroundTask`s, kept as sent.
    pub pending_background_tasks: Vec<Value>,
    pub provider_instance_history: Vec<String>,
    pub goal: Option<Value>,
    pub item_count: u64,
    pub visible_item_count: u64,
    pub created_at: String,
    pub updated_at: String,
    pub archived_at: Option<String>,
    pub settled_override: Option<String>,
    pub settled_at: Option<String>,
    pub unsettled_at: Option<String>,
    pub snoozed_until: Option<String>,
    pub snoozed_at: Option<String>,
    pub limit_recovery: Option<Value>,
    pub pinned_at: Option<String>,
    pub auto_settle_disabled_at: Option<String>,
    pub pin_order_key: Option<String>,
    pub active_order_key: Option<String>,
    /// When `active_order_key` was last given; `None` for a key older than that record.
    #[serde(deserialize_with = "readable")]
    pub active_order_at: Option<String>,
    #[serde(deserialize_with = "readable")]
    pub group: Option<ThreadGroup>,
    #[serde(deserialize_with = "readable_or_empty")]
    pub tags: Vec<String>,
    /// The thread whose agent started this one (`OrchestrationV2DelegatedFrom`), as sent.
    #[serde(deserialize_with = "readable")]
    pub delegated_from: Option<Value>,
    /// `ThreadPullRequestLink`s (`threadPullRequestsOf`).
    pub pull_requests: Vec<Value>,
    /// `ThreadLinkedPullRequest` the user linked, and the one the server
    /// found for the thread's branch.
    pub linked_pull_request: Option<Value>,
    pub branch_pull_request: Option<Value>,
    /// `ThreadIssueLink`s, kept as sent (`issues::Link`).
    #[serde(deserialize_with = "readable_or_empty")]
    pub issues: Vec<Value>,
    /// Server-tracked visited watermark; `None` when the server predates it.
    #[serde(deserialize_with = "present")]
    pub last_visited_at: Option<Option<String>>,
    pub title_regeneration: Option<Value>,
    /// How the last regeneration of the title ended (`OrchestrationV2LastTitleRegeneration`), as
    /// sent; `None` when the server predates it.
    #[serde(deserialize_with = "readable")]
    pub last_title_regeneration: Option<Value>,
    /// The latest run has nothing to tell the user; `None` when the server predates it.
    #[serde(deserialize_with = "readable")]
    pub latest_run_quiet: Option<bool>,
    /// The latest run was asked to stop, and may have completed all the same; `None` when the
    /// server predates it.
    #[serde(deserialize_with = "readable")]
    pub latest_run_stop_requested: Option<bool>,
    /// The latest run answers what background work told on its way, as a monitor's line; `None`
    /// when the server predates it.
    #[serde(deserialize_with = "readable")]
    pub latest_run_background_wake: Option<bool>,
    /// The agent waits for another thread; `None` when the server predates it.
    #[serde(deserialize_with = "readable")]
    pub blocked_on_thread_wait: Option<bool>,
    /// The thread's move to another machine, kept as sent (`thread_handoff`).
    pub handoff: Option<Value>,
    /// The linked machine whose agent started this thread, or that it was moved from.
    pub link_origin: Option<Value>,
    /// What runs here holds a move back.
    #[serde(deserialize_with = "readable")]
    pub handoff_blocked: Option<bool>,
    pub deleted_at: Option<String>,
    #[serde(skip)]
    pub latest_run: Option<RunSummary>,
    #[serde(skip)]
    pub runtime: Option<RuntimeSummary>,
    #[serde(skip)]
    pub has_pending_approvals: bool,
    #[serde(skip)]
    pub has_pending_user_input: bool,
    /// What a subagent or a side chat below this thread waits on the user for (`approval` or
    /// `user_input`): their rows are hidden, so the threads above them carry it.
    #[serde(skip)]
    pub pending_subagent_request: Option<String>,
    /// Which one that is: the request's id, or that of the thread that waits without a card.
    #[serde(skip)]
    pub pending_subagent_request_id: Option<String>,
}

impl Thread {
    /// `presentThreadShell`.
    pub fn from_shell(raw: &Value) -> Result<Self, String> {
        let mut thread: Thread = decode(raw)?;
        let pull_requests_sent = raw.get("pullRequests").is_some_and(|v| !v.is_null());
        if !pull_requests_sent && let Some(linked) = thread.linked_pull_request.clone() {
            thread.pull_requests = vec![legacy_link(&linked)];
        }
        if thread.lineage.relationship_to_parent.as_deref() == Some("subagent") {
            thread.title = subagent_display_title(&thread.title);
        }
        thread.latest_run = thread.latest_run_id.clone().map(|run_id| {
            let status = if thread.status == "idle" {
                "completed".to_owned()
            } else {
                thread.status.clone()
            };
            let completed_at = match raw.get("latestRunCompletedAt") {
                None => (thread.status == "idle" || terminal_run_status(&thread.status))
                    .then(|| thread.updated_at.clone()),
                Some(value) => value.as_str().map(str::to_owned),
            };
            RunSummary {
                run_id,
                status,
                requested_at: raw["latestRunRequestedAt"].as_str().map(str::to_owned),
                started_at: raw["latestRunStartedAt"].as_str().map(str::to_owned),
                completed_at,
                assistant_message_id: None,
            }
        });
        thread.runtime = thread.shell_runtime(raw);
        let kind = thread
            .pending_runtime_request
            .as_ref()
            .map(|r| r.kind.as_str());
        thread.has_pending_approvals =
            kind.is_some_and(|k| k != "user_input" && k != "auth_refresh");
        thread.has_pending_user_input = kind == Some("user_input") || thread.waits_on_user_action();
        Ok(thread)
    }

    /// `shellRuntime`: the work that the agent awaits, once its run has ended, parks the runtime at
    /// idle, unless that run failed. A thread that never ran has one only while something works.
    fn shell_runtime(&self, raw: &Value) -> Option<RuntimeSummary> {
        let park_at_idle = self.awaits_background_work() && self.status != "failed";
        let at_work = matches!(self.activity_run_status, Some(Some(_)));
        if self.latest_run_id.is_none() && !park_at_idle && !at_work {
            return None;
        }
        let status = if park_at_idle {
            "idle".to_owned()
        } else {
            self.activity_run_status
                .clone()
                .flatten()
                .unwrap_or_else(|| self.status.clone())
        };
        Some(RuntimeSummary {
            status,
            active_run_id: self.active_run_id.clone(),
            activity_started_at: self.activity_run_started_at.clone(),
            provider_instance_id: self.provider_instance_id.clone(),
            last_error: raw["lastError"].as_str().map(str::to_owned),
            last_error_class: raw["lastErrorClass"].as_str().map(str::to_owned),
            usage_limit_reset_at: raw["usageLimitResetAt"].as_str().map(str::to_owned),
            updated_at: self.updated_at.clone(),
        })
    }

    /// Whether a provider turn is under way (`threadRuntimeIsActive`).
    pub fn is_running(&self) -> bool {
        self.runtime.as_ref().is_some_and(RuntimeSummary::is_active)
    }

    /// `isLatestRunSettled`.
    pub fn latest_run_settled(&self) -> bool {
        let Some(run) = &self.latest_run else {
            return false;
        };
        !run_status_is_active(&run.status)
            && self.runtime.as_ref().and_then(|r| r.active_run_id.as_ref()) != Some(&run.run_id)
    }

    pub fn is_subagent(&self) -> bool {
        self.lineage.relationship_to_parent.as_deref() == Some("subagent")
    }

    /// A side chat: a fork the user asks aside.
    pub fn is_side_chat(&self) -> bool {
        self.lineage.side_chat == Some(true)
    }

    /// Whether this thread is part of other work: a subagent, a side chat or
    /// a workflow's step.
    pub fn is_aside(&self) -> bool {
        self.is_subagent() || self.is_side_chat() || self.lineage.workflow_step == Some(true)
    }

    /// `isListedThreadLineage`: whether lists, counts, searches and
    /// notifications hold this thread; one they leave out still opens by its
    /// id. Subagents and side chats show under the thread they belong to.
    ///
    /// Not upstream: a workflow's step is listed while it waits on the user.
    /// Upstream shows it in its workflow's run alone. The desktop's page of
    /// workflows shows it too, but only once opened: until something says
    /// from elsewhere that a step waits, the lists and the notifications do.
    pub fn is_listed(&self) -> bool {
        !self.is_aside() || self.is_waiting_step()
    }

    /// Whether this is a workflow's step whose agent waits on the user.
    pub fn is_waiting_step(&self) -> bool {
        let waits = self.has_pending_approvals
            || self.has_pending_user_input
            || self.pending_subagent_request.is_some();
        let step = self.lineage.workflow_step == Some(true);
        waits && step && !self.is_subagent() && !self.is_side_chat()
    }

    /// Of a thread that waits on the user, whether it is for words of theirs, or something to do,
    /// rather than for an approval: its own, or a subagent's.
    pub fn waits_for_input(&self) -> bool {
        let below = self.pending_subagent_request.as_deref();
        let approval = self.has_pending_approvals || below == Some("approval");
        !approval && (self.has_pending_user_input || below == Some("user_input"))
    }

    /// `isProviderNativeSubagentThread`: the provider owns its conversation.
    pub fn is_provider_native_subagent(&self) -> bool {
        self.is_subagent() && self.creation_source == "provider"
    }

    /// `resolveThreadWorkingStartedAt`: shell and detail timers count from
    /// the activity-owning run's work start.
    pub fn working_started_at(&self) -> Option<String> {
        let valid = |value: Option<&String>| value.filter(|v| parse_iso(v)).cloned();
        let runtime = self.runtime.as_ref();
        if let Some(started) = runtime.and_then(|r| r.activity_started_at.as_ref()) {
            return valid(started.as_ref());
        }
        let run = self.latest_run.as_ref()?;
        let owns = run.completed_at.is_none()
            && runtime.and_then(|r| r.active_run_id.as_deref()) == Some(run.run_id.as_str());
        if owns {
            valid(run.started_at.as_ref()).or_else(|| valid(run.requested_at.as_ref()))
        } else {
            None
        }
    }
}

fn parse_iso(value: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(value).is_ok()
}

/// `formatSubagentDisplayTitle`: Codex task paths read as names.
pub fn subagent_display_title(title: &str) -> String {
    let lower = title.to_lowercase();
    let display = if lower.starts_with("subagent:") {
        title["subagent:".len()..].trim_start()
    } else {
        title
    };
    let Some(path) = display.strip_prefix("/root/") else {
        return display.to_owned();
    };
    let path = path.strip_suffix('/').unwrap_or(path);
    let Some(name) = path.rsplit('/').next().filter(|n| !n.is_empty()) else {
        return display.to_owned();
    };
    let words: Vec<String> = name
        .split(|c: char| c == '_' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .collect();
    if words.is_empty() {
        display.to_owned()
    } else {
        words.join(" ")
    }
}

/// The link `threadPullRequestsOf` builds from a pre-links server's
/// `linkedPullRequest`.
fn legacy_link(linked: &Value) -> Value {
    let mut link = linked.clone();
    link["source"] = json!("manual");
    link["linkedAt"] = json!("1970-01-01T00:00:00.000Z");
    link["snapshot"] = Value::Null;
    link["stack"] = Value::Null;
    link
}

/// `OrchestrationV2Run`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Run {
    pub id: String,
    pub thread_id: String,
    pub ordinal: u64,
    pub provider_instance_id: String,
    pub model_selection: ModelSelection,
    pub provider_thread_id: Option<String>,
    pub user_message_id: String,
    pub root_node_id: Option<String>,
    pub active_attempt_id: Option<String>,
    pub status: String,
    pub queue_position: Option<u64>,
    pub queue_held: Option<bool>,
    pub requested_at: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub checkpoint_id: Option<String>,
    pub work_started_at: Option<String>,
    pub source_plan_ref: Option<Value>,
    /// `OrchestrationV2RunWorkspacePreparation`, kept as sent.
    pub workspace_preparation: Option<Value>,
    /// `OrchestrationV2RunOutput`: what the run returned as data, kept as
    /// sent.
    pub output: Option<Value>,
}

impl Run {
    /// `isHeldRun`: the run waits in the queue, or was cancelled there: its
    /// message never reached the agent.
    pub fn is_held(&self) -> bool {
        self.status == "queued" || (self.status == "cancelled" && self.started_at.is_none())
    }
}

/// `OrchestrationV2RunAttempt`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RunAttempt {
    pub id: String,
    pub run_id: String,
    pub attempt_ordinal: u64,
    pub root_node_id: String,
    pub provider_instance_id: String,
    pub provider_thread_id: String,
    pub provider_turn_id: Option<String>,
    pub reason: String,
    pub status: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

/// `OrchestrationV2ExecutionNode`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Node {
    pub id: String,
    pub run_id: Option<String>,
    pub parent_node_id: Option<String>,
    pub root_node_id: String,
    pub kind: String,
    pub status: String,
    pub runtime_request_id: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

/// `OrchestrationV2Subagent`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Subagent {
    pub id: String,
    pub run_id: Option<String>,
    pub parent_node_id: String,
    pub origin: String,
    pub driver: String,
    pub provider_instance_id: String,
    pub child_thread_id: Option<String>,
    /// `OrchestrationV2RemoteTaskChild`: the thread of a linked environment
    /// that runs the task, which then has no thread here; kept as sent.
    pub remote_child: Option<Value>,
    pub prompt: String,
    pub title: Option<String>,
    pub model: Option<String>,
    /// The model with the options it was started with, when the server knows them.
    #[serde(deserialize_with = "readable")]
    pub model_selection: Option<ModelSelection>,
    /// As sent; [`Subagent::display_status`] is the one to show.
    pub status: String,
    /// An `idle` child that is alive and waits to be woken.
    #[serde(deserialize_with = "readable")]
    pub parked: Option<bool>,
    pub progress: Option<String>,
    /// `OrchestrationV2SubagentWorkflow`, kept as sent.
    pub workflow: Option<Value>,
    /// `nativeTaskRef` (`{strength, nativeId}`), kept as sent.
    pub native_task_ref: Option<Value>,
    pub result: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub updated_at: String,
}

impl Subagent {
    /// `orchestrationV2SubagentDisplayStatus`: a parked child waits; it has
    /// not finished.
    pub fn display_status(&self) -> &str {
        if self.status == "idle" && self.parked == Some(true) {
            "waiting"
        } else {
            &self.status
        }
    }

    /// The linked environment the task runs in, by its name.
    pub fn remote_label(&self) -> Option<&str> {
        remote_label(self.remote_child.as_ref()?)
    }
}

/// The name of the environment of an `OrchestrationV2RemoteTaskChild`.
pub fn remote_label(remote_child: &Value) -> Option<&str> {
    remote_child["label"].as_str().filter(|l| !l.is_empty())
}

/// `OrchestrationV2RuntimeRequest`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeRequest {
    pub id: String,
    pub node_id: String,
    pub provider_turn_id: Option<String>,
    pub kind: String,
    pub status: String,
    pub response_capability: Value,
    pub created_at: String,
    pub resolved_at: Option<String>,
    pub decision: Option<Value>,
    pub answers: Option<Value>,
}

/// `OrchestrationV2PlanArtifact`: a proposed plan or a todo list.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    pub id: String,
    pub run_id: Option<String>,
    pub node_id: String,
    /// `draft`, `active`, `completed` or `superseded`.
    pub status: String,
    /// `proposed_plan` or `todo_list`.
    pub kind: String,
    pub markdown: String,
    pub steps: Vec<PlanStep>,
    pub explanation: Option<String>,
}

/// `OrchestrationV2PlanStep`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanStep {
    pub id: String,
    pub text: String,
    /// `pending`, `running` or `completed`.
    pub status: String,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CheckpointFile {
    pub path: String,
    pub kind: String,
    pub additions: u64,
    pub deletions: u64,
}

/// `OrchestrationV2Checkpoint`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Checkpoint {
    pub id: String,
    pub scope_id: String,
    pub run_id: Option<String>,
    pub node_id: String,
    pub ordinal_within_scope: u64,
    pub app_run_ordinal: Option<u64>,
    /// The hidden Git ref holding the workspace at this checkpoint.
    #[serde(rename = "ref")]
    pub git_ref: String,
    /// A place in the conversation that a later run marked: no file can be restored from it.
    #[serde(deserialize_with = "readable")]
    pub conversation_only: Option<bool>,
    /// `ready`, `missing`, `error` or `stale`.
    pub status: String,
    /// The first files only, when `files_total` counts more.
    pub files: Vec<CheckpointFile>,
    /// Sent only when `files` is cut (at 200 files).
    #[serde(deserialize_with = "readable")]
    pub files_total: Option<CheckpointFileTotals>,
    pub captured_at: String,
}

/// `OrchestrationV2CheckpointFileTotals`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CheckpointFileTotals {
    pub count: u64,
    pub additions: u64,
    pub deletions: u64,
}

/// The turn item types this client knows; others are dropped like upstream's
/// forward-compatible decoding does.
const TURN_ITEM_TYPES: &[&str] = &[
    "notification",
    "user_message",
    "assistant_message",
    "reasoning",
    "proposed_plan",
    "todo_list",
    "user_input_request",
    "file_change",
    "command_execution",
    "file_search",
    "web_search",
    "approval_request",
    "checkpoint",
    "run_interrupt_request",
    "run_interrupt_result",
    "system_notice",
    "error",
    "compaction",
    "handoff",
    "fork",
    "thread_created",
    "secret_request",
    "link_request",
    "handoff_request",
    "feedback_request",
    "subagent",
    "dynamic_tool",
];

/// `OrchestrationV2TurnItem`: the fields every item has, and its
/// type-specific ones kept as sent (`data`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TurnItem {
    pub id: String,
    pub thread_id: String,
    pub run_id: Option<String>,
    pub node_id: Option<String>,
    pub provider_thread_id: Option<String>,
    pub provider_turn_id: Option<String>,
    pub parent_item_id: Option<String>,
    pub ordinal: u64,
    pub status: String,
    pub title: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub updated_at: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(flatten)]
    pub data: Map<String, Value>,
}

static NULL: Value = Value::Null;

impl TurnItem {
    pub fn get(&self, key: &str) -> &Value {
        self.data.get(key).unwrap_or(&NULL)
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.get(key).as_str()
    }

    pub fn text(&self) -> &str {
        self.str("text").unwrap_or_default()
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }

    pub fn is_known(&self) -> bool {
        TURN_ITEM_TYPES.contains(&self.kind.as_str())
    }
}

/// `OrchestrationV2ProjectedTurnItem`: a row of the thread's timeline.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VisibleItem {
    pub position: u64,
    /// `local`, `inherited` (a fork's source rows) or `synthetic`.
    pub visibility: String,
    pub source_thread_id: String,
    pub source_item_id: String,
    pub item: Arc<TurnItem>,
}

/// The open thread: `OrchestrationV2ThreadProjection`. Entities the client
/// does not read field by field are kept as sent.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Detail {
    /// `OrchestrationV2AppThread`, kept as sent.
    pub thread: Value,
    pub runs: Vec<Run>,
    pub attempts: Vec<RunAttempt>,
    pub nodes: Vec<Node>,
    pub subagents: Vec<Subagent>,
    pub provider_sessions: Vec<Value>,
    pub provider_threads: Vec<Value>,
    pub provider_turns: Vec<Value>,
    pub runtime_requests: Vec<RuntimeRequest>,
    pub messages: Vec<Value>,
    pub plans: Vec<Plan>,
    pub turn_items: Vec<Arc<TurnItem>>,
    pub checkpoint_scopes: Vec<Value>,
    pub checkpoints: Vec<Checkpoint>,
    pub context_handoffs: Vec<Value>,
    pub context_transfers: Vec<Value>,
    #[serde(rename = "visibleTurnItems")]
    pub visible: Vec<VisibleItem>,
    pub updated_at: String,
    /// Progressive history of a bounded snapshot; empty for a full one.
    #[serde(skip)]
    pub history: History,
}

/// `ThreadHistoryMeta`: where older turns resume and whether there are any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    /// Opaque cursor of the next older page.
    pub cursor: Option<String>,
    pub has_more: bool,
    /// Max local turn ordinal of the full projection: a turn item update
    /// at or below it belongs to unloaded history.
    pub latest_local_ordinal: Option<u64>,
    pub loading: bool,
    pub error: Option<String>,
}

impl History {
    /// An incomplete progressive window (`partialTimeline`).
    pub fn partial(&self) -> bool {
        self.has_more || self.cursor.is_some()
    }
}

/// Runs whose items are new rather than unloaded history.
const UNFINISHED_RUN_STATUSES: [&str; 5] =
    ["preparing", "queued", "starting", "running", "waiting"];

impl Detail {
    pub fn id(&self) -> &str {
        self.thread["id"].as_str().unwrap_or_default()
    }

    fn decode(projection: &Value) -> Result<Self, String> {
        let mut detail: Detail = decode(projection)?;
        detail.turn_items.retain(|item| item.is_known());
        detail.visible.retain(|row| row.item.is_known());
        Ok(detail)
    }

    /// `isWorkflowScriptMessage` of its first prompt: what runs here is a workflow.
    pub fn opens_with_a_workflow(&self) -> bool {
        let mut items = self.visible.iter().map(|row| &row.item);
        let prompt = items.find(|item| item.kind == "user_message");
        prompt.is_some_and(|prompt| prompt.flag("workflowScript"))
    }

    pub fn run(&self, id: &str) -> Option<&Run> {
        self.runs.iter().find(|run| run.id == id)
    }

    /// The thread as a shell row, for a thread the shell does not list (an
    /// archived one): its runtime comes from its runs.
    pub fn shell_thread(&self) -> Option<Thread> {
        let mut thread = Thread::from_shell(&self.thread).ok()?;
        let latest = self.runs.iter().max_by_key(|run| run.ordinal);
        let active = self
            .runs
            .iter()
            .filter(|run| run_status_is_active(&run.status))
            .max_by_key(|run| run.ordinal);
        thread.latest_run = latest.map(|run| RunSummary {
            run_id: run.id.clone(),
            status: run.status.clone(),
            requested_at: Some(run.requested_at.clone()),
            started_at: run.started_at.clone(),
            completed_at: run.completed_at.clone(),
            assistant_message_id: None,
        });
        thread.runtime = latest.map(|run| RuntimeSummary {
            status: active.map_or("idle", |run| run.status.as_str()).to_owned(),
            active_run_id: active.map(|run| run.id.clone()),
            activity_started_at: None,
            provider_instance_id: run.provider_instance_id.clone(),
            updated_at: thread.updated_at.clone(),
            ..Default::default()
        });
        Some(thread)
    }

    /// `applyOrchestrationV2ProjectionEvent` for one event of this thread.
    fn apply(&mut self, event: &Value) -> Result<(), String> {
        let payload = &event["payload"];
        let kind = event["type"].as_str().unwrap_or_default();
        match kind {
            "thread.pull-request-link-updated" => {
                let links = if self.thread["pullRequests"].is_array() {
                    self.thread["pullRequests"].clone()
                } else {
                    match self
                        .thread
                        .get("linkedPullRequest")
                        .filter(|v| !v.is_null())
                    {
                        Some(linked) => json!([legacy_link(linked)]),
                        None => json!([]),
                    }
                };
                let key = |link: &Value| {
                    (
                        link["host"].as_str().unwrap_or_default().to_lowercase(),
                        link["repository"]
                            .as_str()
                            .unwrap_or_default()
                            .to_lowercase(),
                        link["number"].as_u64(),
                    )
                };
                let links: Vec<Value> = links
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|link| {
                        if key(link) == key(payload) {
                            payload.clone()
                        } else {
                            link.clone()
                        }
                    })
                    .collect();
                self.thread["pullRequests"] = json!(links);
                return Ok(());
            }
            // Visits, tags and tool overrides are not activity.
            "thread.visited"
            | "thread.marked-unread"
            | "thread.tags-updated"
            | "thread.tool-overrides-updated" => return self.replace_thread(payload),
            // `applyOrchestrationV2ThreadVisit`: a visit brings its own
            // fields only.
            "thread.visit-recorded" => {
                for key in ["lastVisitedAt", "opens"] {
                    if let Some(value) = payload.get(key) {
                        self.thread[key] = value.clone();
                    }
                }
                return Ok(());
            }
            // Reordering and refreshes keep the time the server gives.
            "thread.active-reordered" | "thread.pull-request-synced" | "thread.issue-synced" => {
                self.replace_thread(payload)?;
                if let Some(at) = payload["updatedAt"].as_str() {
                    self.updated_at = at.to_owned();
                }
                return Ok(());
            }
            "thread.created"
            | "thread.archived"
            | "thread.unarchived"
            | "thread.deleted"
            | "thread.settled"
            | "thread.unsettled"
            | "thread.snoozed"
            | "thread.unsnoozed"
            | "thread.auto-settle-set"
            | "thread.pinned"
            | "thread.unpinned"
            | "thread.pin-reordered"
            | "thread.metadata-updated"
            | "thread.runtime-mode-updated"
            | "thread.interaction-mode-updated"
            | "thread.model-selection-updated"
            | "thread.provider-switched"
            | "thread.guest-share-updated" => self.replace_thread(payload)?,
            "run.created" | "run.updated" => {
                let mut run: Run = decode(payload)?;
                let known = self.run(&run.id);
                // What a run returned comes by its own event; an update
                // without it does not take it away.
                if run.output.is_none() {
                    run.output = known.and_then(|known| known.output.clone());
                }
                let leaves_queue =
                    known.is_some_and(|known| known.status == "queued") && run.status != "queued";
                let id = run.id.clone();
                upsert(&mut self.runs, run, |r| &r.id);
                self.reconcile_visible();
                if leaves_queue {
                    self.restore_queued_messages(&id);
                }
            }
            "run.output-submitted" => {
                if let Some(run) = self.runs.iter_mut().find(|r| r.id == payload["runId"]) {
                    run.output = Some(payload["output"].clone()).filter(|o| !o.is_null());
                }
            }
            "run-attempt.created" | "run-attempt.updated" => {
                upsert(&mut self.attempts, decode(payload)?, |a| &a.id);
                self.reconcile_visible();
            }
            "node.updated" => upsert(&mut self.nodes, decode(payload)?, |n| &n.id),
            "subagent.updated" => upsert(&mut self.subagents, decode(payload)?, |s| &s.id),
            // Session lifecycle is not activity.
            "provider-session.attached" | "provider-session.updated" => {
                upsert_value(&mut self.provider_sessions, payload.clone());
                return Ok(());
            }
            "provider-session.detached" => {
                self.provider_sessions
                    .retain(|s| s["id"] != payload["providerSessionId"]);
                return Ok(());
            }
            "provider-thread.updated" => {
                if payload["appThreadId"] == self.thread["id"]
                    && !is_provider_thread_placeholder(payload)
                {
                    self.thread["activeProviderThreadId"] = payload["id"].clone();
                }
                upsert_value(&mut self.provider_threads, payload.clone());
            }
            "provider-turn.updated" => {
                let mut turn = payload.clone();
                // Token usage stays until a later update carries its own.
                if turn.get("tokenUsage").is_none_or(Value::is_null)
                    && let Some(usage) = self
                        .provider_turns
                        .iter()
                        .find(|t| t["id"] == payload["id"])
                        .and_then(|t| t.get("tokenUsage"))
                        .filter(|u| !u.is_null())
                {
                    turn["tokenUsage"] = usage.clone();
                }
                upsert_value(&mut self.provider_turns, turn);
            }
            "runtime-request.updated" => {
                upsert(&mut self.runtime_requests, decode(payload)?, |r| &r.id);
            }
            "message.updated" => upsert_value(&mut self.messages, payload.clone()),
            "plan.updated" => upsert(&mut self.plans, decode(payload)?, |p| &p.id),
            "turn-item.updated" => {
                let item: TurnItem = decode(payload)?;
                if !item.is_known() {
                    return Ok(());
                }
                let partial = self.history.partial();
                // An update of an item outside the loaded window is
                // history, not a new row at the end.
                if partial
                    && !self.turn_items.iter().any(|i| i.id == item.id)
                    && self.drop_missing_partial_item(&item)
                {
                    return Ok(());
                }
                let ordinal = item.ordinal;
                let item = Arc::new(item);
                let was_interrupt = self
                    .turn_items
                    .iter()
                    .find(|i| i.id == item.id)
                    .is_some_and(|i| i.kind == "run_interrupt_request");
                upsert(&mut self.turn_items, item.clone(), |i| &i.id);
                // Only interrupt requests change another item's visibility.
                if item.kind == "run_interrupt_request" || was_interrupt {
                    self.reconcile_visible();
                }
                if self.item_visible(&item) {
                    // An older item the window does not hold stays out of it.
                    if !(partial && self.drop_missing_partial_item(&item)) {
                        self.upsert_visible(item);
                    }
                } else if let Some(index) = self
                    .visible
                    .iter()
                    .position(|row| row.source_item_id == item.id)
                {
                    self.visible.remove(index);
                    renumber(&mut self.visible);
                }
                if partial
                    && self
                        .history
                        .latest_local_ordinal
                        .is_none_or(|w| ordinal > w)
                {
                    self.history.latest_local_ordinal = Some(ordinal);
                }
            }
            "checkpoint-scope.created" => {
                upsert_value(&mut self.checkpoint_scopes, payload.clone());
            }
            "checkpoint.captured" => upsert(&mut self.checkpoints, decode(payload)?, |c| &c.id),
            "context-handoff.updated" => upsert_value(&mut self.context_handoffs, payload.clone()),
            "context-transfer.created" | "context-transfer.updated" => {
                upsert_value(&mut self.context_transfers, payload.clone());
            }
            "checkpoint.rollback-requested" => {}
            // An event type this client does not know is not activity.
            _ => return Ok(()),
        }
        // A cleanup changes records, not the thread's activity time.
        if event["cleanup"] != true
            && let Some(at) = event["occurredAt"].as_str()
        {
            self.updated_at = at.to_owned();
        }
        Ok(())
    }

    /// Takes the thread an event carries whole.
    fn replace_thread(&mut self, thread: &Value) -> Result<(), String> {
        if thread["id"] != self.thread["id"] {
            return Err("A thread event came without its thread.".into());
        }
        self.thread = thread.clone();
        Ok(())
    }

    /// `isOrchestrationV2TurnItemVisible`.
    fn item_visible(&self, item: &TurnItem) -> bool {
        let run = item.run_id.as_deref().and_then(|id| self.run(id));
        if run.is_some_and(|run| run.status == "rolled_back") {
            return false;
        }
        // A queued message is in the queue until its run starts; one
        // cancelled there never reached the agent.
        if is_queued_message(item) && run.is_some_and(Run::is_held) {
            return false;
        }
        !self.superseded_interrupt(item)
    }

    /// `restoreQueuedUserItems`: shows the messages of a run that left the
    /// queue. The client holds them already, so none is unloaded history.
    fn restore_queued_messages(&mut self, run_id: &str) {
        let messages: Vec<Arc<TurnItem>> = self
            .turn_items
            .iter()
            .filter(|item| {
                item.run_id.as_deref() == Some(run_id)
                    && is_queued_message(item)
                    && self.item_visible(item)
            })
            .cloned()
            .collect();
        for message in messages {
            self.upsert_visible(message);
        }
    }

    /// `isOrchestrationV2SupersededInterrupt`: a plain steer's interrupt
    /// result stays hidden; a stop-then-steer pair stays visible.
    fn superseded_interrupt(&self, item: &TurnItem) -> bool {
        let (Some(run_id), Some(node_id)) = (&item.run_id, &item.node_id) else {
            return false;
        };
        if item.kind != "run_interrupt_result" {
            return false;
        }
        let superseded = self
            .attempts
            .iter()
            .any(|a| &a.run_id == run_id && &a.root_node_id == node_id && a.status == "superseded");
        superseded
            && !self.turn_items.iter().any(|candidate| {
                candidate.kind == "run_interrupt_request"
                    && candidate.status != "cancelled"
                    && candidate.run_id.as_ref() == Some(run_id)
            })
    }

    /// `activeVisibleTurnItems`: drops local rows that run or attempt state
    /// now hides.
    fn reconcile_visible(&mut self) {
        let before = self.visible.len();
        let rows = std::mem::take(&mut self.visible);
        self.visible = rows
            .into_iter()
            .filter(|row| row.visibility != "local" || self.item_visible(&row.item))
            .collect();
        if self.visible.len() != before {
            renumber(&mut self.visible);
        }
    }

    /// `restoreLocalVisibleTurnItems`: a compact bounded snapshot leaves
    /// out the items of its local rows, which lead `turnItems`.
    fn restore_local_visible_items(&mut self) {
        let thread_id = self.id().to_owned();
        let mut items: Vec<Arc<TurnItem>> = self
            .visible
            .iter()
            .filter(|row| row.visibility == "local" || row.source_thread_id == thread_id)
            .map(|row| row.item.clone())
            .collect();
        items.append(&mut self.turn_items);
        self.turn_items = items;
    }

    /// `shouldDropMissingPartialTurnItem`.
    fn drop_missing_partial_item(&self, item: &TurnItem) -> bool {
        if self.visible.iter().any(|row| row.source_item_id == item.id) {
            return false;
        }
        let Some(run_id) = &item.run_id else {
            return self.below_partial_window(item);
        };
        // A queued run keeps the ordinal it got when queued, so a steer sent
        // later can raise the watermark past it. Items of a run that has not
        // finished are new, not unloaded history.
        if self
            .runs
            .iter()
            .any(|run| &run.id == run_id && UNFINISHED_RUN_STATUSES.contains(&run.status.as_str()))
        {
            return false;
        }
        // Later items of a run already in the window can raise the watermark first.
        if self.visible.iter().any(|row| {
            row.visibility == "local"
                && row.item.run_id.as_ref() == Some(run_id)
                && row.item.ordinal <= item.ordinal
        }) {
            return false;
        }
        self.below_partial_window(item)
    }

    /// `isBelowPartialWindow`.
    fn below_partial_window(&self, item: &TurnItem) -> bool {
        if self
            .history
            .latest_local_ordinal
            .is_some_and(|w| item.ordinal <= w)
        {
            return true;
        }
        let oldest = self
            .visible
            .iter()
            .filter(|row| row.visibility == "local")
            .map(|row| row.item.ordinal)
            .min();
        oldest.is_some_and(|oldest| item.ordinal < oldest)
    }

    /// `mergeOlderHistoryIntoProjection`: an older page goes before the
    /// rows already loaded, deduplicated by source; live values win and
    /// hidden live items stay hidden.
    fn merge_older(&mut self, older: Vec<VisibleItem>) -> bool {
        let key = |row: &VisibleItem| (row.source_thread_id.clone(), row.source_item_id.clone());
        let current: std::collections::HashMap<_, _> =
            self.visible.iter().map(|row| (key(row), row)).collect();
        let thread_id = self.id().to_owned();
        let mut seen = std::collections::HashSet::new();
        let mut page = Vec::new();
        let mut added = Vec::new();
        for page_row in older {
            let row_key = key(&page_row);
            if seen.contains(&row_key) {
                continue;
            }
            let mut row = current.get(&row_key).map_or(page_row, |row| (*row).clone());
            let local = row.visibility == "local" || row.source_thread_id == thread_id;
            if !current.contains_key(&row_key) && local {
                let known = self.turn_items.iter().find(|i| i.id == row.source_item_id);
                // Cold snapshots retain the requests of the user and to the
                // user outside the window; paging reveals those requests.
                if let Some(known) = known {
                    let request = matches!(
                        known.kind.as_str(),
                        "run_interrupt_request" | "approval_request" | "user_input_request"
                    );
                    if !request {
                        continue;
                    }
                    row.item = known.clone();
                }
                // The user can take a turn back before its page comes.
                if !self.item_visible(&row.item) {
                    continue;
                }
            }
            if local && !self.turn_items.iter().any(|i| i.id == row.source_item_id) {
                added.push(row.item.clone());
            }
            seen.insert(row_key);
            page.push(row);
        }
        if page.is_empty() {
            return false;
        }
        let rest = std::mem::take(&mut self.visible)
            .into_iter()
            .filter(|row| !seen.contains(&key(row)));
        page.extend(rest);
        self.visible = page;
        renumber(&mut self.visible);
        for item in added {
            if !self.turn_items.iter().any(|i| i.id == item.id) {
                self.turn_items.push(item);
            }
        }
        true
    }

    /// `upsertVisibleTurnItem`: a local row by ordinal, then id.
    fn upsert_visible(&mut self, item: Arc<TurnItem>) {
        if let Some(index) = self
            .visible
            .iter()
            .position(|r| r.source_item_id == item.id)
        {
            self.visible.remove(index);
        }
        let at = self
            .visible
            .iter()
            .position(|row| {
                row.visibility == "local"
                    && (row.item.ordinal > item.ordinal
                        || (row.item.ordinal == item.ordinal && row.item.id > item.id))
            })
            .unwrap_or(self.visible.len());
        self.visible.insert(
            at,
            VisibleItem {
                position: 0,
                visibility: "local".into(),
                source_thread_id: item.thread_id.clone(),
                source_item_id: item.id.clone(),
                item,
            },
        );
        renumber(&mut self.visible);
    }
}

/// A message the user sent to the queue behind the running turn.
fn is_queued_message(item: &TurnItem) -> bool {
    item.kind == "user_message" && item.str("inputIntent") == Some("queued_turn")
}

/// `isQueuedProviderThreadPlaceholder`: it keeps a seat for the next run,
/// and does not own the thread yet.
fn is_provider_thread_placeholder(provider_thread: &Value) -> bool {
    provider_thread["status"] == "not_loaded"
        && ["firstRunOrdinal", "nativeThreadRef", "providerSessionId"]
            .iter()
            .all(|key| provider_thread[*key].is_null())
}

fn renumber(rows: &mut [VisibleItem]) {
    for (position, row) in rows.iter_mut().enumerate() {
        row.position = position as u64;
    }
}

#[derive(Default)]
pub struct State {
    pub projects: Vec<Project>,
    /// Active shell threads. Shared so views can hold one without copying it.
    pub threads: Threads,
    /// The selected thread's projection. Shared so a frame can hold it
    /// without copying it.
    pub detail: Option<Arc<Detail>>,
    pub config: Value,
    /// Counts changes to `threads` and `detail`, for views that cache what
    /// they derive from them.
    pub revision: u64,
    /// `detail` came from the current subscription's snapshot, not from
    /// the recent threads.
    pub detail_synced: bool,
    shell_sequence: Option<u64>,
    /// What the list was read from, whole or trimmed: a later connection goes on from it there.
    list_origin: Option<Arc<Origin>>,
    /// The settled threads that a trimmed list leaves out.
    older: Option<OlderSettled>,
    /// The threads that left the list since it was read, each with the change that took it.
    left: HashMap<String, u64>,
    /// The last event applied to `detail`.
    thread_sequence: Option<u64>,
    /// `OpenThread::revision` of the selected thread.
    detail_revision: u64,
    selected: Selected,
    /// The threads followed beside the selected one, by id. The entry of
    /// one that is selected too is empty: its content is in `detail`.
    followed: BTreeMap<String, OpenThread>,
    /// The last threads left, with when: one opened again shows at once
    /// while its new subscription catches up.
    recent: Vec<(String, OpenThread, std::time::Instant)>,
    /// The last `OpenThread::revision` given.
    changes: u64,
}

fn decode<T: for<'de> Deserialize<'de>>(value: &Value) -> Result<T, String> {
    T::deserialize(value).map_err(|e| e.to_string())
}

impl State {
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn config_event(&mut self, item: &Value) {
        match item["type"].as_str() {
            Some("snapshot") => {
                self.config = item["config"].clone();
                // Another server, or another version of it: the list is out of date.
                let origin = self.list_origin.take();
                self.list_origin = origin.filter(|origin| origin.holds(&self.config));
            }
            Some("providerStatuses") => {
                self.config["providers"] = item["payload"]["providers"].clone()
            }
            Some("settingsUpdated") => {
                self.config["settings"] = item["payload"]["settings"].clone()
            }
            Some("keybindingsUpdated") => {
                if let Some(bindings) = item["payload"].get("keybindings") {
                    self.config["keybindings"] = bindings.clone();
                }
            }
            _ => {}
        }
    }

    /// Whether the server gave its list: a thread that is not in it does not exist.
    pub fn has_list(&self) -> bool {
        self.shell_sequence.is_some()
    }

    /// Where in the server's history its list stands, as it is here.
    pub fn list_sequence(&self) -> Option<u64> {
        self.shell_sequence
    }

    /// As if the list had come `earlier`, for a test.
    #[doc(hidden)]
    pub fn list_earlier(&mut self, earlier: std::time::Duration) {
        if let Some(origin) = &mut self.list_origin {
            *origin = Arc::new(origin.earlier(earlier));
        }
    }

    /// The list as a later connection may go on from it.
    pub(crate) fn held_list(&self) -> Option<Held> {
        Some(Held {
            origin: self.list_origin.clone()?,
            sequence: self.shell_sequence?,
        })
    }

    /// Whether `item` ends the synchronization of the list: with it, the list is whole and current.
    pub fn lists_all(item: &Value) -> bool {
        match item["kind"].as_str() {
            Some("synchronized") => true,
            // An enrichment refresh brings no thread.
            Some("snapshot") => item.get("resolvedRepositoryIdentityRoots").is_none(),
            _ => false,
        }
    }

    /// Applies an `OrchestrationV2ShellStreamItem` (`shellReducer.ts`).
    pub fn shell(&mut self, item: &Value) -> Result<(), String> {
        match item["kind"].as_str() {
            Some("synchronized") => {
                // Changes that concern no thread of the list went by too.
                let through = item["throughSequence"].as_u64();
                self.shell_sequence = self.shell_sequence.map(|at| at.max(through.unwrap_or(at)));
                return Ok(());
            }
            Some("snapshot") => {
                let snapshot = &item["snapshot"];
                // An enrichment refresh only patches repository identities.
                if let Some(roots) = item.get("resolvedRepositoryIdentityRoots") {
                    let roots: Vec<&str> = roots
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect();
                    let next: Vec<Project> = decode(&snapshot["projects"])?;
                    for project in &mut self.projects {
                        let Some(candidate) = next.iter().find(|c| {
                            c.id == project.id && c.workspace_root == project.workspace_root
                        }) else {
                            continue;
                        };
                        if roots.contains(&project.workspace_root.as_str())
                            || (project.repository_identity.is_none()
                                && candidate.repository_identity.is_some())
                        {
                            project.repository_identity = candidate.repository_identity.clone();
                        }
                    }
                    self.revision += 1;
                    return Ok(());
                }
                // Decode both collections before replacing visible state.
                let mut projects: Vec<Project> = decode(&snapshot["projects"])?;
                for project in &mut projects {
                    retain_identity(&self.projects, project);
                }
                let threads = snapshot["threads"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(Thread::from_shell)
                    .collect::<Result<Vec<_>, _>>()?;
                self.projects = projects;
                self.threads = threads.into_iter().map(Arc::new).collect::<Vec<_>>().into();
                self.shell_sequence = snapshot["snapshotSequence"].as_u64();
                self.list_origin = Origin::of(&self.config).map(Arc::new);
                self.older = OlderSettled::of(snapshot);
                self.left.clear();
                self.refresh_subagent_requests();
                self.revision += 1;
                return Ok(());
            }
            _ => {}
        }
        let sequence = item["sequence"]
            .as_u64()
            .ok_or("Missing shell event sequence")?;
        if self.shell_sequence.is_some_and(|s| sequence <= s) {
            return Ok(());
        }
        match item["kind"].as_str() {
            Some("project.updated") => {
                let mut project: Project = decode(&item["project"])?;
                retain_identity(&self.projects, &mut project);
                upsert(&mut self.projects, project, |p| &p.id);
            }
            Some("project.removed") => self.projects.retain(|p| p.id != item["projectId"]),
            Some("thread.updated") => {
                let id = item["thread"]["id"].as_str().unwrap_or_default();
                if item["location"] == "active" {
                    let thread = Arc::new(Thread::from_shell(&item["thread"])?);
                    self.thread_changes(id, Some(&thread), sequence);
                    upsert(&mut self.threads, thread, |t| &t.id);
                } else {
                    // The archive has its own subscription.
                    self.thread_changes(id, None, sequence);
                    self.threads.retain(|t| t.id != id);
                }
                self.refresh_subagent_requests();
            }
            Some("thread.removed") => {
                let id = item["threadId"].as_str().unwrap_or_default();
                self.thread_changes(id, None, sequence);
                self.thread_deleted(id);
                self.threads.retain(|t| t.id != item["threadId"]);
                self.refresh_subagent_requests();
            }
            _ => {}
        }
        self.shell_sequence = Some(sequence);
        self.revision += 1;
        Ok(())
    }

    /// Tells each thread what those below it ask.
    fn refresh_subagent_requests(&mut self) {
        let requests = waits::asked_below(&self.threads);
        let shown = |thread: &Thread| {
            let below = requests.get(&thread.id);
            below
                .map(|below| (below.asked.name(), below.id.as_str()))
                .unzip()
        };
        let is_told = |thread: &Thread| {
            let kind = thread.pending_subagent_request.as_deref();
            (kind, thread.pending_subagent_request_id.as_deref()) == shown(thread)
        };
        // The list counts as changed as soon as it is borrowed for a change.
        if self.threads.iter().all(|thread| is_told(thread)) {
            return;
        }
        for thread in &mut self.threads {
            if !is_told(thread) {
                let (kind, id) = shown(thread);
                let thread = Arc::make_mut(thread);
                thread.pending_subagent_request = kind.map(str::to_owned);
                thread.pending_subagent_request_id = id.map(str::to_owned);
            }
        }
    }
}

/// `retainRepositoryIdentity`: enrichment is asynchronous, so a project
/// update without an identity keeps the one already resolved for its root.
fn retain_identity(previous: &[Project], next: &mut Project) {
    if next.repository_identity.is_none()
        && let Some(prior) = previous.iter().find(|p| p.id == next.id)
        && prior.repository_identity.is_some()
        && prior.workspace_root == next.workspace_root
    {
        next.repository_identity = prior.repository_identity.clone();
    }
}

fn upsert<T>(items: &mut Vec<T>, value: T, id: impl Fn(&T) -> &str) {
    if let Some(index) = items.iter().position(|old| id(old) == id(&value)) {
        items[index] = value;
    } else {
        items.push(value);
    }
}

fn upsert_value(items: &mut Vec<Value>, value: Value) {
    if let Some(index) = items.iter().position(|old| old["id"] == value["id"]) {
        items[index] = value;
    } else {
        items.push(value);
    }
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A V2 command for `thread_id` (`OrchestrationV2Command`).
pub fn command(kind: &str, thread_id: &str) -> Value {
    json!({"type":kind,"commandId":uuid::Uuid::new_v4().to_string(),"threadId":thread_id})
}

/// The drivers a server no longer has: the one T3 retired for Grok Build, whose own driver is
/// `cursor` (ADR-0088), and those Pluto dropped (ADR-0100, ADR-0112). Their default instances have
/// the same names.
pub const RETIRED_DRIVERS: [&str; 6] = [
    "grok",
    "kimiCode",
    "zcode",
    "deepseekHarness",
    "mistralVibe",
    "ollama",
];

/// Whether a provider instance is of a retired driver, and the server does
/// not run it (`reportedLegacyGrokStillRuns`): the clients then offer it for
/// no choice. An older server can still have it signed in and ready. What a
/// snapshot leaves out counts for it.
pub fn is_retired(provider: &Value) -> bool {
    provider["driver"]
        .as_str()
        .is_some_and(|driver| RETIRED_DRIVERS.contains(&driver))
        && (provider["enabled"] == false
            || provider["installed"] == false
            || provider["availability"] == "unavailable"
            || provider["auth"]["status"] == "unauthenticated")
}

#[cfg(test)]
mod open_thread_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-01-01T00:00:00.000Z";

    fn item(id: &str, kind: &str, ordinal: u64, run: Option<&str>, extra: Value) -> Value {
        let mut item = json!({"id":id,"threadId":"t","runId":run,"nodeId":null,
            "providerThreadId":null,"providerTurnId":null,"nativeItemRef":null,
            "parentItemId":null,"ordinal":ordinal,"status":"completed","title":null,
            "startedAt":AT,"completedAt":AT,"updatedAt":AT,"type":kind});
        for (key, value) in extra.as_object().unwrap() {
            item[key] = value.clone();
        }
        item
    }

    fn run(id: &str, status: &str) -> Value {
        json!({"id":id,"threadId":"t","ordinal":1,"providerInstanceId":"codex",
            "modelSelection":{"instanceId":"codex","model":"gpt"},"providerThreadId":null,
            "userMessageId":"m","rootNodeId":null,"activeAttemptId":null,"status":status,
            "requestedAt":AT,"startedAt":null,"completedAt":null,"checkpointId":null,
            "contextHandoffId":null})
    }

    #[test]
    fn the_retired_driver_is_kept_only_where_the_server_still_runs_it() {
        let grok = |fields: Value| {
            let mut provider = json!({"instanceId": "grok", "driver": "grok", "enabled": true,
                "installed": true, "auth": {"status": "authenticated"}});
            for (key, value) in fields.as_object().unwrap() {
                provider[key] = value.clone();
            }
            is_retired(&provider)
        };
        assert!(!grok(json!({})));
        assert!(!grok(json!({"auth": {"status": "unknown"}})));
        assert!(!grok(json!({"availability": "available"})));
        assert!(grok(json!({"enabled": false})));
        assert!(grok(json!({"installed": false})));
        assert!(grok(json!({"availability": "unavailable"})));
        assert!(grok(json!({"auth": {"status": "unauthenticated"}})));
        // Absent or malformed fields say nothing against it.
        assert!(!is_retired(&json!({"driver": "grok"})));
        assert!(!is_retired(
            &json!({"driver": "grok", "enabled": "no", "installed": null, "auth": []})
        ));
        // Those Pluto dropped, by the same rule.
        for driver in [
            "kimiCode",
            "zcode",
            "deepseekHarness",
            "mistralVibe",
            "ollama",
        ] {
            let mut provider = json!({"driver": driver, "enabled": true, "installed": true});
            assert!(!is_retired(&provider), "{driver} on a server that has it");
            provider["availability"] = json!("unavailable");
            assert!(is_retired(&provider), "{driver}");
        }
        // The other drivers have their own switches.
        assert!(!is_retired(&json!({"driver": "cursor", "enabled": false})));
        assert!(!is_retired(&json!({"driver": 4, "enabled": false})));
        assert!(!is_retired(&Value::Null));
    }

    fn detail() -> State {
        let mut state = State::default();
        let snapshot = json!({"kind":"snapshot","snapshotSequence":1,"projection":{
            "thread":{"id":"t","projectId":"p","title":"T"},"runs":[],"attempts":[],"nodes":[],
            "subagents":[],"providerSessions":[],"providerThreads":[],"providerTurns":[],
            "runtimeRequests":[],"messages":[],"plans":[],"turnItems":[],"checkpointScopes":[],
            "checkpoints":[],"contextHandoffs":[],"contextTransfers":[],"visibleTurnItems":[],
            "updatedAt":AT}});
        state.thread("t", &snapshot).unwrap();
        state
    }

    fn event(sequence: u64, kind: &str, payload: Value) -> Value {
        json!({"kind":"event","sequence":sequence,"event":{"id":format!("e{sequence}"),
            "threadId":"t","type":kind,"occurredAt":AT,"payload":payload}})
    }

    fn visible(state: &State) -> Vec<String> {
        let detail = state.detail.as_ref().unwrap();
        detail.visible.iter().map(|r| r.item.id.clone()).collect()
    }

    /// A bounded snapshot whose window holds `c` (ordinal 3, run `r2`)
    /// while the full projection's newest local item has ordinal 3.
    fn bounded() -> State {
        let mut state = State::default();
        let text = json!({"messageId":"m","text":"hi","streaming":false});
        let c = item("c", "assistant_message", 3, Some("r2"), text);
        let snapshot = json!({"kind":"snapshot","snapshotSequence":1,"projection":{
            "thread":{"id":"t","projectId":"p","title":"T"},
            "runs":[run("r1", "completed"), run("r2", "completed")],"attempts":[],"nodes":[],
            "subagents":[],"providerSessions":[],"providerThreads":[],"providerTurns":[],
            "runtimeRequests":[],"messages":[],"plans":[],"turnItems":[c],"checkpointScopes":[],
            "checkpoints":[],"contextHandoffs":[],"contextTransfers":[],
            "visibleTurnItems":[{"position":0,"visibility":"local","sourceThreadId":"t",
                "sourceItemId":"c","item":c}],
            "updatedAt":AT},
            "historyCursor":"cursor-1","hasMoreHistory":true,"latestLocalTurnOrdinal":3});
        state.thread("t", &snapshot).unwrap();
        state
    }

    fn row(item: Value) -> Value {
        json!({"position":0,"visibility":"local","sourceThreadId":"t",
            "sourceItemId":item["id"],"item":item})
    }

    #[test]
    fn a_bounded_window_keeps_unloaded_history_out_of_its_end() {
        let mut state = bounded();
        let text = json!({"messageId":"m","text":"old","streaming":false});
        // An update of an older, finished run's item is unloaded history.
        state
            .thread(
                "t",
                &event(
                    2,
                    "turn-item.updated",
                    item("a", "assistant_message", 1, Some("r1"), text.clone()),
                ),
            )
            .unwrap();
        assert_eq!(visible(&state), ["c"]);
        // A new item lands at the end and raises the watermark.
        state
            .thread(
                "t",
                &event(
                    3,
                    "turn-item.updated",
                    item("d", "assistant_message", 4, None, text.clone()),
                ),
            )
            .unwrap();
        assert_eq!(visible(&state), ["c", "d"]);
        let detail = state.detail.as_ref().unwrap();
        assert_eq!(detail.history.latest_local_ordinal, Some(4));
        // A running run's item is new even below the watermark.
        state
            .thread("t", &event(4, "run.created", run("r3", "running")))
            .unwrap();
        state
            .thread(
                "t",
                &event(
                    5,
                    "turn-item.updated",
                    item("e", "assistant_message", 2, Some("r3"), text),
                ),
            )
            .unwrap();
        assert_eq!(visible(&state), ["e", "c", "d"]);
    }

    #[test]
    fn an_older_page_goes_before_the_loaded_window() {
        let mut state = bounded();
        assert_eq!(state.begin_history_load("t").as_deref(), Some("cursor-1"));
        // One load at a time.
        assert_eq!(state.begin_history_load("t"), None);
        let text = json!({"messageId":"m","text":"old","streaming":false});
        let page = json!({"snapshotSequence":1,"nextCursor":null,"hasMoreHistory":false,"items":[
            row(item("a", "user_message", 1, Some("r1"), json!({"messageId":"u","text":"q"}))),
            row(item("b", "assistant_message", 2, Some("r1"), text)),
            row(item("c", "assistant_message", 3, Some("r2"), json!({"messageId":"m","text":"stale"}))),
        ]});
        // A page for a replaced cursor changes nothing.
        state.history_page("t", "cursor-0", &page, true).unwrap();
        assert_eq!(visible(&state), ["c"]);
        state.history_page("t", "cursor-1", &page, true).unwrap();
        assert_eq!(visible(&state), ["a", "b", "c"]);
        let detail = state.detail.as_ref().unwrap();
        // The live row wins over the page's copy.
        assert_eq!(detail.visible[2].item.text(), "hi");
        assert_eq!(detail.visible[2].position, 2);
        assert_eq!(detail.turn_items.len(), 3);
        assert!(!detail.history.partial());
        assert!(!detail.history.loading);
    }

    #[test]
    fn a_compact_snapshot_gets_its_local_items_back() {
        let mut state = State::default();
        let text = json!({"messageId":"m","text":"hi","streaming":false});
        let c = item("c", "assistant_message", 3, Some("r2"), text);
        let request = item("i", "run_interrupt_request", 1, Some("r1"), json!({}));
        let snapshot = json!({"kind":"snapshot","snapshotSequence":1,"projection":{
            "thread":{"id":"t","projectId":"p","title":"T"},"runs":[],"attempts":[],"nodes":[],
            "subagents":[],"providerSessions":[],"providerThreads":[],"providerTurns":[],
            "runtimeRequests":[],"messages":[],"plans":[],"turnItems":[request],
            "checkpointScopes":[],"checkpoints":[],"contextHandoffs":[],"contextTransfers":[],
            "visibleTurnItems":[row(c)],"updatedAt":AT},
            "historyCursor":"cursor-1","hasMoreHistory":true,"latestLocalTurnOrdinal":3,
            "turnItemsOmitLocalVisible":true});
        state.thread("t", &snapshot).unwrap();
        let detail = state.detail.as_ref().unwrap();
        let ids: Vec<&str> = detail.turn_items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["c", "i"]);
    }

    #[test]
    fn a_failed_load_can_be_retried() {
        let mut state = bounded();
        let cursor = state.begin_history_load("t").unwrap();
        state.history_failed("t", &cursor, "The server answered 500.".into());
        let history = &state.detail.as_ref().unwrap().history;
        assert_eq!(history.error.as_deref(), Some("The server answered 500."));
        assert_eq!(state.begin_history_load("t").as_deref(), Some("cursor-1"));
        assert_eq!(state.detail.as_ref().unwrap().history.error, None);
    }

    #[test]
    fn turn_items_take_their_ordinal_place() {
        let mut state = detail();
        let text = json!({"messageId":"m","text":"hi","streaming":false});
        state
            .thread(
                "t",
                &event(
                    2,
                    "turn-item.updated",
                    item("b", "assistant_message", 2, None, text.clone()),
                ),
            )
            .unwrap();
        state
            .thread(
                "t",
                &event(
                    3,
                    "turn-item.updated",
                    item("a", "assistant_message", 1, None, text.clone()),
                ),
            )
            .unwrap();
        // A streamed update replaces the row in place.
        let more = json!({"messageId":"m","text":"hello","streaming":true});
        state
            .thread(
                "t",
                &event(
                    4,
                    "turn-item.updated",
                    item("b", "assistant_message", 2, None, more),
                ),
            )
            .unwrap();
        assert_eq!(visible(&state), ["a", "b"]);
        let detail = state.detail.as_ref().unwrap();
        assert_eq!(detail.visible[1].item.text(), "hello");
        assert_eq!(detail.visible[1].position, 1);
    }

    #[test]
    fn rolled_back_runs_hide_their_items() {
        let mut state = detail();
        state
            .thread("t", &event(2, "run.created", run("r", "running")))
            .unwrap();
        let text = json!({"messageId":"m","text":"hi","streaming":false});
        state
            .thread(
                "t",
                &event(
                    3,
                    "turn-item.updated",
                    item("a", "assistant_message", 1, Some("r"), text),
                ),
            )
            .unwrap();
        assert_eq!(visible(&state), ["a"]);
        state
            .thread("t", &event(4, "run.updated", run("r", "rolled_back")))
            .unwrap();
        assert!(visible(&state).is_empty());
    }

    fn queued_message(id: &str, ordinal: u64, run: &str) -> Value {
        let message =
            json!({"messageId":format!("m-{id}"),"text":"next","inputIntent":"queued_turn"});
        item(id, "user_message", ordinal, Some(run), message)
    }

    #[test]
    fn a_queued_message_joins_the_conversation_when_its_run_starts() {
        let mut state = detail();
        state
            .thread("t", &event(2, "run.created", run("r", "queued")))
            .unwrap();
        state
            .thread(
                "t",
                &event(3, "turn-item.updated", queued_message("u", 1, "r")),
            )
            .unwrap();
        assert!(visible(&state).is_empty(), "queued: still in the queue");
        state
            .thread("t", &event(4, "run.updated", run("r", "preparing")))
            .unwrap();
        assert_eq!(visible(&state), ["u"]);
        // A steer can return to the queue before the agent got it.
        state
            .thread("t", &event(5, "run.updated", run("r", "queued")))
            .unwrap();
        assert!(visible(&state).is_empty(), "queued again");
        state
            .thread("t", &event(6, "run.updated", run("r", "running")))
            .unwrap();
        assert_eq!(visible(&state), ["u"]);
    }

    #[test]
    fn a_message_hidden_in_the_first_snapshot_shows_when_its_run_starts() {
        let mut state = State::default();
        let text = json!({"messageId":"m","text":"hi","streaming":false});
        let c = item("c", "assistant_message", 3, Some("r2"), text);
        // The queued message is older than the window's newest item.
        let snapshot = json!({"kind":"snapshot","snapshotSequence":1,"projection":{
            "thread":{"id":"t","projectId":"p","title":"T"},
            "runs":[run("r2", "running"), run("r3", "queued"), run("r4", "queued")],
            "turnItems":[queued_message("u", 2, "r3"), queued_message("w", 4, "r4")],
            "visibleTurnItems":[row(c)],"updatedAt":AT},
            "historyCursor":"cursor-1","hasMoreHistory":true,"latestLocalTurnOrdinal":4,
            "turnItemsOmitLocalVisible":true});
        state.thread("t", &snapshot).unwrap();
        assert_eq!(visible(&state), ["c"]);
        // Its run starts and ends before the client hears of it.
        state
            .thread("t", &event(2, "run.updated", run("r3", "completed")))
            .unwrap();
        assert_eq!(visible(&state), ["u", "c"]);
        assert_eq!(state.detail.as_ref().unwrap().visible[1].position, 1);
        state
            .thread("t", &event(3, "run.updated", run("r4", "running")))
            .unwrap();
        assert_eq!(visible(&state), ["u", "c", "w"]);
    }

    #[test]
    fn an_older_servers_snapshot_leaves_queued_messages_to_the_queue() {
        let text = json!({"messageId":"m","text":"hi","streaming":false});
        let answer = item("a", "assistant_message", 1, Some("r1"), text);
        let waiting = queued_message("u", 2, "r2");
        // It never reached the agent.
        let withdrawn = queued_message("w", 3, "r3");
        // Another thread's row is not this one's to judge.
        let mut inherited = row(queued_message("i", 0, "r2"));
        inherited["visibility"] = json!("inherited");
        inherited["sourceThreadId"] = json!("other");
        for (omits, items) in [
            (false, json!([answer, waiting, withdrawn])),
            // Without the items its rows already bring.
            (true, json!([])),
        ] {
            let mut state = State::default();
            let snapshot = json!({"kind":"snapshot","snapshotSequence":1,"projection":{
                "thread":{"id":"t","projectId":"p","title":"T"},
                "runs":[run("r1", "completed"), run("r2", "queued"), run("r3", "cancelled")],
                "turnItems":items,
                "visibleTurnItems":[inherited, row(answer.clone()), row(waiting.clone()),
                    row(withdrawn.clone())],"updatedAt":AT},
                "turnItemsOmitLocalVisible":omits});
            state.thread("t", &snapshot).unwrap();
            assert_eq!(visible(&state), ["i", "a"], "items left out: {omits}");
            // Its run starts: the conversation takes it back.
            state
                .thread("t", &event(2, "run.updated", run("r2", "running")))
                .unwrap();
            assert_eq!(visible(&state), ["i", "a", "u"], "items left out: {omits}");
        }
    }

    #[test]
    fn a_cancelled_message_stays_only_if_the_agent_got_it() {
        let mut state = detail();
        for (sequence, id) in [(2, "a"), (3, "b")] {
            state
                .thread("t", &event(sequence, "run.created", run(id, "queued")))
                .unwrap();
        }
        for (sequence, id) in [(4, "a"), (5, "b")] {
            let message = queued_message(&format!("u-{id}"), sequence, id);
            state
                .thread("t", &event(sequence, "turn-item.updated", message))
                .unwrap();
        }
        state
            .thread("t", &event(6, "run.updated", run("a", "cancelled")))
            .unwrap();
        let mut started = run("b", "cancelled");
        started["startedAt"] = json!(AT);
        state
            .thread("t", &event(7, "run.updated", started))
            .unwrap();
        assert_eq!(visible(&state), ["u-b"]);
    }

    #[test]
    fn a_cancelled_stop_request_does_not_show_a_steers_interruption() {
        let mut state = detail();
        state
            .thread("t", &event(2, "run.created", run("r", "running")))
            .unwrap();
        let attempt = json!({"id":"at","runId":"r","rootNodeId":"n","status":"superseded"});
        state
            .thread("t", &event(3, "run-attempt.updated", attempt))
            .unwrap();
        let result = json!({"nodeId":"n"});
        let result = item("result", "run_interrupt_result", 2, Some("r"), result);
        state
            .thread("t", &event(4, "turn-item.updated", result))
            .unwrap();
        assert!(visible(&state).is_empty());
        let request = |status: &str| {
            let status = json!({"status":status});
            item("request", "run_interrupt_request", 1, Some("r"), status)
        };
        state
            .thread("t", &event(5, "turn-item.updated", request("cancelled")))
            .unwrap();
        // The result is still a plain steer's.
        let result = json!({"nodeId":"n"});
        let result = item("result", "run_interrupt_result", 2, Some("r"), result);
        state
            .thread("t", &event(6, "turn-item.updated", result.clone()))
            .unwrap();
        assert_eq!(visible(&state), ["request"]);
        // A request that stands shows both.
        state
            .thread("t", &event(7, "turn-item.updated", request("completed")))
            .unwrap();
        state
            .thread("t", &event(8, "turn-item.updated", result))
            .unwrap();
        assert_eq!(visible(&state), ["request", "result"]);
    }

    const LATER: &str = "2026-01-01T00:05:00.000Z";

    /// Applies an event that occurred at [`LATER`].
    fn apply_later(state: &mut State, sequence: u64, kind: &str, payload: Value) {
        let mut event = event(sequence, kind, payload);
        event["event"]["occurredAt"] = json!(LATER);
        state.thread("t", &event).unwrap();
    }

    fn updated_at(state: &State) -> &str {
        &state.detail.as_ref().unwrap().updated_at
    }

    /// The open thread after one event, and the time of its last activity.
    fn thread_after(kind: &str, payload: Value) -> (Value, String) {
        let mut state = detail();
        apply_later(&mut state, 2, kind, payload);
        let at = updated_at(&state).to_owned();
        (state.detail.unwrap().thread.clone(), at)
    }

    #[test]
    fn events_that_are_not_activity_update_the_thread_and_leave_its_time() {
        let tagged = json!({"id":"t","projectId":"p","title":"T","tags":["a"],"updatedAt":AT});
        for kind in [
            "thread.visited",
            "thread.marked-unread",
            "thread.tags-updated",
            "thread.tool-overrides-updated",
        ] {
            let (thread, at) = thread_after(kind, tagged.clone());
            assert_eq!(thread, tagged, "{kind}");
            assert_eq!(at, AT, "{kind}");
        }
        // Reordering and issue refreshes keep the time the server gives the thread.
        let mut synced = tagged.clone();
        synced["updatedAt"] = json!("2026-01-01T00:01:00.000Z");
        for kind in [
            "thread.active-reordered",
            "thread.pull-request-synced",
            "thread.issue-synced",
        ] {
            let (thread, at) = thread_after(kind, synced.clone());
            assert_eq!(thread, synced, "{kind}");
            assert_eq!(at, "2026-01-01T00:01:00.000Z", "{kind}");
        }
        // Without one, the time already known stands.
        let untimed = json!({"id":"t","projectId":"p","title":"T"});
        assert_eq!(thread_after("thread.issue-synced", untimed).1, AT);
        let (thread, at) = thread_after("thread.guest-share-updated", tagged.clone());
        assert_eq!((thread, at.as_str()), (tagged, LATER));
    }

    #[test]
    fn a_recorded_visit_changes_only_the_visit() {
        let visit = json!({"lastVisitedAt":LATER,"opens":[LATER]});
        let (thread, at) = thread_after("thread.visit-recorded", visit);
        assert_eq!(
            thread,
            json!({"id":"t","projectId":"p","title":"T","lastVisitedAt":LATER,"opens":[LATER]})
        );
        assert_eq!(at, AT);
        // A visit that does not count as an opening keeps the openings known.
        let (thread, _) = thread_after("thread.visit-recorded", json!({"lastVisitedAt":LATER}));
        assert_eq!(thread["lastVisitedAt"], LATER);
        assert!(thread.get("opens").is_none());
    }

    #[test]
    fn a_thread_event_without_its_thread_is_refused() {
        for payload in [json!(null), json!({}), json!({"id":"other"}), json!("t")] {
            let mut state = detail();
            for kind in ["thread.tags-updated", "thread.issue-synced"] {
                let sequence = state.thread_sequence.unwrap() + 1;
                let refused = event(sequence, kind, payload.clone());
                assert!(state.thread("t", &refused).is_err(), "{kind} {payload}");
            }
            // A visit that says nothing changes nothing.
            let sequence = state.thread_sequence.unwrap() + 1;
            let visit = event(sequence, "thread.visit-recorded", payload);
            state.thread("t", &visit).unwrap();
            let detail = state.detail.as_ref().unwrap();
            assert_eq!(detail.thread, json!({"id":"t","projectId":"p","title":"T"}));
        }
    }

    #[test]
    fn a_run_keeps_what_it_returned() {
        let mut state = detail();
        let output = |state: &State| {
            state
                .detail
                .as_ref()
                .unwrap()
                .run("r")
                .unwrap()
                .output
                .clone()
        };
        let returned = json!({"value":{"ok":true},"submittedAt":AT});
        // Output for a run this client does not hold changes nothing.
        apply_later(
            &mut state,
            2,
            "run.output-submitted",
            json!({"runId":"r","output":returned}),
        );
        assert!(state.detail.as_ref().unwrap().runs.is_empty());
        apply_later(&mut state, 3, "run.created", run("r", "running"));
        apply_later(
            &mut state,
            4,
            "run.output-submitted",
            json!({"runId":"r","output":returned}),
        );
        assert_eq!(output(&state), Some(returned.clone()));
        // The run's own update was written from the run as it started.
        apply_later(&mut state, 5, "run.updated", run("r", "completed"));
        assert_eq!(output(&state), Some(returned));
        assert_eq!(updated_at(&state), LATER);
    }

    #[test]
    fn events_this_client_does_not_know_are_not_activity() {
        let (thread, at) = thread_after("thread.teleported", json!({"id":"elsewhere"}));
        assert_eq!(thread["id"], "t");
        assert_eq!(at, AT);
        assert_eq!(
            thread_after("checkpoint.rollback-requested", json!({})).1,
            LATER
        );
        // Session lifecycle and record cleanup are not either, though both apply.
        let mut state = detail();
        apply_later(
            &mut state,
            2,
            "provider-session.attached",
            json!({"id":"s"}),
        );
        assert_eq!(updated_at(&state), AT);
        assert_eq!(state.detail.as_ref().unwrap().provider_sessions.len(), 1);
        let mut cleanup = event(3, "run.created", run("r", "interrupted"));
        cleanup["event"]["occurredAt"] = json!(LATER);
        cleanup["event"]["cleanup"] = json!(true);
        state.thread("t", &cleanup).unwrap();
        assert_eq!(updated_at(&state), AT);
        assert_eq!(state.detail.as_ref().unwrap().runs.len(), 1);
        apply_later(&mut state, 4, "run.updated", run("r", "completed"));
        assert_eq!(updated_at(&state), LATER);
    }

    #[test]
    fn the_open_thread_follows_its_provider_thread() {
        let mut state = detail();
        let active =
            |state: &State| state.detail.as_ref().unwrap().thread["activeProviderThreadId"].clone();
        let provider_thread = |id: &str, thread: &str| {
            json!({"id":id,"appThreadId":thread,"status":"active","providerSessionId":"s",
                "nativeThreadRef":{"nativeId":"n"},"firstRunOrdinal":1})
        };
        apply_later(
            &mut state,
            2,
            "provider-thread.updated",
            provider_thread("pt", "t"),
        );
        assert_eq!(active(&state), "pt");
        // Another thread's provider thread, and the placeholder of a queued
        // run that has not reached a provider, do not take its place.
        apply_later(
            &mut state,
            3,
            "provider-thread.updated",
            provider_thread("child", "other"),
        );
        let placeholder = json!({"id":"next","appThreadId":"t","status":"not_loaded",
            "providerSessionId":null,"nativeThreadRef":null,"firstRunOrdinal":null});
        apply_later(&mut state, 4, "provider-thread.updated", placeholder);
        assert_eq!(active(&state), "pt");
        assert_eq!(state.detail.as_ref().unwrap().provider_threads.len(), 3);
        apply_later(
            &mut state,
            5,
            "provider-thread.updated",
            provider_thread("next", "t"),
        );
        assert_eq!(active(&state), "next");
    }

    #[test]
    fn unknown_items_and_stale_sequences_are_skipped() {
        let mut state = detail();
        state
            .thread(
                "t",
                &event(
                    3,
                    "turn-item.updated",
                    item("x", "hologram", 1, None, json!({})),
                ),
            )
            .unwrap();
        let text = json!({"messageId":"m","text":"late","streaming":false});
        state
            .thread(
                "t",
                &event(
                    2,
                    "turn-item.updated",
                    item("a", "assistant_message", 1, None, text),
                ),
            )
            .unwrap();
        assert!(visible(&state).is_empty());
    }

    #[test]
    fn reopened_threads_show_from_the_recent_ones() {
        let mut state = detail();
        state.switch_detail(Some("other"));
        assert!(state.detail.is_none());
        state.switch_detail(Some("t"));
        assert_eq!(state.detail.as_ref().unwrap().id(), "t");
        // Its events still apply after the kept sequence.
        let renamed = json!({"id":"t","projectId":"p","title":"New"});
        state
            .thread("t", &event(2, "thread.metadata-updated", renamed))
            .unwrap();
        assert_eq!(state.detail.as_ref().unwrap().thread["title"], "New");
    }

    fn shell_thread(id: &str, extra: Value) -> Value {
        let mut thread = json!({"id":id,"projectId":"p","title":"T","providerInstanceId":"codex",
            "modelSelection":{"instanceId":"codex","model":"gpt"},"runtimeMode":"full-access",
            "interactionMode":"default","branch":null,"worktreePath":null,
            "lineage":{"parentThreadId":null,"relationshipToParent":null,"rootThreadId":id},
            "forkedFrom":null,"activeProviderThreadId":null,"latestRunId":null,"activeRunId":null,
            "status":"idle","pendingRuntimeRequest":null,"latestVisibleMessage":null,
            "latestUserMessageAt":null,"hasActionableProposedPlan":false,"itemCount":0,
            "visibleItemCount":0,"createdAt":AT,"updatedAt":AT,"archivedAt":null,
            "settledOverride":null,"settledAt":null,"deletedAt":null});
        for (key, value) in extra.as_object().unwrap() {
            thread[key] = value.clone();
        }
        thread
    }

    #[test]
    fn shell_rows_present_runs_and_requests() {
        let running = shell_thread(
            "a",
            json!({"latestRunId":"r","activeRunId":"r","status":"running",
                "activeProviderThreadId":"pt","latestRunStartedAt":AT,
                "pendingRuntimeRequest":{"id":"q","kind":"command","createdAt":AT}}),
        );
        let thread = Thread::from_shell(&running).unwrap();
        assert!(thread.is_running());
        assert!(thread.has_pending_approvals);
        assert_eq!(thread.latest_run.as_ref().unwrap().completed_at, None);
        assert_eq!(thread.working_started_at().as_deref(), Some(AT));

        let idle = shell_thread("b", json!({"latestRunId":"r","status":"idle"}));
        let thread = Thread::from_shell(&idle).unwrap();
        assert!(!thread.is_running());
        let run = thread.latest_run.unwrap();
        assert_eq!(run.status, "completed");
        assert_eq!(run.completed_at.as_deref(), Some(AT));
    }

    #[test]
    fn subagent_requests_reach_their_ancestors() {
        let mut state = State::default();
        // Its agent was woken for the question, and left it to the user.
        let asked = shell_thread("p1", json!({"latestRunId":"r","latestRunRequestedAt":AT}));
        let child = shell_thread(
            "c",
            json!({"status":"running","creationSource":"mcp",
                "lineage":{"parentThreadId":"p1","relationshipToParent":"subagent","rootThreadId":"p1"},
                "pendingRuntimeRequest":{"id":"q","kind":"user_input","createdAt":AT}}),
        );
        let shell = json!({"kind":"snapshot","snapshot":{"snapshotSequence":1,"projects":[],
            "threads":[asked, child],"archivedThreads":[]}});
        state.shell(&shell).unwrap();
        assert_eq!(
            state.threads[0].pending_subagent_request.as_deref(),
            Some("user_input")
        );
        // Archiving moves a row out of the shell.
        let archived = json!({"kind":"thread.updated","sequence":2,"location":"archive",
            "thread":shell_thread("p1", json!({}))});
        state.shell(&archived).unwrap();
        assert_eq!(state.threads.len(), 1);
    }

    fn lineage(parent: &str, relationship: &str, extra: Value) -> Value {
        let mut lineage = json!({"parentThreadId":parent,"relationshipToParent":relationship,
            "rootThreadId":"root"});
        for (key, value) in extra.as_object().unwrap() {
            lineage[key] = value.clone();
        }
        lineage
    }

    #[test]
    fn lists_leave_out_subagents_side_chats_and_workflow_steps() {
        let listed = |lineage: Value| {
            let raw = shell_thread("a", json!({"lineage":lineage}));
            Thread::from_shell(&raw).unwrap().is_listed()
        };
        for shown in [
            json!({"parentThreadId":null,"relationshipToParent":null,"rootThreadId":"a"}),
            json!({}),
            lineage("root", "fork", json!({})),
            lineage(
                "root",
                "fork",
                json!({"sideChat":false,"workflowStep":null}),
            ),
            // A value it does not understand never hides a thread.
            lineage("root", "fork", json!({"sideChat":"yes","workflowStep":{}})),
        ] {
            assert!(listed(shown.clone()), "{shown}");
        }
        for hidden in [
            lineage("root", "subagent", json!({})),
            lineage("root", "fork", json!({"sideChat":true})),
            lineage("root", "fork", json!({"workflowStep":true})),
        ] {
            assert!(!listed(hidden.clone()), "{hidden}");
        }
    }

    #[test]
    fn a_workflow_step_is_listed_while_it_waits_on_the_user() {
        let request = |kind: &str| json!({"id":"q","kind":kind,"createdAt":AT});
        let listed = |mark: Value, request: Value| {
            let lineage = lineage("root", "fork", mark);
            let raw = shell_thread(
                "a",
                json!({"lineage":lineage,"pendingRuntimeRequest":request}),
            );
            Thread::from_shell(&raw).unwrap().is_listed()
        };
        let step = json!({"workflowStep":true});
        for kind in ["user_input", "command", "file-change"] {
            assert!(listed(step.clone(), request(kind)), "{kind}");
            // A side chat asks on the thread it belongs to.
            assert!(!listed(json!({"sideChat":true}), request(kind)), "{kind}");
        }
        // Answered, or nothing the user can answer.
        for quiet in [Value::Null, request("auth_refresh")] {
            assert!(!listed(step.clone(), quiet.clone()), "{quiet}");
        }
        // A step's own subagent asks through the step.
        let step = shell_thread("step", json!({"lineage":{"workflowStep":true}}));
        let agent = |status: &str| {
            shell_thread(
                "agent",
                json!({"lineage":lineage("step", "subagent", json!({})),"status":status,
                    "pendingRuntimeRequest":request("command")}),
            )
        };
        for (status, shown) in [("running", true), ("completed", false)] {
            let mut state = State::default();
            let shell = json!({"kind":"snapshot","snapshot":{"snapshotSequence":1,"projects":[],
                "threads":[step, agent(status)]}});
            state.shell(&shell).unwrap();
            let listed: Vec<bool> = state.threads.iter().map(|t| t.is_listed()).collect();
            assert_eq!(listed, [shown, false], "{status}");
        }
    }

    #[test]
    fn a_side_chats_request_shows_on_the_thread_it_belongs_to() {
        let request = json!({"id":"q","kind":"user_input","createdAt":AT});
        let side = lineage("fork", "fork", json!({"sideChat":true}));
        let agent = lineage("side", "subagent", json!({}));
        let approval = json!({"id":"q","kind":"command","createdAt":AT});
        let requests = |threads: Value| {
            let mut state = State::default();
            let shell = json!({"kind":"snapshot","snapshot":{"snapshotSequence":1,"projects":[],
                "threads":threads}});
            state.shell(&shell).unwrap();
            state
                .threads
                .iter()
                .filter_map(|t| Some((t.id.clone(), t.pending_subagent_request.clone()?)))
                .collect::<Vec<_>>()
        };
        let parent = shell_thread(
            "fork",
            json!({"lineage":lineage("root", "fork", json!({}))}),
        );
        // Its run may have ended: the question still waits for the user.
        let asking = shell_thread(
            "side",
            json!({"lineage":side,"status":"completed","pendingRuntimeRequest":request}),
        );
        let root = shell_thread("root", json!({}));
        assert_eq!(
            requests(json!([root, parent, asking])),
            [("fork".to_owned(), "user_input".to_owned())]
        );
        // A subagent of the side chat asks on both.
        let quiet = shell_thread("side", json!({"lineage":side}));
        let agent = shell_thread(
            "agent",
            json!({"lineage":agent,"status":"running","pendingRuntimeRequest":approval}),
        );
        assert_eq!(
            requests(json!([root, parent, quiet, agent])),
            [
                ("fork".to_owned(), "approval".to_owned()),
                ("side".to_owned(), "approval".to_owned())
            ]
        );
    }

    #[test]
    fn projects_say_when_they_are_archived_or_pinned() {
        let project = |extra: Value| -> Project {
            let mut raw = json!({"id":"p","title":"P","workspaceRoot":"/p"});
            for (key, value) in extra.as_object().unwrap() {
                raw[key] = value.clone();
            }
            decode(&raw).unwrap()
        };
        let dates = |project: Project| (project.pinned_at, project.archived_at);
        assert_eq!(
            dates(project(json!({"pinnedAt":AT,"archivedAt":AT}))),
            (Some(AT.to_owned()), Some(AT.to_owned()))
        );
        for open in [
            json!({}),
            json!({"pinnedAt":null,"archivedAt":null}),
            json!({"pinnedAt":7,"archivedAt":[]}),
        ] {
            assert_eq!(dates(project(open.clone())), (None, None), "{open}");
        }
    }

    #[test]
    fn projects_say_which_folders_they_track() {
        let tracked = |folders: Option<Value>| {
            let mut raw = json!({"id":"p","title":"P","workspaceRoot":"/p"});
            if let Some(folders) = folders {
                raw["trackedFolders"] = folders;
            }
            decode::<Project>(&raw).unwrap().tracked_folders
        };
        let lib = json!({"path":"/work/lib","name":"lib","later":true});
        assert_eq!(tracked(Some(json!([lib]))), Some(vec![lib]));
        assert_eq!(tracked(Some(json!([]))), Some(Vec::new()));
        // An older server says nothing; what cannot be read counts as nothing.
        for silent in [None, Some(json!(null)), Some(json!("lib"))] {
            assert_eq!(tracked(silent.clone()), None, "{silent:?}");
        }
    }

    /// Its first prompt says so, and nothing else does.
    #[test]
    fn a_thread_opens_with_a_workflow_when_its_first_prompt_is_one() {
        let opens = |prompts: &[Value]| {
            let row = |(position, script): (usize, &Value)| {
                let mut item = json!({"id":position.to_string(),"type":"user_message","text":"go"});
                if !script.is_null() {
                    item["workflowScript"] = script.clone();
                }
                json!({"position":position,"visibility":"local","item":item})
            };
            let answer = json!({"position":9,"visibility":"local","item":
                {"id":"a","type":"assistant_message","workflowScript":true}});
            let rows = std::iter::once(answer).chain(prompts.iter().enumerate().map(row));
            let raw = json!({"thread":{"id":"t"},"visibleTurnItems":rows.collect::<Vec<_>>()});
            serde_json::from_value::<Detail>(raw)
                .unwrap()
                .opens_with_a_workflow()
        };
        assert!(opens(&[json!(true)]));
        assert!(opens(&[json!(true), Value::Null]));
        assert!(!opens(&[Value::Null, json!(true)]));
        assert!(!opens(&[]));
        for odd in [json!(false), json!("true"), json!(1), json!({})] {
            assert!(!opens(std::slice::from_ref(&odd)), "{odd}");
        }
    }

    #[test]
    fn a_parked_subagent_waits_and_a_remote_one_names_its_environment() {
        let agent = |extra: Value| -> Subagent {
            let mut raw = json!({"id":"n","status":"idle","childThreadId":null});
            for (key, value) in extra.as_object().unwrap() {
                raw[key] = value.clone();
            }
            decode(&raw).unwrap()
        };
        for (extra, shown) in [
            (json!({}), "idle"),
            (json!({"parked":true}), "waiting"),
            (json!({"parked":null}), "idle"),
            (json!({"parked":"soon"}), "idle"),
            (json!({"parked":true,"status":"completed"}), "completed"),
            (json!({"status":"dreaming"}), "dreaming"),
        ] {
            assert_eq!(agent(extra.clone()).display_status(), shown, "{extra}");
        }
        let remote = json!({"environmentId":"e","threadId":"far","label":"Workshop"});
        let named = agent(json!({"remoteChild":remote}));
        assert_eq!(named.remote_label(), Some("Workshop"));
        assert_eq!(named.child_thread_id, None);
        for unnamed in [
            json!({}),
            json!({"remoteChild":null}),
            json!({"remoteChild":7}),
        ] {
            assert_eq!(agent(unnamed.clone()).remote_label(), None, "{unnamed}");
        }
    }

    #[test]
    fn subagent_titles_read_as_names() {
        assert_eq!(
            subagent_display_title("Subagent: /root/code_review/"),
            "Code Review"
        );
        assert_eq!(
            subagent_display_title("Explore the repo"),
            "Explore the repo"
        );
    }
}
