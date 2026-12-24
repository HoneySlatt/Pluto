//! A worktree's setup (`packages/contracts/src/worktreeSetup.ts`,
//! `client-runtime/src/worktreeSetup.ts`, `MessagesTimeline.logic.ts`'s
//! setup row): the snapshot `subscribeWorktreeSetup` streams, when the
//! timeline shows it, and where its card goes; and the message that waited
//! for the worktree, sent again without it in a new thread ("Work locally").

use serde::Deserialize;
use serde_json::{Value, json};

use crate::commands::launch_input;
use crate::model::{Detail, Run, Thread};
use crate::timeline::Row;

/// `WorktreeSetupSnapshot`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WorktreeSetup {
    pub thread_id: String,
    /// `running`, `done`, `failed` or `cancelled`.
    pub phase: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub worktree_path: Option<String>,
    pub setup_script: Option<SetupScript>,
    pub stages: Vec<Stage>,
    pub error: Option<String>,
    pub sequence: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SetupScript {
    pub name: String,
    pub command: String,
    pub terminal_id: Option<String>,
}

/// `WorktreeSetupStage`: `id` is `fetch`, `checkout`, `submodules`,
/// `setup-script` or `agent`; `status` `pending`, `running`, `done`,
/// `skipped`, `warning` or `failed`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Stage {
    pub id: String,
    pub status: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub percent: Option<f64>,
    pub detail: Option<String>,
    pub tail: Vec<String>,
}

/// `worktreeSetupStageLabel`.
pub fn stage_label(id: &str) -> &'static str {
    match id {
        "fetch" => "Fetch base branch",
        "checkout" => "Check out files",
        "submodules" => "Init submodules",
        "setup-script" => "Run setup script",
        _ => "Start agent",
    }
}

impl WorktreeSetup {
    /// `worktreeSetupAgentStarted`.
    pub fn agent_started(&self) -> bool {
        self.stages
            .iter()
            .any(|s| s.id == "agent" && s.status == "done")
    }

    pub fn any_failed(&self) -> bool {
        self.stages.iter().any(|s| s.status == "failed")
    }
}

/// `resolveVisibleWorktreeSetup`: a running setup always shows; after a
/// follow-up message nothing does; a failed or cancelled one stays; a clean
/// finish goes once the turn is live, unless a stage failed.
pub fn visible(setup: &WorktreeSetup, turn_started: bool, follow_up_sent: bool) -> bool {
    if setup.phase == "running" {
        return true;
    }
    if follow_up_sent {
        return false;
    }
    if setup.phase != "done" || !turn_started {
        return true;
    }
    setup.any_failed()
}

/// The setup row's place: under the working row while it owns that slot
/// (inserting one after the first user message if needed), else after the
/// first user message, with no thinking row under it. A running setup
/// handed off to a live turn gets no row; the working row speaks for it.
pub fn insert_row(rows: &mut Vec<Row>, setup: &WorktreeSetup, run_started: bool) {
    let handed_off = setup.agent_started() && run_started;
    let owns_working = !handed_off && matches!(setup.phase.as_str(), "running" | "done");
    if handed_off && setup.phase == "running" {
        return;
    }
    let row = Row::WorktreeSetup {
        snapshot: Box::new(setup.clone()),
        embedded: handed_off,
    };
    // A setup that owns the working slot shows no activity row of its own.
    if owns_working {
        rows.retain(|r| !matches!(r, Row::Thinking { .. }));
    }
    let working = owns_working
        .then(|| rows.iter().position(|r| matches!(r, Row::Working { .. })))
        .flatten();
    if let Some(index) = working {
        rows.insert(index + 1, row);
        return;
    }
    let at = rows
        .iter()
        .position(|r| matches!(r, Row::User(_)))
        .map_or(rows.len(), |i| i + 1);
    if owns_working {
        rows.insert(
            at,
            Row::Working {
                started_at: Some(setup.started_at.clone()),
            },
        );
        rows.insert(at + 1, row);
    } else {
        rows.insert(at, row);
    }
}

/// A message that never reached its agent, for want of its worktree.
pub struct Unsent<'a> {
    pub run: &'a Run,
    message: &'a Value,
}

/// The user's message that the failed or cancelled setup of `detail`'s thread
/// left behind. None while the setup may still end well, and for what an agent
/// or an automation sent: it is theirs to send again.
pub fn unsent(detail: &Detail) -> Option<Unsent<'_>> {
    let runs = detail.runs.iter();
    let run = runs
        .filter(|run| {
            let asked = run.workspace_preparation.as_ref();
            asked.is_some_and(|asked| asked["type"] == "worktree")
        })
        .max_by_key(|run| run.ordinal)?;
    let stopped = matches!(run.status.as_str(), "failed" | "interrupted" | "cancelled");
    if !stopped || run.started_at.is_some() {
        return None;
    }
    let mut messages = detail.messages.iter();
    let message = messages.find(|message| message["id"] == run.user_message_id.as_str())?;
    let mine = message["createdBy"].as_str().is_none_or(|by| by == "user");
    (mine && message["text"].is_string()).then_some(Unsent { run, message })
}

/// The thread where the message of `run` goes on without its worktree. Its id says it: the list of
/// threads then tells that it went, whoever sent it and whenever.
pub fn local_thread(run: &str) -> String {
    format!("local:{run}")
}

impl Unsent<'_> {
    /// `orchestration.launchThread`'s input, for `local_thread`: the same text, files, context,
    /// model and modes as in `thread`, in the folder of the same project.
    ///
    /// A new thread, because the server holds whatever is sent to one whose worktree is missing
    /// until its setup is tried again. The files go by the ids that they have in `thread`, which
    /// the server takes as they are, and deletes with either thread: whoever sends this has them
    /// copied first ([`crate::commands::rename_attachment`]).
    ///
    /// The server applies a command once, and gives a thread's id once. It refuses a command that
    /// it refused before: `attempt` counts its refusals.
    ///
    /// A run that has a worktree to prepare started its thread, so it carries out no plan of
    /// another one, which a launch has no place for.
    pub fn launch(&self, thread: &Thread, attempt: u32) -> Value {
        let text = self.message["text"].as_str().unwrap_or_default();
        let chosen = &self.run.model_selection;
        let mut model = json!({"instanceId": chosen.instance_id, "model": chosen.model});
        if let Some(options) = &chosen.options {
            model["options"] = options.clone();
        }
        let mut input = launch_input(
            &local_thread(&self.run.id),
            &thread.project_id,
            &thread.title,
            text,
            &model,
            &thread.runtime_mode,
            &thread.interaction_mode,
        );
        input["commandId"] = json!(format!("work-locally:{}:{attempt}", self.run.id));
        // It has its title already.
        input["generateTitle"] = json!(false);
        let first = &mut input["initialMessage"];
        first["messageId"] = json!(format!("message:work-locally:{}", self.run.id));
        for field in ["attachments", "context"] {
            if let Some(sent) = self.message.get(field).filter(|sent| !sent.is_null()) {
                first[field] = sent.clone();
            }
        }
        input
    }

    /// What there is to say of the setup once the server has forgotten it.
    pub fn setup(&self) -> WorktreeSetup {
        let failed = self.run.status == "failed";
        WorktreeSetup {
            thread_id: self.run.thread_id.clone(),
            phase: if failed { "failed" } else { "cancelled" }.into(),
            ..WorktreeSetup::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopped(status: &str) -> Value {
        json!({"thread": {"id": "t"}, "runs": [{"id": "r", "threadId": "t", "ordinal": 1,
            "userMessageId": "m", "status": status, "startedAt": null,
            "modelSelection": {"instanceId": "claude", "model": "opus",
                "options": [{"id": "effort", "value": "high"}]},
            "workspacePreparation": {"type": "worktree", "baseRef": "main"}}],
            "messages": [{"id": "m", "role": "user", "createdBy": "user", "text": "Fix\n it",
                "attachments": [{"type": "image", "id": "t-1", "future": 1}],
                "context": {"version": 1, "records": [{"kind": "terminal"}]}}]})
    }

    fn detail(value: Value) -> Detail {
        serde_json::from_value(value).expect("a thread")
    }

    /// The thread as its setup left it, with the worktree that it made.
    fn thread() -> Thread {
        let raw = json!({"id": "t", "projectId": "p", "title": "T", "createdAt": "",
            "updatedAt": "", "status": "error", "branch": "t3/fix", "worktreePath": "/w/t",
            "modelSelection": {"instanceId": "codex", "model": "gpt"},
            "runtimeMode": "approval-required", "interactionMode": "plan",
            "lineage": {"rootThreadId": "t"}});
        Thread::from_shell(&raw).expect("a thread")
    }

    #[test]
    fn a_message_goes_as_it_was_to_a_thread_without_a_worktree() {
        let detail = detail(stopped("failed"));
        let left = unsent(&detail).expect("the message is left");
        let first = left.launch(&thread(), 0);
        assert_eq!(
            first,
            json!({"commandId": "work-locally:r:0", "creationSource": "web",
                "threadId": "local:r", "projectId": "p", "title": "T", "generateTitle": false,
                "modelSelection": {"instanceId": "claude", "model": "opus",
                    "options": [{"id": "effort", "value": "high"}]},
                "runtimeMode": "approval-required", "interactionMode": "plan",
                "workspaceStrategy": {"type": "root"},
                "initialMessage": {"messageId": "message:work-locally:r", "text": "Fix\n it",
                    "attachments": [{"type": "image", "id": "t-1", "future": 1}],
                    "context": {"version": 1, "records": [{"kind": "terminal"}]}}})
        );
        assert_eq!(left.launch(&thread(), 0), first, "twice the same is once");
        // A command refused is refused for good; the thread is the same one.
        let mut again = left.launch(&thread(), 1);
        assert_eq!(again["commandId"], "work-locally:r:1");
        again["commandId"] = first["commandId"].clone();
        assert_eq!(again, first);
        let mut plain = stopped("failed");
        plain["runs"][0]["modelSelection"] = json!({"instanceId": "codex", "model": "gpt"});
        plain["messages"][0]["context"] = json!(null);
        plain["messages"][0]["attachments"] = json!(null);
        let plain = self::detail(plain);
        let plain = unsent(&plain).expect("the message is left");
        let plain = plain.launch(&thread(), 0);
        let chosen = json!({"instanceId": "codex", "model": "gpt"});
        assert_eq!(plain["modelSelection"], chosen, "the server takes no null");
        assert_eq!(plain["initialMessage"]["attachments"], json!([]));
        assert!(plain["initialMessage"].get("context").is_none());
    }

    #[test]
    fn a_forgotten_setup_ended_as_its_run_did() {
        for (status, phase) in [
            ("failed", "failed"),
            ("cancelled", "cancelled"),
            ("interrupted", "cancelled"),
        ] {
            let detail = detail(stopped(status));
            let setup = unsent(&detail).expect("the message is left").setup();
            assert_eq!((&*setup.thread_id, &*setup.phase), ("t", phase));
        }
    }

    #[test]
    fn only_a_message_left_behind_goes_again() {
        let left = |value: Value| unsent(&detail(value)).is_some();
        for (status, expected) in [
            ("failed", true),
            ("cancelled", true),
            ("interrupted", true),
            ("preparing", false),
            ("running", false),
            ("completed", false),
        ] {
            assert_eq!(left(stopped(status)), expected, "{status}");
        }
        let change = |path: &str, value: Value| {
            let mut changed = stopped("failed");
            *changed.pointer_mut(path).expect(path) = value;
            changed
        };
        // Its agent worked before it failed.
        assert!(!left(change(
            "/runs/0/startedAt",
            json!("2026-10-29T10:00:00Z")
        )));
        assert!(!left(change("/runs/0/workspacePreparation", json!(null))));
        let root = json!({"type": "root"});
        assert!(!left(change("/runs/0/workspacePreparation", root)));
        assert!(!left(change("/messages/0/createdBy", json!("agent"))));
        assert!(!left(change("/messages/0/id", json!("other"))));
        assert!(!left(change("/messages/0/text", json!(null))));
        assert!(!left(json!({"thread": {"id": "t"}})));
        // A message queued behind it waits still; the setup that is tried again may end well.
        let mut queued = stopped("failed");
        let mut behind = queued["runs"][0].clone();
        behind["ordinal"] = json!(2);
        behind["status"] = json!("queued");
        behind["workspacePreparation"] = json!(null);
        queued["runs"].as_array_mut().expect("runs").push(behind);
        assert!(left(queued.clone()));
        queued["runs"][0]["status"] = json!("preparing");
        assert!(!left(queued));
    }

    fn setup(phase: &str, stages: &[(&str, &str)]) -> WorktreeSetup {
        WorktreeSetup {
            phase: phase.into(),
            started_at: "2026-10-29T10:00:00.000Z".into(),
            stages: stages
                .iter()
                .map(|(id, status)| Stage {
                    id: (*id).into(),
                    status: (*status).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn shows_like_the_first_turn_wants() {
        assert!(visible(&setup("running", &[]), true, true));
        assert!(!visible(&setup("failed", &[]), false, true));
        assert!(visible(&setup("cancelled", &[]), true, false));
        assert!(visible(&setup("done", &[]), false, false));
        assert!(!visible(&setup("done", &[("agent", "done")]), true, false));
        assert!(visible(
            &setup("done", &[("setup-script", "failed")]),
            true,
            false
        ));
    }

    #[test]
    fn the_card_follows_the_working_row() {
        let user = Row::User(Default::default());
        let mut rows = vec![user.clone()];
        insert_row(&mut rows, &setup("running", &[]), false);
        assert!(matches!(rows[1], Row::Working { .. }));
        assert!(matches!(
            rows[2],
            Row::WorktreeSetup {
                embedded: false,
                ..
            }
        ));
        // Handed off while the script still runs: the working row speaks.
        let mut rows = vec![user.clone()];
        insert_row(&mut rows, &setup("running", &[("agent", "done")]), true);
        assert_eq!(rows.len(), 1);
        let mut rows = vec![user];
        insert_row(&mut rows, &setup("failed", &[]), false);
        assert!(matches!(rows[1], Row::WorktreeSetup { .. }));
    }
}
