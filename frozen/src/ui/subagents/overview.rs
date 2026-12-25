//! Which subagents a thread has, in what order and under which parent, and what each does
//! (`client-runtime/state/threadSubagents.ts`, `deriveThreadSubagentsOverview`): the ones its
//! projection records, those the thread list knows it by, and what they launched themselves. The
//! active ones first, then the latest.
//!
//! Every row is listed: T3 folds the older ones under "earlier" and loads them by pages.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::model::{Detail, Subagent, Thread};
pub(crate) use crate::ui::lifecycle::active as working;
use crate::ui::lifecycle::plain_detail;
use crate::ui::subagents::card::running_on;
use crate::ui::thread_details::{Stop, stop_of_agent};

/// What a thread, or one under it, is doing that its tab and its row show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Activity {
    Approval,
    Input,
    Running,
}

/// `sideChatTabState`: the requests of the thread or of one below it, then its turn.
pub(crate) fn activity_of(thread: &Thread) -> Option<Activity> {
    let below = thread.pending_subagent_request.as_deref();
    if thread.has_pending_approvals || below == Some("approval") {
        Some(Activity::Approval)
    } else if thread.has_pending_user_input || below == Some("user_input") {
        Some(Activity::Input)
    } else if thread.is_running() {
        Some(Activity::Running)
    } else {
        None
    }
}

/// How a subagent stands, from its parent's record and its own thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Standing {
    /// One of `VALID_SUBAGENT_STATUSES`.
    pub status: &'static str,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub updated_at: Option<String>,
    /// Its thread did something after the record: what the record says of its work is past.
    pub outdated: bool,
}

impl Standing {
    pub(crate) fn active(&self) -> bool {
        working(self.status)
    }

    pub(crate) fn elapsed(&self) -> Option<String> {
        crate::ui::lifecycle::elapsed(
            self.status,
            self.started_at.as_deref(),
            self.completed_at.as_deref(),
        )
    }
}

/// `normalizeSubagentStatus`: what this version does not know reads as idle.
fn normalized(status: &str) -> &'static str {
    match status {
        "preparing" | "starting" | "queued" | "pending" => "pending",
        "in_progress" | "running" => "running",
        "blocked" | "waiting" => "waiting",
        "error" | "failed" => "failed",
        "rolled_back" | "interrupted" => "interrupted",
        "completed" => "completed",
        "cancelled" => "cancelled",
        _ => "idle",
    }
}

fn shell_status(shell: &Thread) -> &'static str {
    normalized(&crate::ui::thread_details::shell_status(shell))
}

fn millis(at: Option<&str>) -> i64 {
    at.and_then(crate::timeline::parse_time)
        .map_or(0, |at| at.timestamp_millis())
}

/// `reconcileProjectedSubagentWithShell`: a settled record gives way to its thread, when that one
/// works again or did since. `None` when there is neither.
pub(crate) fn standing(agent: Option<&Subagent>, shell: Option<&Thread>) -> Standing {
    let recorded = agent.map(|agent| Standing {
        status: normalized(&agent.status),
        started_at: agent.started_at.clone(),
        completed_at: agent.completed_at.clone(),
        updated_at: Some(agent.updated_at.clone()).filter(|at| !at.is_empty()),
        outdated: false,
    });
    let Some(shell) = shell else {
        return recorded.unwrap_or(Standing {
            status: "idle",
            ..Standing::default()
        });
    };
    let run = shell.latest_run.as_ref();
    let live = shell.activity_run_status.clone().flatten().is_some() || shell.status == "queued";
    if let (Some(recorded), Some(agent)) = (&recorded, agent) {
        let at = recorded.completed_at.as_deref();
        let at = at.or(recorded.updated_at.as_deref());
        let known = millis(at.or(recorded.started_at.as_deref()));
        let since = run.map_or(0, |run| {
            millis(run.requested_at.as_deref()).max(millis(run.started_at.as_deref()))
        });
        let newer = live || since > known;
        if agent.workflow.is_some() || recorded.active() || !newer {
            return recorded.clone();
        }
    }
    let status = shell_status(shell);
    let working = working(status);
    let started_at = if live || working {
        shell.activity_run_started_at.clone().flatten()
    } else {
        run.and_then(|run| run.started_at.clone())
            .or_else(|| agent.is_none().then(|| shell.created_at.clone()))
    };
    let completed_at = run
        .and_then(|run| run.completed_at.clone())
        .filter(|_| !live && !working);
    Standing {
        status,
        updated_at: completed_at.clone().or_else(|| started_at.clone()),
        started_at,
        completed_at,
        outdated: true,
    }
}

/// One step of a workflow.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Member {
    /// Tells it from the others of its workflow.
    pub key: String,
    pub title: String,
    pub status: &'static str,
    pub thread_id: Option<String>,
    /// Taken from an earlier run of the workflow.
    pub cached: bool,
    /// Epoch milliseconds.
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub detail: Option<String>,
    pub model: Option<String>,
    /// `workflowMemberModelSelection`: its effort and its speed.
    pub options: Option<Value>,
}

impl Member {
    pub(crate) fn settled(&self) -> bool {
        matches!(
            self.status,
            "completed" | "failed" | "cancelled" | "interrupted"
        )
    }

    /// `WorkflowMemberElapsed`, at the time `now` in epoch milliseconds.
    pub(crate) fn elapsed(&self, now: i64) -> Option<String> {
        let end = if working(self.status) {
            now
        } else {
            self.ended_at?
        };
        Some(crate::ui::lifecycle::elapsed_label(
            (end - self.started_at?) / 1000,
        ))
    }
}

/// A phase of a workflow that has steps.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Phase {
    pub index: i64,
    pub title: String,
    pub members: Vec<Member>,
}

impl Phase {
    pub(crate) fn settled(&self) -> usize {
        self.members.iter().filter(|m| m.settled()).count()
    }

    /// `phase.state === "running"`; an idle step can be woken: the phase is not over.
    pub(crate) fn running(&self) -> bool {
        let going = |member: &Member| working(member.status) || member.status == "idle";
        self.members.iter().any(going)
    }

    /// `phaseElapsed`: from the first step's start to the last one's end.
    pub(crate) fn elapsed(&self, now: i64) -> Option<String> {
        let start = self.members.iter().filter_map(|m| m.started_at).min()?;
        let end = if self.members.iter().any(|m| working(m.status)) {
            now
        } else {
            self.members.iter().filter_map(|m| m.ended_at).max()?
        };
        Some(crate::ui::lifecycle::elapsed_label((end - start) / 1000))
    }
}

/// `SubagentWorkflowGroup`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Workflow {
    pub phases: Vec<Phase>,
    pub unphased: Vec<Member>,
}

impl Workflow {
    fn members(&self) -> impl Iterator<Item = &Member> {
        let phased = self.phases.iter().flat_map(|phase| &phase.members);
        phased.chain(&self.unphased)
    }

    /// How its agents stand (`workflowOpeningHeadline`): one that can be woken still works for it.
    /// None when it has none.
    pub(crate) fn summary(&self) -> Option<String> {
        let statuses = self.members().map(|member| match member.status {
            "idle" => "running",
            status => status,
        });
        let statuses: Vec<&str> = statuses.collect();
        let noun = match statuses.len() {
            0 => return None,
            1 => "agent",
            _ => "agents",
        };
        let standing = crate::ui::lifecycle::summarize(&statuses);
        Some(format!("{} {noun} \u{b7} {standing}", statuses.len()))
    }

    /// `projectedSubagentsToRuntime` then `deriveWorkflowGroups`, of the coordinator's value.
    fn read(value: &Value, coordinator: &'static str) -> Self {
        let mut titles: HashMap<i64, String> = HashMap::new();
        let mut placed: Vec<(Option<i64>, i64, Member)> = Vec::new();
        for (at, agent) in value["agents"].as_array().into_iter().flatten().enumerate() {
            let order = agent["index"].as_i64().unwrap_or(at as i64);
            let phase = agent["phaseIndex"].as_i64();
            if let Some(phase) = phase {
                let title = agent["phaseTitle"].as_str().map(str::to_owned);
                let title = title.unwrap_or_else(|| format!("Phase {}", phase.saturating_add(1)));
                titles.entry(phase).or_insert(title);
            }
            placed.push((phase, order, member(agent, at, coordinator)));
        }
        for phase in value["phases"].as_array().into_iter().flatten() {
            if let (Some(index), Some(title)) = (phase["index"].as_i64(), phase["title"].as_str()) {
                titles.insert(index, title.to_owned());
            }
        }
        placed.sort_by_key(|(_, order, _)| *order);
        let mut workflow = Self::default();
        for (phase, _, member) in placed {
            let Some(index) = phase else {
                workflow.unphased.push(member);
                continue;
            };
            let known = workflow.phases.iter().position(|p| p.index == index);
            let at = known.unwrap_or_else(|| {
                workflow.phases.push(Phase {
                    index,
                    title: titles.get(&index).cloned().unwrap_or_default(),
                    members: Vec::new(),
                });
                workflow.phases.len() - 1
            });
            workflow.phases[at].members.push(member);
        }
        workflow.phases.sort_by_key(|phase| phase.index);
        workflow
    }
}

fn member(agent: &Value, at: usize, coordinator: &'static str) -> Member {
    let text = |key: &str| {
        let text = agent[key].as_str().map(str::trim);
        text.filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let mut status = normalized(agent["state"].as_str().unwrap_or_default());
    if agent["stopped"] == true {
        status = "cancelled";
    } else if matches!(status, "pending" | "running") && !working(coordinator) {
        // The coordinator ended without it.
        status = coordinator;
    }
    let started_at = agent["startedAt"].as_i64();
    let duration = agent["durationMs"].as_i64();
    let ended = agent["completedAt"].as_i64();
    let ended_at = ended.or_else(|| started_at?.checked_add(duration?));
    let result = text("result").or_else(|| text("error"));
    Member {
        key: agent["index"]
            .as_i64()
            .map_or(at.to_string(), |i| i.to_string()),
        title: text("label")
            .or_else(|| text("prompt").map(|prompt| prompt_title(&prompt)))
            .unwrap_or_else(|| "Subagent".into()),
        status,
        thread_id: text("childThreadId"),
        cached: agent["cached"] == true,
        started_at,
        ended_at,
        detail: result.and_then(|text| compact(&text)),
        model: text("model"),
        options: text("model").map(|_| {
            let effort = text("effort").map(|effort| json!({"id": "effort", "value": effort}));
            let speed = text("speed");
            let speed = speed.map(|speed| json!({"id": "fastMode", "value": speed == "fast"}));
            effort.into_iter().chain(speed).collect()
        }),
    }
}

/// A subagent as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub key: String,
    pub depth: usize,
    /// Its thread, when it has one here.
    pub thread_id: Option<String>,
    pub title: String,
    pub standing: Standing,
    /// Idle, but alive and waiting to be woken.
    pub parked: bool,
    pub attention: Option<Activity>,
    /// How many it launched.
    pub children: usize,
    pub stop: Option<Stop>,
    /// The instance and the model it runs on, and its provider's driver.
    pub instance: String,
    pub model: Option<String>,
    /// The options of that model, when they are known.
    pub options: Option<Value>,
    pub driver: String,
    /// Its branch, when it is not the thread's.
    pub branch: Option<String>,
    pub preview: Option<String>,
    /// The linked environment it runs on: its thread is there.
    pub remote: Option<String>,
    pub workflow: Option<Workflow>,
}

impl Row {
    /// The status that its label says; its dot and its time follow the one sent.
    pub(crate) fn shown_status(&self) -> &'static str {
        if self.parked && self.standing.status == "idle" {
            "waiting"
        } else {
            self.standing.status
        }
    }

    /// The status it counts as: a workflow whose steps still work does too.
    pub(crate) fn counted_status(&self) -> &'static str {
        let steps = self.workflow.iter().flat_map(Workflow::members);
        let mut working = steps.map(|m| m.status).filter(|status| working(status));
        match working.next() {
            Some(status) if !self.standing.active() => status,
            _ => self.standing.status,
        }
    }
}

/// `promptTitle`: the first line of what it was asked, when nothing names it.
fn prompt_title(prompt: &str) -> String {
    let line = prompt.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or_default();
    if line.chars().count() <= 80 {
        line.to_owned()
    } else {
        let cut: String = line.chars().take(77).collect();
        format!("{}...", cut.trim_end())
    }
}

/// `formatCompactPreview`: one line, without what the provider puts before it.
fn compact(raw: &str) -> Option<String> {
    let mut text = raw.trim();
    // "Requested model a; the provider reported running b. …"
    if let Some(rest) = text.strip_prefix("Requested model ")
        && let Some(at) = rest.find("; the provider reported running ")
        && let Some(end) = rest[at..].find(". ")
        && !rest[..at + end].contains('\n')
    {
        text = rest[at + end + 2..].trim_start();
    }
    let line = plain_detail(text).replace(['*', '#'], "");
    crate::ui::lifecycle::detail_preview(Some(&line))
}

/// What it does now, or what it ended with.
fn preview(
    agent: Option<&Subagent>,
    standing: &Standing,
    shell: Option<&Thread>,
) -> Option<String> {
    let recorded = agent.filter(|_| !standing.outdated).and_then(|agent| {
        let text = |text: &Option<String>| {
            let text = text.as_deref().map(str::trim).filter(|t| !t.is_empty());
            text.map(str::to_owned)
        };
        let (progress, result) = (text(&agent.progress), text(&agent.result));
        if standing.active() {
            progress.or(result)
        } else {
            // It says nothing that the status does not.
            let said = |text: &String| !text.starts_with("Child task ended with status");
            result.or(progress).filter(said)
        }
    });
    let said = shell.and_then(|shell| shell.latest_visible_message.as_ref());
    let said = said.filter(|message| message.role == "assistant");
    recorded
        .or_else(|| said.map(|message| message.text.clone()))
        .and_then(|text| compact(&text))
}

/// The children that only runs rolled back launched, and what each subagent that remains is.
fn partition(detail: &Detail) -> (Vec<&Subagent>, HashSet<&str>) {
    let undone: HashSet<&str> = detail
        .runs
        .iter()
        .filter(|run| run.status == "rolled_back")
        .map(|run| run.id.as_str())
        .collect();
    let (mut kept, mut gone) = (HashSet::new(), HashSet::new());
    let mut eligible = Vec::new();
    for agent in &detail.subagents {
        let out = agent
            .run_id
            .as_deref()
            .is_some_and(|run| undone.contains(run));
        let threads = if out { &mut gone } else { &mut kept };
        threads.extend(agent.child_thread_id.as_deref());
        threads.extend(member_threads(agent));
        if !out {
            eligible.push(agent);
        }
    }
    gone.retain(|thread| !kept.contains(thread));
    (eligible, gone)
}

fn member_threads(agent: &Subagent) -> impl Iterator<Item = &str> {
    let agents = agent.workflow.iter().filter_map(|w| w["agents"].as_array());
    agents.flatten().filter_map(|a| a["childThreadId"].as_str())
}

/// `hasAnyThreadSubagents`, for the thread `host`.
pub(crate) fn any(host: &str, detail: Option<&Detail>, threads: &[Arc<Thread>]) -> bool {
    let (eligible, gone) = detail.map(partition).unwrap_or_default();
    !eligible.is_empty()
        || threads.iter().any(|thread| {
            thread.lineage.parent_thread_id.as_deref() == Some(host)
                && is_child(thread)
                && !gone.contains(thread.id.as_str())
        })
}

/// Whether a subagent of the thread `host` works.
pub(crate) fn any_working(host: &str, detail: Option<&Detail>, threads: &[Arc<Thread>]) -> bool {
    let (eligible, gone) = detail.map(partition).unwrap_or_default();
    eligible
        .iter()
        .any(|agent| working(normalized(&agent.status)))
        || threads.iter().any(|thread| {
            thread.lineage.parent_thread_id.as_deref() == Some(host)
                && is_child(thread)
                && working(shell_status(thread))
                && !gone.contains(thread.id.as_str())
        })
}

fn is_child(thread: &Thread) -> bool {
    thread.is_subagent() && !thread.is_side_chat()
}

/// Of the records of one child, the one of its last work.
fn is_later(candidate: &Subagent, current: &Subagent) -> bool {
    let started = |agent: &Subagent| {
        let started = agent.started_at.as_deref();
        millis(started.or(Some(agent.updated_at.as_str())))
    };
    let order = |agent: &Subagent| (started(agent), millis(Some(&agent.updated_at)));
    order(candidate) >= order(current)
}

/// The record that `detail` has of its child `child`: its last.
pub(crate) fn record_of<'a>(detail: &'a Detail, child: &str) -> Option<&'a Subagent> {
    let of_it = |agent: &&Subagent| agent.child_thread_id.as_deref() == Some(child);
    let records = detail.subagents.iter().filter(of_it);
    records.reduce(|last, agent| if is_later(agent, last) { agent } else { last })
}

/// What opens a workflow's own thread, over its script.
#[derive(Debug)]
pub(crate) struct Opening {
    /// Its name, else what it is for; none when neither is said.
    pub title: Option<String>,
    /// What it is for, when that is not its title.
    pub description: Option<String>,
    /// The workflow itself, as a subagent.
    pub row: Row,
}

/// `resolveWorkflowOpening`: the workflow that runs in the thread `child`, as the `parent` that
/// launched it recorded it.
pub(crate) fn opening(parent: &Detail, child: &str) -> Option<Opening> {
    let agent = record_of(parent, child).filter(|agent| agent.workflow.is_some())?;
    let said = |text: Option<&str>| {
        let text = text.map(str::trim).filter(|text| !text.is_empty());
        text.map(str::to_owned)
    };
    let name = said(agent.workflow.as_ref().and_then(|w| w["name"].as_str()));
    let purpose = said(agent.title.as_deref());
    let title = name.or_else(|| purpose.clone());
    Some(Opening {
        description: purpose.filter(|purpose| Some(purpose) != title.as_ref()),
        title,
        row: describe(Some(parent), Some(agent), Some(child), None, None).0,
    })
}

/// How a subagent stops, when it can: what its parent `detail` recorded says it, else its own
/// thread, whose run stops if the app runs it.
pub(crate) fn stop_target(
    detail: Option<&Detail>,
    agent: Option<&Subagent>,
    shell: Option<&Thread>,
    standing: &Standing,
) -> Option<Stop> {
    if let (Some(detail), Some(agent)) = (detail, agent) {
        return stop_of_agent(detail, agent, shell);
    }
    shell
        .filter(|shell| standing.active() && !shell.is_provider_native_subagent())
        .and_then(|shell| shell.active_run_id.clone())
        .map(|run_id| Stop::Thread { run_id })
}

/// What stands for a subagent before it is placed.
struct Entry<'a> {
    key: String,
    thread: Option<&'a str>,
    agent: Option<&'a Subagent>,
    /// The id under which it launches others.
    launcher: Option<&'a str>,
    placed: bool,
}

struct Node<'a> {
    row: Row,
    parent: Option<usize>,
    launcher: Option<&'a str>,
    /// It or one below it works.
    live: bool,
    time: i64,
}

/// The subagents of the thread `host`, each under the one that launched it.
pub(crate) fn overview(host: &str, detail: Option<&Detail>, threads: &[Arc<Thread>]) -> Vec<Row> {
    let shells: HashMap<&str, &Thread> = threads
        .iter()
        .map(|thread| (thread.id.as_str(), thread.as_ref()))
        .collect();
    let (eligible, undone) = detail.map(partition).unwrap_or_default();
    let host_branch = shells.get(host).and_then(|shell| shell.branch.as_deref());

    // The records, one for each child: its last.
    let mut local: Vec<&Subagent> = Vec::new();
    let mut latest: HashMap<(&str, &str), usize> = HashMap::new();
    for agent in eligible {
        let remote = agent.remote_child.as_ref();
        let child = match (&agent.child_thread_id, remote) {
            (Some(child), _) => ("", child.as_str()),
            (None, Some(remote)) => (
                remote["environmentId"].as_str().unwrap_or_default(),
                remote["threadId"].as_str().unwrap_or_default(),
            ),
            (None, None) => {
                local.push(agent);
                continue;
            }
        };
        match latest.get(&child) {
            Some(&at) if is_later(agent, local[at]) => local[at] = agent,
            Some(_) => {}
            None => {
                latest.insert(child, local.len());
                local.push(agent);
            }
        }
    }
    // Archived and deleted children leave the list; the parent keeps its record. The list is whole
    // once it holds the parent. A child at work stays: its record can come before its thread.
    let listed = shells.contains_key(host);
    local.retain(|agent| {
        let child = agent.child_thread_id.as_deref();
        let missing = child.is_some_and(|child| !shells.contains_key(child));
        !(listed && missing) || working(normalized(&agent.status))
    });

    let mut children: HashMap<&str, Vec<&Thread>> = HashMap::new();
    for thread in threads.iter().filter(|thread| is_child(thread)) {
        if let Some(parent) = thread.lineage.parent_thread_id.as_deref()
            && !undone.contains(thread.id.as_str())
        {
            children.entry(parent).or_default().push(thread);
        }
    }

    // A workflow's steps are shown under it, not beside it.
    let mut visited: HashSet<&str> = HashSet::from([host]);
    visited.extend(local.iter().flat_map(|agent| member_threads(agent)));

    let recorded: HashSet<&str> = local
        .iter()
        .filter_map(|agent| agent.child_thread_id.as_deref())
        .collect();
    let mut entries: Vec<Entry> = local
        .iter()
        .filter(|agent| {
            let child = agent.child_thread_id.as_deref();
            !child.is_some_and(|child| visited.contains(child))
        })
        .map(|agent| Entry {
            key: match &agent.child_thread_id {
                Some(child) => format!("thread:{child}"),
                None => format!("subagent:{}", agent.id),
            },
            thread: agent.child_thread_id.as_deref(),
            agent: Some(agent),
            launcher: Some(agent.id.as_str()),
            placed: false,
        })
        .collect();
    let unrecorded = children.get(host).into_iter().flatten();
    entries.extend(
        unrecorded
            .filter(|shell| {
                !visited.contains(shell.id.as_str()) && !recorded.contains(shell.id.as_str())
            })
            .map(|shell| Entry {
                key: format!("thread:{}", shell.id),
                thread: Some(shell.id.as_str()),
                agent: None,
                launcher: shell
                    .forked_from
                    .as_ref()
                    .filter(|from| from["type"] == "node")
                    .and_then(|from| from["nodeId"].as_str()),
                placed: false,
            }),
    );
    // A provider's agent launched by another is recorded here too: it goes under that one.
    let launchers: HashSet<&str> = entries.iter().filter_map(|entry| entry.launcher).collect();
    let parent_of = |entry: &Entry| {
        let agent = entry.agent.filter(|a| a.origin == "provider_native")?;
        let parent = agent.parent_node_id.as_str();
        launchers.get(parent).copied()
    };
    let mut nested: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        match parent_of(entry) {
            Some(parent) => nested.entry(parent).or_default().push(at),
            None => roots.push(at),
        }
    }
    // Those that launch each other in a circle have no root: each left over by the others is one.
    roots.extend(nested.values().flatten().copied());
    roots.sort_by_key(|&at| parent_of(&entries[at]).is_some());

    // Built from the roots down, without recursion: the server says how deep it goes.
    let mut nodes: Vec<Node> = Vec::new();
    let row = |agent: Option<&Subagent>, thread: Option<&str>| {
        let shell = thread.and_then(|thread| shells.get(thread).copied());
        describe(detail, agent, thread, shell, host_branch)
    };
    for root in roots {
        let first = nodes.len();
        place(&mut nodes, &mut entries, &mut visited, root, None, &row);
        let mut at = first;
        while at < nodes.len() {
            let launched = nodes[at].launcher.and_then(|id| nested.get(id));
            for &entry in launched.into_iter().flatten() {
                place(
                    &mut nodes,
                    &mut entries,
                    &mut visited,
                    entry,
                    Some(at),
                    &row,
                );
            }
            // The threads its own thread launched, and for a workflow those of its steps.
            let threads = nodes[at].row.thread_id.iter();
            let steps = nodes[at].row.workflow.iter().flat_map(Workflow::members);
            let owners: Vec<String> = threads
                .chain(steps.filter_map(|member| member.thread_id.as_ref()))
                .cloned()
                .collect();
            for owner in owners {
                for shell in children.get(owner.as_str()).into_iter().flatten() {
                    if visited.insert(shell.id.as_str()) {
                        let (standing, time) = row(None, Some(shell.id.as_str()));
                        nodes.push(node(standing, time, Some(at), None));
                    }
                }
            }
            at += 1;
        }
    }
    flatten(nodes)
}

fn node(row: Row, time: i64, parent: Option<usize>, launcher: Option<&str>) -> Node<'_> {
    Node {
        live: working(row.counted_status()),
        row,
        parent,
        launcher,
        time,
    }
}

/// Adds the entry `at` under `parent`, unless it is shown already.
fn place<'a>(
    nodes: &mut Vec<Node<'a>>,
    entries: &mut [Entry<'a>],
    visited: &mut HashSet<&'a str>,
    at: usize,
    parent: Option<usize>,
    row: &impl Fn(Option<&Subagent>, Option<&str>) -> (Row, i64),
) {
    let entry = &mut entries[at];
    let shown = entry.thread.is_some_and(|thread| visited.contains(thread));
    if entry.placed || shown {
        return;
    }
    entry.placed = true;
    visited.extend(entry.thread);
    let (mut described, time) = row(entry.agent, entry.thread);
    described.key = entry.key.clone();
    nodes.push(node(described, time, parent, entry.launcher));
}

/// The rows in the order they are shown, each parent before its children.
fn flatten(mut nodes: Vec<Node>) -> Vec<Row> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut roots = Vec::new();
    // A parent comes before its children in `nodes`.
    for at in (0..nodes.len()).rev() {
        match nodes[at].parent {
            Some(parent) => {
                children[parent].push(at);
                nodes[parent].live |= nodes[at].live;
            }
            None => roots.push(at),
        }
    }
    let order = |list: &mut Vec<usize>, nodes: &[Node]| {
        list.sort_by(|&a, &b| {
            let (a, b) = (&nodes[a], &nodes[b]);
            let live = b.live.cmp(&a.live);
            live.then(b.time.cmp(&a.time))
                .then_with(|| a.row.key.cmp(&b.row.key))
        });
    };
    order(&mut roots, &nodes);
    for list in &mut children {
        order(list, &nodes);
    }
    let mut rows: Vec<Option<Row>> = nodes.into_iter().map(|node| Some(node.row)).collect();
    let mut shown = Vec::with_capacity(rows.len());
    let mut stack: Vec<(usize, usize)> = roots.into_iter().rev().map(|at| (at, 0)).collect();
    while let Some((at, depth)) = stack.pop() {
        stack.extend(children[at].iter().rev().map(|&child| (child, depth + 1)));
        if let Some(mut row) = rows[at].take() {
            row.depth = depth;
            row.children = children[at].len();
            shown.push(row);
        }
    }
    shown
}

/// The row of a subagent, from its record, its thread, or both; and when it last did something.
fn describe(
    detail: Option<&Detail>,
    agent: Option<&Subagent>,
    thread: Option<&str>,
    shell: Option<&Thread>,
    host_branch: Option<&str>,
) -> (Row, i64) {
    let mut standing = standing(agent, shell);
    let workflow_value = agent.and_then(|agent| agent.workflow.as_ref());
    if let Some(status) = workflow_value.and_then(|w| w["status"].as_str()) {
        standing.status = normalized(status);
    }
    let time = [
        standing.started_at.as_deref(),
        standing.completed_at.as_deref(),
        agent.map(|agent| agent.updated_at.as_str()),
        shell.map(|shell| shell.updated_at.as_str()),
        shell.map(|shell| shell.created_at.as_str()),
    ]
    .into_iter()
    .map(millis)
    .max()
    .unwrap_or_default();
    standing.updated_at = shell
        .map(|shell| shell.updated_at.clone())
        .or(standing.completed_at.clone())
        .or(standing.updated_at);

    let named = |title: Option<&str>| {
        let title = title.map(str::trim).filter(|title| !title.is_empty());
        title.map(crate::model::subagent_display_title)
    };
    let title = named(workflow_value.and_then(|w| w["name"].as_str()))
        .or_else(|| named(shell.map(|shell| shell.title.as_str())))
        .or_else(|| named(agent.and_then(|agent| agent.title.as_deref())))
        .or_else(|| named(agent.map(|agent| prompt_title(&agent.prompt)).as_deref()))
        .unwrap_or_else(|| "Subagent".into());

    // The app's own subagent runs what its thread says; a provider's, what its record says.
    let own = agent.is_none_or(|agent| agent.origin == "app_owned");
    let selection = shell.map(|shell| &shell.model_selection);
    let selection = selection.filter(|s| own && !s.model.is_empty());
    let recorded = agent.and_then(|agent| agent.model.as_deref());
    let recorded = recorded.filter(|_| selection.is_none());
    let fallback = shell.map(|shell| shell.provider_instance_id.clone());
    let instance = agent.map(|agent| agent.provider_instance_id.clone());
    let instance = instance.or(fallback).unwrap_or_default();
    let chosen = selection.or_else(|| agent.and_then(|agent| agent.model_selection.as_ref()));
    let runs = running_on(&instance, recorded, chosen);
    let stop = stop_target(detail, agent, shell, &standing);
    let row = Row {
        key: format!("thread:{}", thread.unwrap_or_default()),
        depth: 0,
        thread_id: thread.map(str::to_owned),
        title,
        parked: agent.is_some_and(|agent| agent.parked == Some(true)),
        attention: shell
            .and_then(activity_of)
            .filter(|activity| *activity != Activity::Running),
        children: 0,
        stop,
        instance: runs.instance_id,
        model: Some(runs.model).filter(|model| !model.is_empty()),
        options: runs.options,
        driver: agent.map(|agent| agent.driver.clone()).unwrap_or_default(),
        branch: shell
            .and_then(|shell| shell.branch.clone())
            .filter(|branch| Some(branch.as_str()) != host_branch),
        preview: preview(agent, &standing, shell),
        remote: agent
            .filter(|agent| agent.child_thread_id.is_none() && agent.remote_child.is_some())
            .map(|agent| agent.remote_label().unwrap_or("another machine").to_owned()),
        workflow: workflow_value.map(|value| Workflow::read(value, standing.status)),
        standing,
    };
    (row, time)
}

#[cfg(test)]
#[path = "overview_tests.rs"]
mod tests;
