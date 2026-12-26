//! What the user typed in a queued message is theirs until the server took it: refused, dropped
//! or left for another thread, it is in the composer or in the thread's draft.

use super::side_by_side::drop_and_come_back;
use super::side_chats::two_composers::{both_run, of, press_in, text_of};
use super::*;

const ENTER: egui::Key = egui::Key::Enter;
const EDITED: &str = "queued in a, then tested";

/// The queued message of the thread `a`, open in the composer.
fn opened(desk: &mut Desk) {
    let ctx = desk.harness.ctx.clone();
    assert!(of(desk, "a", |app| app.edit_latest_queued(&ctx)));
    desk.steps(2);
    press_in(desk, "a");
    desk.sent();
}

/// The same with words of the user's.
fn edited() -> Desk {
    let mut desk = both_run();
    opened(&mut desk);
    of(&mut desk, "a", |app| app.composer.push_str(", then tested"));
    desk.steps(2);
    desk.sent();
    desk
}

/// Enter saves the edit; the command that left.
fn save(desk: &mut Desk) -> Value {
    desk.key(ENTER, NONE);
    let mut sent = desk.commands_of("queued-run.edit");
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent.remove(0)
}

/// The message `m2` that waits, with `context`, written over by the server.
fn waits_with(desk: &mut Desk, text: &str, records: Value) {
    let message = json!({"id": "m2", "threadId": "a", "role": "user", "createdAt": AT,
        "text": text, "attachments": [], "updatedAt": AT,
        "context": {"version": 1, "records": records}});
    desk.update("message.updated", message);
}

fn excerpt(id: &str, text: &str) -> Value {
    json!({"version": 1, "contextId": id, "kind": "terminal", "label": "Terminal 1 line 4",
        "terminalId": "term", "terminalLabel": "Terminal 1", "lineStart": 4, "lineEnd": 4,
        "text": text})
}

/// Its run began just before the edit arrived.
#[test]
fn a_refused_edit_is_back_in_the_composer_with_the_reason() {
    let mut desk = edited();
    of(&mut desk, "a", |app| {
        let edit = app.queue.editing.as_mut().expect("the edit");
        edit.saved.text = "My draft".into();
    });
    let command = save(&mut desk);
    assert_eq!(command["text"], EDITED);
    assert_eq!(
        text_of(&mut desk, "a"),
        "My draft",
        "the draft is back meanwhile"
    );
    desk.answer(&command, Some("Run r2 is not queued."));
    assert_eq!(text_of(&mut desk, "a"), format!("My draft\n\n{EDITED}"));
    let texts = desk.texts();
    let said = "Queued message not updated: Run r2 is not queued.";
    assert!(desk.shows(said), "{texts:?}");
}

#[test]
fn an_edit_that_the_server_took_leaves_the_draft_alone() {
    let mut desk = edited();
    let command = save(&mut desk);
    desk.answer(&command, None);
    assert_eq!(text_of(&mut desk, "a"), "");
    // Nothing of it comes back with a later drop.
    drop_and_come_back(&mut desk);
    assert_eq!(text_of(&mut desk, "a"), "");
}

/// It goes again as it was, and comes back once the server refused it.
#[test]
fn an_edit_on_its_way_when_the_connection_drops_goes_again() {
    let mut desk = edited();
    let command = save(&mut desk);
    drop_and_come_back(&mut desk);
    assert_eq!(
        desk.commands_of("queued-run.edit"),
        std::slice::from_ref(&command)
    );
    assert_eq!(text_of(&mut desk, "a"), "");
    desk.answer(&command, Some("Run r2 is not queued."));
    assert_eq!(text_of(&mut desk, "a"), EDITED);
}

#[test]
fn an_edit_left_for_another_thread_joins_the_threads_draft() {
    let mut desk = edited();
    of(&mut desk, "a", |app| {
        let edit = app.queue.editing.as_mut().expect("the edit");
        edit.saved.text = "My draft".into();
    });
    desk.select("b");
    assert_eq!(desk.app().composer, "");
    let texts = desk.texts();
    assert!(desk.shows("Queued message not updated"), "{texts:?}");
    desk.select("a");
    assert_eq!(desk.app().composer, format!("My draft\n\n{EDITED}"));
}

/// Opened and left as it was, it is no draft; cancelled, it goes as asked.
#[test]
fn an_edit_without_a_change_or_cancelled_joins_nothing() {
    let mut desk = both_run();
    opened(&mut desk);
    desk.select("b");
    desk.select("a");
    assert_eq!(desk.app().composer, "");

    let mut desk = edited();
    let ctx = desk.harness.ctx.clone();
    of(&mut desk, "a", |app| app.end_queued_edit(&ctx));
    assert_eq!(text_of(&mut desk, "a"), "");
}

/// The run starts by itself while the message is being written over, and a draft waits.
#[test]
fn an_edit_whose_run_began_joins_the_draft_that_waits() {
    let mut desk = edited();
    of(&mut desk, "a", |app| {
        let edit = app.queue.editing.as_mut().expect("the edit");
        edit.saved.text = "My draft".into();
    });
    let run = json!({"id": "r2", "threadId": "a", "ordinal": 2, "status": "running",
        "userMessageId": "m2", "requestedAt": AT, "activeAttemptId": "t"});
    desk.update("run.updated", run);
    assert_eq!(text_of(&mut desk, "a"), format!("My draft\n\n{EDITED}"));
}

/// The app quits, or dies, in the middle of the edit.
#[test]
fn an_edit_under_way_is_written_with_the_drafts() {
    let mut desk = edited();
    desk.app().client_settings_path = Some("/nonexistent/settings.json".into());
    let (_, text) = desk.app().drafts_text().expect("the drafts");
    desk.app().client_settings_path = None;
    assert!(text.contains(EDITED), "{text}");
}

/// Both contracts give the edit a `context`: a chip added goes with what it stands for, and what
/// the message had is not lost.
#[test]
fn an_edit_carries_the_context_of_its_chips() {
    let mut desk = both_run();
    let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [],
        "environment": {"capabilities": {"inlineMessageContext": true}}}});
    desk.app().state.config_event(&config);
    let text = "Look at [Terminal 1 line 4](t3-context://v1/terminal/terminal_own)";
    waits_with(
        &mut desk,
        text,
        json!([excerpt("terminal_own", "no space left")]),
    );
    opened(&mut desk);
    let ctx = desk.harness.ctx.clone();
    let added =
        crate::ui::composer_context::terminal_record("term", "Terminal 1", 9, 9, "disk full")
            .expect("a record");
    of(&mut desk, "a", |app| app.add_composer_context(&ctx, added));
    desk.steps(2);
    let command = save(&mut desk);
    let records = command["context"]["records"].as_array().cloned();
    let records = records.unwrap_or_default();
    let texts: Vec<&str> = records.iter().filter_map(|r| r["text"].as_str()).collect();
    assert_eq!(texts, ["no space left", "disk full"], "{command}");
    // Refused, both chips come back with what they stand for.
    desk.answer(&command, Some("Run r2 is not queued."));
    of(&mut desk, "a", |app| {
        let held = crate::ui::composer_context::referenced(&app.composer, &app.composer_contexts);
        assert_eq!(held.len(), 2, "{:?}", app.composer);
    });
}
