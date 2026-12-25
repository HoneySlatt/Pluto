//! "Edit from here", from the question to the end of the rewind: what it can restore is said before
//! the press, and the prompt is back only once the thread is rewound (`waitForRevertedMessage`).

use std::time::{Duration, Instant};

use super::side_by_side::{content, list, unlist};
use super::*;
use crate::ui::composer::{TurnSend, message_dispatch};
use crate::ui::rewind::Rewind;

const KEEP: &str = "Revert and keep changes";
const REPOSITORIES: &str = "Revert repositories too";
const FOLDER: &str = "/work/tasks/shop";

/// Asks for a rewind in the worktree thread `a`, between its two turns. The first left the
/// checkpoint `status` in the thread's folder; the second changed the repositories `web`, whose
/// state before was recorded, and `api`, whose state was not.
fn ask_in_a_task_folder(desk: &mut Desk, status: &str) {
    let mut thread = row("a");
    thread["worktreePath"] = json!(FOLDER);
    list(desk, thread);
    let mut turns = two_turns("a");
    turns["checkpoints"][1]["status"] = json!(status);
    (turns["attempts"], turns["providerTurns"]) = (json!([null, null]), json!([null, null]));
    for (name, turns_recorded) in [("web", vec![1, 2]), ("api", vec![2])] {
        let scopes = turns["checkpointScopes"].as_array_mut().expect("scopes");
        scopes.push(
            json!({"id": name, "cwd": format!("{FOLDER}/{name}"), "label": name,
            "repositoryPath": format!("/work/{name}")}),
        );
        for turn in turns_recorded {
            let checkpoints = turns["checkpoints"].as_array_mut().expect("checkpoints");
            // The state before a turn is recorded without a run.
            let run = (turn == 2).then_some("r2");
            checkpoints.push(
                json!({"id": format!("{name}{turn}"), "scopeId": name, "runId": run,
                "ordinalWithinScope": turn, "status": "ready",
                "files": if turn == 2 { json!([{"path": "a.rs"}, {"path": "b.rs"}]) }
                    else { json!([]) }}),
            );
        }
    }
    // What the agent remembers can go back without a snapshot of the files.
    turns["thread"] = json!({"id": "a", "activeProviderThreadId": "live",
        "modelSelection": {"instanceId": "codex", "model": "gpt"}});
    turns["providerThreads"] = json!([{"id": "live", "providerSessionId": "session",
        "providerInstanceId": "codex", "firstRunOrdinal": 1}]);
    for turn in 0..2 {
        let (run, attempt) = (format!("r{}", turn + 1), format!("try{turn}"));
        turns["runs"][turn]["activeAttemptId"] = json!(attempt);
        turns["runs"][turn]["providerThreadId"] = json!("live");
        turns["attempts"][turn] = json!({"id": attempt, "runId": run});
        turns["providerTurns"][turn] = json!({"id": format!("turn{turn}"),
            "providerThreadId": "live", "runAttemptId": attempt, "ordinal": turn + 1});
    }
    desk.open("a", turns);
    desk.sent();
    desk.app().request_rewind(&second_message("a"));
    desk.steps(2);
}

/// The key of the question whether the thread is in a task folder, asked once.
fn asked_folder(desk: &mut Desk) -> String {
    let mut asked = desk.requests();
    asked.retain(|(_, method, _)| *method == "workspace.taskFolder");
    let [(key, _, payload)] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*payload, json!({"worktreePath": FOLDER}));
    key.clone()
}

fn is_task_folder(desk: &mut Desk, key: String) {
    let folder = json!({"taskFolder": {"projectIsWorktree": false}});
    desk.receive(Event::Data(Route::Rpc(key), folder));
}

fn refuse(desk: &mut Desk, key: String, why: &str) {
    desk.receive(Event::Failed(Route::Rpc(key), why.into()));
}

/// The dialog's text.
fn said(desk: &Desk) -> String {
    let texts = desk.texts().into_iter().map(|(text, _)| text);
    texts
        .filter(|text| text.starts_with("Rewind chat to before"))
        .collect()
}

#[test]
fn a_task_folders_repositories_are_named_before_they_go_back() {
    let mut desk = Desk::new();
    ask_in_a_task_folder(&mut desk, "missing");
    let key = asked_folder(&mut desk);
    assert!(said(&desk).ends_with("Looking for the repositories that would go back…"));
    // Nothing is restored before it is known what.
    desk.click("Revert files too");
    assert!(desk.commands_of("checkpoint.rollback").is_empty());
    is_task_folder(&mut desk, key);
    let said = said(&desk);
    assert!(
        said.contains("“Revert repositories too” also undoes your own edits in this thread’s"),
        "{said}"
    );
    assert!(
        said.ends_with(
            "With it, these repositories go back:\nweb · 2 files changed by these turns\n\n\
             These keep their changes, for nothing was recorded before these turns:\n\
             api · 2 files changed by these turns"
        ),
        "{said}"
    );
    desk.click(REPOSITORIES);
    let sent = desk.commands_of("checkpoint.rollback");
    let id = sent[0]["commandId"].clone();
    assert_eq!(
        sent,
        [
            json!({"type": "checkpoint.rollback", "commandId": id, "threadId": "a",
            "scopeId": "s", "checkpointId": "c1", "restoreFiles": true})
        ]
    );
    assert!(!desk.shows("Edit from here?"));
}

#[test]
fn a_rewind_that_keeps_the_changes_says_so() {
    let mut desk = Desk::new();
    ask_in_a_task_folder(&mut desk, "ready");
    // It needs no answer about the folder.
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    assert_eq!(sent[0]["restoreFiles"], json!(false));
}

/// No question where no repository was changed: an older server is not asked either.
#[test]
fn a_thread_without_repositories_asks_nothing() {
    let mut desk = Desk::new();
    let mut thread = row("a");
    thread["worktreePath"] = json!(FOLDER);
    list(&mut desk, thread);
    desk.sent();
    desk.ask_rewind("a");
    let asked = desk.requests();
    let folder = |(_, method, _): &(_, &str, _)| *method == "workspace.taskFolder";
    assert!(!asked.iter().any(folder), "{asked:?}");
    desk.click("Revert files too");
    let sent = desk.commands_of("checkpoint.rollback");
    assert_eq!(sent[0]["restoreFiles"], json!(true));
}

/// The server refuses, or goes: the conversation can still go back.
#[test]
fn an_unknown_folder_restores_nothing_and_says_why() {
    for dropped in [false, true] {
        let mut desk = Desk::new();
        ask_in_a_task_folder(&mut desk, "ready");
        let key = asked_folder(&mut desk);
        let why = if dropped {
            desk.drop_connection();
            "The connection dropped."
        } else {
            refuse(&mut desk, key, "Unknown method.");
            "Unknown method."
        };
        let said = said(&desk);
        let wanted = format!("Could not tell which repositories would go back: {why}");
        assert!(said.ends_with(&wanted), "{said}");
        desk.click("Revert files too");
        assert!(desk.commands_of("checkpoint.rollback").is_empty());
        assert!(desk.shows("Edit from here?"));
    }
}

/// The answer to a dialog closed since says nothing of the next one's thread.
#[test]
fn a_late_answer_about_the_folder_changes_no_other_dialog() {
    let mut desk = Desk::new();
    ask_in_a_task_folder(&mut desk, "missing");
    let first = asked_folder(&mut desk);
    desk.key(egui::Key::Escape, NONE);
    assert!(!desk.shows("Edit from here?"));
    desk.app().request_rewind(&second_message("a"));
    desk.steps(2);
    let second = asked_folder(&mut desk);
    is_task_folder(&mut desk, first);
    assert!(said(&desk).contains("Looking for"));
    is_task_folder(&mut desk, second);
    assert!(desk.shows(REPOSITORIES));
}

/// The keyboard is in the dialog, on what changes nothing, and reaches the rest of it.
#[test]
fn the_dialog_opens_on_cancel() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.key(egui::Key::Enter, NONE);
    assert!(!desk.shows("Edit from here?"));
    assert!(desk.commands_of("checkpoint.rollback").is_empty());
    desk.ask_rewind("a");
    // The files stay in the project's own folder: Tab goes past what cannot be pressed.
    desk.key(egui::Key::Tab, NONE);
    desk.key(egui::Key::Enter, NONE);
    let sent = desk.commands_of("checkpoint.rollback");
    assert_eq!(sent[0]["restoreFiles"], json!(false));
}

/// Every button and the whole question are in the window, even one as narrow as a phone.
#[test]
fn the_dialog_is_whole_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let mut desk = Desk::new();
        let size = egui::vec2(width, 800.0);
        desk.harness.set_size(size);
        ask_in_a_task_folder(&mut desk, "missing");
        let key = asked_folder(&mut desk);
        desk.picture("rewind-looking");
        is_task_folder(&mut desk, key);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let texts = desk.texts();
        for label in ["Edit from here?", "Cancel", REPOSITORIES, KEEP] {
            let found = texts.iter().rev().find(|(text, _)| text == label);
            let (_, rect) = found.unwrap_or_else(|| panic!("{label}: {texts:?}"));
            assert!(window.shrink(16.0).contains_rect(*rect), "{label} {rect:?}");
        }
        desk.picture("rewind-repositories");
        desk.key(egui::Key::Escape, NONE);
        desk.ask_rewind("b");
        desk.picture("rewind-kept");
    }
}

/// Another client rewound the thread while the dialog was open.
#[test]
fn a_thread_that_changed_meanwhile_is_not_rewound() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.roll_back_last_turn("a");
    desk.click(KEEP);
    assert!(desk.commands_of("checkpoint.rollback").is_empty());
    assert!(desk.shows("The thread has changed. Select a message to rewind again."));
    assert!(!desk.app().rewinding());
}

/// What is typed while the thread is rewound is not sent to it, and stands before the prompt.
#[test]
fn a_text_typed_meanwhile_stays_and_waits() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    desk.send("typed meanwhile");
    // Nor is another thread opened, as once a message is sent.
    let and_new_thread = egui::Modifiers::CTRL | egui::Modifiers::ALT | egui::Modifiers::COMMAND;
    for modifiers in [NONE, and_new_thread] {
        desk.key(egui::Key::Enter, modifiers);
        assert!(desk.commands_of("message.dispatch").is_empty());
        assert_eq!(desk.app().selected.as_deref(), Some("a"));
        assert_eq!(desk.app().composer, "typed meanwhile");
    }
    assert_eq!(told_to_wait(&mut desk), 1);
    desk.roll_back_last_turn("a");
    assert_eq!(desk.app().composer, "typed meanwhile\n\nprompt of a");
    desk.click_composer();
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.commands_of("message.dispatch").len(), 1);
}

/// What is typed once the prompt is back goes on from its end, wherever the keyboard was meanwhile.
#[test]
fn the_prompt_is_back_with_the_caret_after_it() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    desk.click_composer();
    desk.roll_back_last_turn("a");
    desk.harness
        .event(egui::Event::Text(", typed after".into()));
    desk.steps(2);
    assert_eq!(desk.app().composer, "prompt of a, typed after");
}

const MAY_GO_ON: &str = "may still be rewinding: check it before sending anything.";
const WAITS: &str = "Rewinding conversation. Send this once it is done.";

/// The server takes the rewind of the open thread `a`, which does not say yet that it is over.
fn rewind_goes_on(desk: &mut Desk) {
    desk.app().request_rewind(&second_message("a"));
    desk.steps(2);
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    assert!(desk.app().rewinding());
    desk.sent();
}

/// The times the user is told that `WAITS`, which are forgotten.
fn told_to_wait(desk: &mut Desk) -> usize {
    let told = desk
        .texts()
        .iter()
        .filter(|(text, _)| text == WAITS)
        .count();
    desk.app().toasts = Default::default();
    desk.steps(2);
    told
}

/// A plan that waits for the user takes the Enter key: it is neither built nor changed in a
/// conversation that is being cut, and the words about it stay.
#[test]
fn a_plan_is_not_followed_up_meanwhile() {
    let mut desk = Desk::new();
    let mut thread = row("a");
    (thread["interactionMode"], thread["latestRunId"]) = (json!("plan"), json!("r2"));
    thread["status"] = json!("completed");
    list(&mut desk, thread);
    let mut turns = two_turns("a");
    turns["plans"] = json!([{"id": "plan", "runId": "r2", "nodeId": "n", "status": "active",
        "kind": "proposed_plan", "steps": [], "markdown": "# The parser"}]);
    desk.open("a", turns);
    desk.app().client_settings["planModeEnabled"] = json!(true);
    rewind_goes_on(&mut desk);
    assert!(desk.shows("Plan ready"), "{:?}", desk.texts());
    for words in ["", "shorter"] {
        desk.send(words);
        assert_eq!(desk.commands(), Vec::<Value>::new(), "{words:?}");
        assert_eq!(told_to_wait(&mut desk), 1, "{words:?}");
        assert_eq!(desk.app().composer, words);
    }
}

/// What starts a turn without the composer waits as well.
#[test]
fn nothing_else_starts_a_turn_meanwhile() {
    let last_run = |fields: Value| {
        let mut turns = two_turns("a");
        for (key, value) in fields.as_object().expect("fields") {
            turns["runs"][1][key] = value.clone();
        }
        turns
    };
    let stopped = last_run(json!({"status": "interrupted"}));
    let mut held = last_run(json!({}));
    let waits = json!({"id": "r3", "threadId": "a", "ordinal": 3, "status": "queued",
        "userMessageId": "m3", "requestedAt": AT, "queuePosition": 1, "queueHeld": true});
    held["runs"].as_array_mut().expect("runs").push(waits);
    let mut unprepared = last_run(json!({"status": "failed",
        "workspacePreparation": {"status": "failed"}}));
    unprepared["visibleTurnItems"] = json!([{"position": 0, "visibility": "local",
        "sourceThreadId": "a", "sourceItemId": "e", "item": {"id": "e", "threadId": "a",
            "runId": "r2", "type": "error", "status": "failed", "startedAt": AT, "updatedAt": AT,
            "failure": {"code": "workspace_preparation_failed", "message": "No branch."}}}]);
    let compact: fn(&mut Desk) = |desk| {
        let model = json!({"instanceId": "codex", "model": "gpt"});
        desk.app().start_turn(TurnSend {
            thread_id: "a".into(),
            before: Vec::new(),
            message: message_dispatch("a", "/compact", &model, "auto"),
            launch: false,
            uploads: Vec::new(),
            redirect: None,
        });
    };
    let resume: fn(&mut Desk) = |desk| desk.app().resume_thread();
    let run_task: fn(&mut Desk) = |desk| {
        desk.app()
            .scheduled_task_action("nightly", "scheduledTasks.runNow", json!({}));
    };
    let retry: fn(&mut Desk) = |desk| desk.click("Retry");
    for (name, turns, start) in [
        ("a message of the client's own", &two_turns("a"), compact),
        ("the turn that stopped", &stopped, resume),
        ("the messages held back", &held, resume),
        ("a task of this thread", &two_turns("a"), run_task),
        ("a folder prepared again", &unprepared, retry),
    ] {
        for rewinds in [false, true] {
            let mut desk = Desk::new();
            desk.open("a", turns.clone());
            desk.app().watch_scheduled_tasks();
            let task = json!({"id": "nightly", "title": "Nightly", "threadId": "a",
                "modelSelection": {"instanceId": "codex", "model": "gpt"}});
            let tasks = json!({"tasks": [task]});
            desk.receive(Event::Data(Route::Rpc("scheduled-tasks".into()), tasks));
            if rewinds {
                rewind_goes_on(&mut desk);
            }
            desk.sent();
            start(&mut desk);
            desk.steps(2);
            let left = desk.sent();
            let left = left.iter().any(|action| {
                matches!(action, Action::Dispatch(_))
                    || matches!(action, Action::Request { method, .. } if method.ends_with("runNow"))
            });
            assert_eq!(left, !rewinds, "{name}");
            assert_eq!(told_to_wait(&mut desk), usize::from(rewinds), "{name}");
        }
    }
}

/// The prompt of a rewind belongs to its thread, wherever the user went meanwhile: the client
/// listens to that thread until it is over, and no longer.
#[test]
fn a_prompt_returns_to_its_thread_while_another_is_open() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.app().composer = "a's draft".into();
    desk.select("b");
    desk.app().composer = "b's draft".into();
    let listens = desk.subscriptions();
    assert!(listens.contains(&"follow a".to_owned()), "{listens:?}");
    content(&mut desk, "a", two_turns("a"));
    desk.answer(&sent[0], None);
    assert!(desk.app().rewind_on_its_way("a"));
    desk.roll_back_last_turn("a");
    assert_eq!(desk.app().composer, "b's draft");
    let listens = desk.subscriptions();
    assert_eq!(listens, ["unfollow a"]);
    desk.select("a");
    assert_eq!(desk.app().composer, "a's draft\n\nprompt of a");
    desk.select("b");
    assert_eq!(desk.app().composer, "b's draft");
}

/// The server gave up, once another thread is open: the message still stands in its thread, and
/// does not come back beside it.
#[test]
fn a_rewind_that_fails_leaves_the_message_where_it_is() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    desk.select("b");
    let mut thread = two_turns("a");
    thread["thread"] = json!({"id": "a", "rollbackFailure":
        {"requestId": sent[0]["commandId"], "message": "Nothing to rewind."}});
    content(&mut desk, "a", thread);
    assert!(desk.shows("Nothing to rewind."), "{:?}", desk.texts());
    assert!(desk.shows("In “Thread a”."), "{:?}", desk.texts());
    desk.select("a");
    assert!(!desk.app().rewinding());
    assert_eq!(desk.app().composer, "");
}

/// The repositories left as they were are said with their thread's name when another is open.
#[test]
fn what_was_not_restored_names_its_thread() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    desk.select("b");
    let mut thread = two_turns("a");
    thread["runs"][1]["status"] = json!("rolled_back");
    thread["thread"] = json!({"id": "a", "rollbackUnrestored":
        {"requestId": sent[0]["commandId"], "repositories": ["api"]}});
    content(&mut desk, "a", thread);
    assert!(desk.shows("Some repositories were not rewound"));
    assert!(desk.shows("Check the uncommitted changes there. In “Thread a”."));
}

/// The server took the rewind and says no more (`waitForRevertedMessage`'s two minutes).
#[test]
fn a_rewind_that_never_ends_gives_its_prompt_back() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    let Some(Rewind::Settling { since, .. }) = &mut desk.app().rewind else {
        panic!("the server took it");
    };
    let started = Instant::now().checked_sub(Duration::from_secs(119));
    *since = started.expect("the machine runs for longer");
    desk.steps(2);
    assert_eq!(desk.app().composer, "");
    let Some(Rewind::Settling { since, .. }) = &mut desk.app().rewind else {
        panic!("it still waits");
    };
    *since -= Duration::from_secs(1);
    desk.steps(2);
    assert_eq!(desk.app().composer, "prompt of a");
    assert!(desk.shows("Timed out waiting for the thread to rewind."));
    assert!(desk.shows(MAY_GO_ON), "{:?}", desk.texts());
    assert!(!desk.app().rewinding());
    // Over at last: the prompt is not given twice.
    desk.roll_back_last_turn("a");
    assert_eq!(desk.app().composer, "prompt of a");
}

/// The prompt that comes back before the thread said anything could be sent at once, into a
/// conversation still being cut: each notice says so, wherever the user is.
#[test]
fn a_prompt_back_too_early_warns_of_the_rewind() {
    let no_receipt: fn(&mut Desk, &Value) = |desk, sent| {
        desk.answer(sent, Some(crate::protocol::NO_RECEIPT));
    };
    let dropped: fn(&mut Desk, &Value) = |desk, _| desk.drop_connection();
    for (name, lose) in [("no receipt", no_receipt), ("dropped", dropped)] {
        for open in ["a", "b"] {
            let mut desk = Desk::new();
            desk.ask_rewind("a");
            desk.click(KEEP);
            let sent = desk.commands_of("checkpoint.rollback");
            desk.select(open);
            lose(&mut desk, &sent[0]);
            assert!(
                desk.shows(MAY_GO_ON),
                "{name}, {open} open: {:?}",
                desk.texts()
            );
            desk.select("a");
            assert_eq!(desk.app().composer, "prompt of a", "{name}, {open} open");
        }
    }
}

/// Its thread is deleted, or archived, by another client.
#[test]
fn a_thread_that_goes_meanwhile_leaves_the_prompt_in_a_draft() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    desk.select("b");
    unlist(&mut desk, "a");
    assert!(desk.shows("The thread left the list while it was being rewound."));
    assert!(desk.shows("Your text is back in a new draft of “Demo”, in the Code sidebar."));
    let rows = desk.app().draft_rows(None);
    let previews: Vec<_> = rows.iter().map(|row| row.preview.as_str()).collect();
    assert_eq!(previews, ["prompt of a"]);
}

/// The program closes before the thread is rewound: the prompt is in what it writes.
#[test]
fn a_prompt_survives_the_programs_end() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    eframe::App::on_exit(desk.app());
    let mut desk = desk.restart();
    desk.select("a");
    assert_eq!(desk.app().composer, "prompt of a");
}

/// Another server's threads were not rewound: neither the question nor the prompt goes to it.
#[test]
fn another_server_is_asked_for_no_rewind() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click(KEEP);
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], None);
    desk.app().forget_server();
    assert!(desk.app().rewind.is_none());
    desk.connect();
    desk.load();
    desk.open("a", json!({}));
    assert_eq!(desk.app().composer, "");
}
