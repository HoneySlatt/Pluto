//! `/clear`, `/fork`, `/usage-limits` and `/compact`, in a thread and in the side chat beside it:
//! when they are listed, what they send, and that `/clear` goes with one message of one thread,
//! whatever becomes of that message.

use egui_kittest::kittest::Queryable;

use super::super::side_by_side::{ask_in, command_waits_in, content, drop_and_come_back};
use super::mentions::typed;
use super::two_composers::{TURNS, of, press_in, shortcuts, text_of, two_with, write};
use super::*;

const NOTICE: &str = "Your next message starts a fresh session";

/// A question and its answer, `a run` that ended; and one that works, if `running`.
fn told(thread: &str, running: bool) -> Value {
    let item = |ordinal: u64, id: &str, kind: &str| {
        json!({"position": ordinal, "visibility": "local", "sourceThreadId": thread,
            "sourceItemId": id, "item": {"id": id, "threadId": thread, "runId": "r1", "type": kind,
                "ordinal": ordinal, "status": "completed", "startedAt": AT, "updatedAt": AT,
                "text": format!("{kind} of {thread}")}})
    };
    let run = |id: &str, ordinal: u64, status: &str| {
        json!({"id": id, "threadId": thread, "ordinal": ordinal, "status": status,
            "userMessageId": format!("m{ordinal}"), "requestedAt": AT, "startedAt": AT,
            "activeAttemptId": "t"})
    };
    let mut runs = vec![run("r1", 1, "completed")];
    if running {
        runs.push(run("r2", 2, "running"));
    }
    json!({"runs": runs,
        "visibleTurnItems": [item(1, "u1", "user_message"), item(2, "a1", "assistant_message")],
        "providerTurns": [{"id": "pt", "runAttemptId": "t", "status": "running"}],
        "providerSessions": [{"id": "ps", "status": "running", "capabilities": {"turns":
            {"supportsQueuedMessages": true, "supportsActiveSteering": true}}}]})
}

fn knows_fresh(desk: &mut Desk) {
    let environment = &mut desk.app().state.config["environment"];
    environment["capabilities"]["freshContext"] = json!(true);
}

/// The two threads after a turn, on a server that knows a fresh session.
pub(super) fn after_a_turn() -> Desk {
    let row = json!({"latestRunId": "r1", "status": "completed"});
    let mut desk = two_with(row, |thread| told(thread, false));
    knows_fresh(&mut desk);
    desk
}

/// The two threads in the middle of a turn.
fn during_a_turn() -> Desk {
    let row = json!({"latestRunId": "r2", "activeRunId": "r2", "status": "running"});
    let mut desk = two_with(row, |thread| told(thread, true));
    knows_fresh(&mut desk);
    desk
}

/// Writes `text` in the composer of `thread`, and presses Enter: the menu's when it is open.
pub(super) fn enter(desk: &mut Desk, thread: &str, text: &str) {
    press_in(desk, thread);
    write(desk, text);
    desk.key(egui::Key::Enter, NONE);
}

/// How many rows of the menu are `label`: the texts drawn are read, and the composer holds other
/// ones.
fn rows(desk: &Desk, label: &str) -> usize {
    let texts = desk.texts();
    texts.iter().filter(|(text, _)| text == label).count()
}

/// Whether the menu lists `command`, once all of it but its last letter is written.
fn lists(desk: &mut Desk, thread: &str, command: &str) -> bool {
    press_in(desk, thread);
    write(desk, &command[..command.len() - 1]);
    rows(desk, command) == 1
}

fn notices(desk: &Desk) -> usize {
    let texts = desk.texts();
    texts.iter().filter(|(text, _)| text == NOTICE).count()
}

/// Whether the thread's composer says that its next message starts a fresh session.
fn armed(desk: &mut Desk, thread: &str) -> bool {
    of(desk, thread, |app| app.fresh_session_notice().is_some())
}

/// The one message that left, and whether it starts a fresh session.
fn left(desk: &mut Desk) -> (Value, bool) {
    let sent = command(desk);
    assert_eq!(sent["type"], "message.dispatch", "{sent}");
    let fresh = sent.get("freshContext").cloned();
    assert!(
        fresh.is_none() || fresh == Some(json!(true)),
        "never a false one: {sent}"
    );
    (sent, fresh.is_some())
}

/// Picked in the menu or sent alone, `/clear` shows before anything leaves; the next message has
/// it, in its own thread, and the one after has not.
#[test]
fn the_next_message_alone_starts_a_fresh_session() {
    for (thread, other) in TURNS {
        for typed in ["/clear", " /CLEAR "] {
            let mut desk = after_a_turn();
            enter(&mut desk, thread, typed);
            assert_eq!(desk.commands(), [] as [Value; 0], "{typed:?} left");
            assert_eq!(text_of(&mut desk, thread).trim(), "");
            assert_eq!(notices(&desk), 1, "{typed:?}: {:?}", desk.texts());
            assert!(armed(&mut desk, thread) && !armed(&mut desk, other));

            enter(&mut desk, other, "aside");
            let (sent, fresh) = left(&mut desk);
            assert_eq!((&sent["threadId"], fresh), (&json!(other), false));

            enter(&mut desk, thread, "anew");
            let (sent, fresh) = left(&mut desk);
            assert_eq!(
                (&sent["threadId"], &sent["text"], fresh),
                (&json!(thread), &json!("anew"), true)
            );
            // Another before the first is received goes with it.
            assert_eq!(notices(&desk), 0);
            enter(&mut desk, thread, "and then");
            assert!(!left(&mut desk).1);
            desk.answer(&sent, None);
            assert!(!armed(&mut desk, thread));
            enter(&mut desk, thread, "last");
            assert!(!left(&mut desk).1);
        }
    }
}

/// "Keep the current session" takes it back, and the next `/clear` says so again.
#[test]
fn a_fresh_session_is_taken_back() {
    for (thread, _) in TURNS {
        let mut desk = after_a_turn();
        for _ in 0..2 {
            enter(&mut desk, thread, "/clear");
            assert_eq!(notices(&desk), 1);
            desk.harness
                .get_by_label("Keep the current session")
                .click();
            desk.steps(3);
            assert_eq!(notices(&desk), 0);
        }
        enter(&mut desk, thread, "as before");
        assert!(!left(&mut desk).1);
    }
}

/// Refused, the message comes back with its arm; lost with the connection first, it went again with
/// it.
#[test]
fn a_message_that_comes_back_is_still_fresh() {
    for (thread, other) in TURNS {
        for lost in [false, true] {
            let mut desk = after_a_turn();
            enter(&mut desk, thread, "/clear");
            enter(&mut desk, thread, "anew");
            let (sent, fresh) = left(&mut desk);
            assert!(fresh);
            if lost {
                drop_and_come_back(&mut desk);
                assert_eq!(left(&mut desk), (sent.clone(), true));
                assert!(!armed(&mut desk, thread));
                offer(&mut desk);
                knows_fresh(&mut desk);
                desk.steps(2);
                desk.sent();
            }
            desk.answer(&sent, Some("No."));
            assert_eq!(text_of(&mut desk, thread), "anew");
            assert!(armed(&mut desk, thread), "lost: {lost}");
            assert!(!armed(&mut desk, other));
            press_in(&mut desk, thread);
            desk.key(egui::Key::Enter, NONE);
            let (again, fresh) = left(&mut desk);
            assert!(fresh, "lost: {lost}");
            assert_eq!(again["text"], "anew");
        }
    }
}

/// The connection dropped before the receipt, but the server had the message: a second fresh
/// session would lose the first one's work.
#[test]
fn a_fresh_session_that_started_is_not_started_again() {
    for (thread, _) in TURNS {
        let mut desk = after_a_turn();
        enter(&mut desk, thread, "/clear");
        enter(&mut desk, thread, "anew");
        let (sent, _) = left(&mut desk);
        drop_and_come_back(&mut desk);
        assert_eq!(left(&mut desk).0, sent, "the server knows it by its id");
        offer(&mut desk);
        knows_fresh(&mut desk);
        let mut fields = told(thread, true);
        fields["runs"][1]["userMessageId"] = sent["messageId"].clone();
        content(&mut desk, thread, fields);
        desk.answer(&sent, None);
        desk.sent();
        assert!(!armed(&mut desk, thread));
        assert_eq!(text_of(&mut desk, thread), "");
        enter(&mut desk, thread, "and then");
        assert!(!left(&mut desk).1);
    }
}

/// A fresh session joins no turn: asked to steer, the message waits for its own (the server does
/// the same, `Orchestrator.ts`, `freshContext`).
#[test]
fn a_fresh_message_never_steers() {
    for (thread, other) in TURNS {
        let mut desk = during_a_turn();
        enter(&mut desk, thread, "/clear");
        let queued = (json!("queue_after_active"), Value::Null);
        let steers = (json!("start_immediately"), json!("steer"));
        for (each, joins) in [(thread, queued), (other, steers)] {
            press_in(&mut desk, each);
            write(&mut desk, "now");
            // Enter alone steers, with the settings as installed.
            desk.key(egui::Key::Enter, NONE);
            desk.steps(3);
            let (sent, fresh) = left(&mut desk);
            let how = (
                sent["dispatchMode"]["type"].clone(),
                sent["deliveryIntent"].clone(),
            );
            assert_eq!(how, joins, "{each}");
            assert_eq!(fresh, each == thread);
        }
    }
}

/// An arm is its thread's, on its server; and it is seen again with the thread.
#[test]
fn a_fresh_session_waits_with_its_thread() {
    let mut desk = after_a_turn();
    enter(&mut desk, "a", "/clear");
    desk.select("b");
    assert_eq!(notices(&desk), 0);
    enter_main(&mut desk, "elsewhere");
    assert!(!left(&mut desk).1);
    desk.open("a", told("a", false));
    desk.steps(2);
    assert_eq!(notices(&desk), 1);

    // The same thread id on another server is another thread.
    let server = std::mem::replace(&mut desk.app().connect.server, "http://127.0.0.1:2".into());
    desk.steps(2);
    assert_eq!(notices(&desk), 0);
    desk.app().connect.server = server;
    desk.steps(2);
    assert_eq!(notices(&desk), 1);
}

fn enter_main(desk: &mut Desk, text: &str) {
    desk.click_composer();
    write(desk, text);
    desk.key(egui::Key::Enter, NONE);
}

/// `/clear` is there with a server that knows it, a thread that has messages, and nothing else to
/// answer; elsewhere the word is a message like another.
#[test]
fn clear_is_listed_where_it_can_run() {
    type Change = (&'static str, bool, fn(&mut Desk, &str));
    let changes: [Change; 5] = [
        ("after a turn", true, |_, _| {}),
        ("an older server", false, |desk, _| {
            desk.app().state.config["environment"]["capabilities"]["freshContext"] = Value::Null;
        }),
        ("no message", false, |desk, thread| {
            if thread == "a" {
                desk.open("a", json!({}));
            } else {
                content(desk, thread, json!({}));
            }
        }),
        ("a command to allow", false, |desk, thread| {
            command_waits_in(desk, thread);
        }),
        ("a question", false, |desk, thread| {
            ask_in(desk, thread, &name());
        }),
    ];
    for (thread, _) in TURNS {
        for (what, wanted, change) in changes {
            let mut desk = after_a_turn();
            change(&mut desk, thread);
            desk.steps(2);
            let offered = of(&mut desk, thread, |app| app.fresh_session_offered());
            assert_eq!(offered, wanted, "{thread}: {what}");
        }
        let mut desk = after_a_turn();
        assert!(lists(&mut desk, thread, "/clear"));
        // Not in the middle of a sentence.
        of(&mut desk, thread, |app| app.composer = "then ".into());
        desk.steps(2);
        assert!(!lists(&mut desk, thread, "/clear"));

        let mut desk = after_a_turn();
        desk.app().state.config["environment"]["capabilities"]["freshContext"] = Value::Null;
        enter(&mut desk, thread, "/clear");
        let (sent, fresh) = left(&mut desk);
        assert_eq!((&sent["text"], fresh), (&json!("/clear"), false));
    }
}

/// The agent's own `/clear` gives its place to the client's, and has it back elsewhere.
#[test]
fn an_agents_command_of_the_same_name_is_not_listed_twice() {
    let mut desk = after_a_turn();
    let commands = json!([{"name": "clear", "description": "Its own"},
        {"name": "fork", "description": "Its own"}, {"name": "review", "description": "Its own"}]);
    desk.app().state.config["providers"][0]["slashCommands"] = commands;
    desk.steps(2);
    press_in(&mut desk, "a");
    write(&mut desk, "/");
    for label in ["/clear", "/fork", "/review"] {
        assert_eq!(rows(&desk, label), 1, "{label}: {:?}", desk.texts());
    }
    desk.app().state.config["environment"]["capabilities"]["freshContext"] = Value::Null;
    desk.steps(2);
    assert_eq!(rows(&desk, "/clear"), 1, "{:?}", desk.texts());
    assert!(desk.shows("Its own"));
}

/// A command is one at the start of a message, blanks aside: on a later line, the menu lists
/// neither the agent's, which would read it as words, nor those of the client that would leave the
/// words behind.
#[test]
fn a_command_is_listed_at_the_start_of_a_message() {
    for (thread, _) in TURNS {
        let mut desk = after_a_turn();
        let commands = json!([{"name": "review", "description": "Its own"}]);
        desk.app().state.config["providers"][0]["slashCommands"] = commands;
        desk.steps(2);
        for (text, listed) in [("\n/", 1), ("then\n/", 0)] {
            typed(&mut desk, thread, text);
            assert_eq!(rows(&desk, "/model"), 1, "the menu is open");
            for label in ["/review", "/clear"] {
                assert_eq!(rows(&desk, label), listed, "{label} in {text:?}");
            }
        }
    }
}

/// `/clear` picked beside a file leaves the file; sent with one, it is a message like another.
#[test]
fn a_file_beside_clear_is_kept() {
    for (thread, _) in TURNS {
        let with_a_file = || {
            let mut desk = after_a_turn();
            let incoming = of(&mut desk, thread, |app| app.incoming_images.clone());
            push(&incoming, "notes");
            desk.steps(2);
            let ended = ("id-notes".to_owned(), "up-notes".to_owned(), Ok(()));
            desk.app().file_uploads.lock().expect("ends").push(ended);
            desk.steps(2);
            press_in(&mut desk, thread);
            desk
        };
        let mut desk = with_a_file();
        write(&mut desk, "/clear");
        desk.sent();
        desk.key(egui::Key::Enter, NONE);
        assert!(armed(&mut desk, thread));
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert_eq!(of(&mut desk, thread, |app| app.composer_files.len()), 1);

        let mut desk = with_a_file();
        // The space closes the menu.
        write(&mut desk, "/clear ");
        desk.sent();
        desk.key(egui::Key::Enter, NONE);
        let (sent, fresh) = left(&mut desk);
        assert_eq!((&sent["text"], fresh), (&json!("/clear"), false));
        assert_eq!(sent["attachments"][0]["id"], "up-notes");
        assert!(!armed(&mut desk, thread));
    }
}

/// While a message that waits its turn is edited, the composer's words are that message's: no
/// command is listed.
#[test]
fn no_command_runs_in_the_edit_of_a_queued_message() {
    let row = json!({"latestRunId": "r2", "activeRunId": "r2", "status": "running"});
    for (thread, _) in TURNS {
        let mut desk = two_with(row.clone(), |thread| {
            let mut fields = told(thread, true);
            let queued = json!({"id": "r3", "threadId": thread, "ordinal": 3, "status": "queued",
                "userMessageId": "m3", "requestedAt": AT, "queuePosition": 1});
            fields["runs"].as_array_mut().expect("runs").push(queued);
            fields["messages"] = json!([{"id": "m3", "threadId": thread, "role": "user",
                "createdAt": AT, "updatedAt": AT, "text": "later", "attachments": []}]);
            fields
        });
        knows_fresh(&mut desk);
        let compact = json!([{"name": "compact", "description": "Summarize the conversation"}]);
        desk.app().state.config["providers"][0]["slashCommands"] = compact;
        shortcuts(&mut desk, &[("thread.editQueuedMessage", "e")]);
        desk.steps(2);
        let known = ["/clear", "/compact", "/fork"];
        let listed = |desk: &mut Desk| {
            of(desk, thread, |app| app.composer.clear());
            desk.steps(2);
            press_in(desk, thread);
            write(desk, "/");
            known.map(|command| rows(desk, command) == 1)
        };
        // A side chat has no fork.
        assert_eq!(listed(&mut desk), [true, true, thread == "a"], "{thread}");
        of(&mut desk, thread, |app| app.composer.clear());
        desk.steps(2);
        press_in(&mut desk, thread);
        desk.key(egui::Key::E, egui::Modifiers::ALT);
        assert_eq!(text_of(&mut desk, thread), "later");
        assert_eq!(listed(&mut desk), [false; 3], "{thread}");
    }
}

/// `/fork` opens a fork from the last answer, leaves what else is written to the thread, and is
/// not offered where nothing can be forked.
#[test]
fn a_thread_is_forked_from_its_last_answer() {
    let mut desk = after_a_turn();
    enter(&mut desk, "a", "/fork");
    let sent = command(&mut desk);
    let target = target(&sent);
    assert_eq!(sent["type"], "thread.fork");
    assert_eq!(
        (
            &sent["sourceThreadId"],
            &sent["sourcePoint"],
            &sent["title"]
        ),
        (
            &json!("a"),
            &json!({"type": "run", "runId": "r1"}),
            &json!("Thread a fork")
        )
    );
    assert_eq!(sent.get("sideChat"), None, "a thread of its own: {sent}");
    assert_eq!(desk.app().selected.as_deref(), Some(&*target));

    let mut desk = after_a_turn();
    assert!(lists(&mut desk, "a", "/fork"));
    // A side chat has no fork, beside its thread.
    assert!(!lists(&mut desk, "s", "/fork"));
    // Said, and nothing is lost, where it cannot run.
    let mut desk = after_a_turn();
    desk.open("a", json!({}));
    enter(&mut desk, "a", "/fork");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert!(desk.shows("Cannot fork from the last response."));
    assert_eq!(text_of(&mut desk, "a"), "/fork");
}

/// The timeline's rule, which `/fork` follows: an inherited answer is forked in the thread it was
/// given in, an agent forks only as it can, and a chat has versions instead.
#[test]
fn a_fork_starts_where_the_answer_was_given() {
    let mut fields = told("a", false);
    fields["visibleTurnItems"][1]["sourceThreadId"] = json!("parent");
    let mut desk = after_a_turn();
    desk.open("a", fields);
    enter(&mut desk, "a", "/fork");
    let sent = command(&mut desk);
    assert_eq!(sent["type"], "thread.fork");
    assert_eq!(sent["sourceThreadId"], "parent");

    let able = json!({"threads": {"canForkThread": true, "canForkFromTurn": true},
        "identity": {"nativeThreadIds": "strong"}});
    let without = |part: &str, key: &str, value: Value| {
        let mut unable = able.clone();
        unable[part][key] = value;
        unable
    };
    let hands_over = json!({"context": {"supportsFullThreadHandoff": true}});
    for (capabilities, can) in [
        (able.clone(), true),
        (without("threads", "canForkThread", json!(false)), false),
        (without("threads", "canForkFromTurn", Value::Null), false),
        (without("identity", "nativeThreadIds", json!("weak")), false),
        (json!({}), false),
        (hands_over, true),
    ] {
        let mut fields = told("a", false);
        fields["visibleTurnItems"][1]["item"]["providerThreadId"] = json!("pth");
        fields["providerThreads"] = json!([{"id": "pth", "providerSessionId": "ps"}]);
        fields["providerSessions"][0]["capabilities"] = capabilities.clone();
        let mut desk = after_a_turn();
        desk.open("a", fields);
        assert_eq!(lists(&mut desk, "a", "/fork"), can, "{capabilities}");
        write(&mut desk, "k ");
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(desk.commands().len(), usize::from(can), "{capabilities}");
    }

    let mut desk = after_a_turn();
    desk.app().state.config["scratchWorkspaceRoot"] = json!("/fixture/scratch");
    desk.app().state.projects[0].workspace_root = "/fixture/chat-projects/one".into();
    desk.steps(2);
    let chat = desk.app().current_thread().expect("the thread");
    assert!(desk.app().is_chat_thread(&chat));
    assert!(lists(&mut desk, "a", "/clear"));
    of(&mut desk, "a", |app| app.composer.clear());
    desk.steps(2);
    assert!(!lists(&mut desk, "a", "/fork"));
}

/// An old session is compacted before the message that goes on with it, not before a fresh one.
#[test]
fn a_fresh_session_compacts_nothing() {
    for (thread, _) in TURNS {
        for (clear, first) in [(false, "/compact"), (true, "anew")] {
            let mut desk = after_a_turn();
            desk.app().state.config["providers"][0]["driver"] = json!("claudeAgent");
            let mut fields = told(thread, false);
            fields["providerTurns"] = json!([{"id": "pt", "status": "completed", "tokenUsage":
                {"usedTokens": 150_000, "updatedAt": "2026-01-01T10:00:00Z"}}]);
            content(&mut desk, thread, fields);
            let old = of(&mut desk, thread, |app| app.resume_compaction_tokens());
            assert_eq!(old, Some(150_000.0));
            if clear {
                enter(&mut desk, thread, "/clear");
                assert!(armed(&mut desk, thread));
            }
            desk.sent();
            enter(&mut desk, thread, "anew");
            let (sent, fresh) = left(&mut desk);
            assert_eq!((&sent["text"], fresh), (&json!(first), clear), "{thread}");
        }
    }
}

/// What is typed for an approval goes to that approval: the notice waits until it is answered.
#[test]
fn a_fresh_session_is_not_promised_to_an_approval() {
    for (thread, _) in TURNS {
        let mut desk = after_a_turn();
        enter(&mut desk, thread, "/clear");
        assert_eq!(notices(&desk), 1);
        let row = |waits: Value| {
            let mut row = if thread == "a" {
                super::super::row("a")
            } else {
                used("s", "a")
            };
            for (key, value) in [
                ("latestRunId", json!("r1")),
                ("status", json!("completed")),
                ("pendingRuntimeRequest", waits),
            ] {
                row[key] = value;
            }
            row
        };
        let waits = json!({"id": "q", "kind": "command", "createdAt": AT});
        list(&mut desk, row(waits));
        assert_eq!(notices(&desk), 0, "{thread}");
        list(&mut desk, row(Value::Null));
        assert_eq!(notices(&desk), 1, "{thread}");
    }
}

/// `/usage-limits` shows the limits of its own composer's agent, where that composer shows them.
#[test]
fn the_limits_open_where_they_are_shown() {
    let limits = json!({"windows": [{"kind": "session", "label": "Session", "usedPercent": 40}]});
    for (thread, other) in TURNS {
        for meter in [true, false] {
            let mut desk = after_a_turn();
            assert!(!lists(&mut desk, thread, "/usage-limits"), "none reported");
            of(&mut desk, thread, |app| app.composer.clear());
            desk.app().state.config["providers"][0]["usageLimits"] = limits.clone();
            desk.app().client_settings["contextWindowMeterEnabled"] = json!(meter);
            desk.steps(2);
            desk.sent();
            enter(&mut desk, thread, "/usage-limits");
            assert_eq!(text_of_main(&mut desk), "", "{thread}");
            let asked = desk.requests();
            assert!(
                asked
                    .iter()
                    .any(|(_, method, _)| *method == "server.refreshProviders"),
                "{asked:?}"
            );
            if meter {
                let open = |desk: &mut Desk, thread| of(desk, thread, |app| app.open_menu.clone());
                assert_eq!(open(&mut desk, thread).as_deref(), Some("context-meter"));
                assert_eq!(open(&mut desk, other), None);
                assert!(desk.shows("Session limit"), "{:?}", desk.texts());
            } else {
                assert_eq!(desk.app().page, Some(crate::app::Page::Usage));
                assert_eq!(desk.app().usage.metric, 2);
            }
        }
    }
}

fn text_of_main(desk: &mut Desk) -> String {
    desk.app().composer.trim().to_owned()
}

/// `/compact` is the agent's: listed when it would be the whole message and there is something to
/// compact, and sent as any message.
#[test]
fn a_compaction_is_offered_when_there_is_something_to_compact() {
    let mut desk = after_a_turn();
    let compact = json!([{"name": "compact", "description": "Summarize the conversation"}]);
    desk.app().state.config["providers"][0]["slashCommands"] = compact;
    desk.steps(2);
    for (thread, _) in TURNS {
        assert!(lists(&mut desk, thread, "/compact"), "{thread}");
        // Picked, then sent.
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(text_of(&mut desk, thread), "/compact ");
        desk.key(egui::Key::Enter, NONE);
        let (sent, fresh) = left(&mut desk);
        assert_eq!(
            (&sent["threadId"], &sent["text"], fresh),
            (&json!(thread), &json!("/compact"), false)
        );
    }
    // With something attached it would not be the command, and an empty thread has no history.
    push(&desk.app().incoming_images.clone(), "notes");
    desk.steps(2);
    assert!(!lists(&mut desk, "a", "/compact"));
    content(&mut desk, "s", json!({}));
    assert!(!lists(&mut desk, "s", "/compact"));
}
