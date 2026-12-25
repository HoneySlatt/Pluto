//! The shortcuts that act on the open thread as the row's menu does: read and unread, a new title.

use super::*;

const COMMAND: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};
const DONE: &str = "2026-12-01T10:05:00.000Z";
const LATER: &str = "2026-12-01T10:40:00.000Z";

/// The thread `t` open, `fields` added to it, Ctrl+Y and Ctrl+G bound to the two commands.
fn client(fields: Value) -> Client {
    let mut capabilities = capabilities();
    capabilities["threadTitleRegeneration"] = json!(true);
    with_capabilities(fields, capabilities)
}

fn with_capabilities(fields: Value, capabilities: Value) -> Client {
    let mut done = json!({"latestRunId": "r", "status": "idle", "latestRunCompletedAt": DONE,
        "updatedAt": LATER, "lastVisitedAt": LATER});
    for (key, value) in fields.as_object().expect("fields") {
        done[key] = value.clone();
    }
    let size = Vec2::new(1440.0, 1000.0);
    let threads = vec![thread("t", 1, done)];
    let mut client = Client::with(size, settings(), capabilities, threads);
    let key = |command, key| json!({"command": command, "shortcut": {"key": key, "modKey": true}});
    client.app().state.config["keybindings"] = json!([
        key("thread.toggleRead", "y"),
        key("thread.regenerateTitle", "g")
    ]);
    client.app().select_thread(Some("t".into()));
    client.harness.run_steps(4);
    client.sent();
    client
}

impl Client {
    /// The commands that Ctrl and `key` send, without their ids.
    fn shortcut(&mut self, key: Key) -> Vec<Value> {
        self.harness.key_press_modifiers(COMMAND, key);
        self.harness.run_steps(3);
        let mut commands = self.commands();
        for command in &mut commands {
            let fields = command.as_object_mut().expect("a command");
            assert!(fields.remove("commandId").is_some());
        }
        commands
    }
}

fn mark_unread() -> Value {
    json!({"type": "thread.mark-unread", "threadId": "t"})
}

fn visit(at: &str) -> Value {
    json!({"type": "thread.visit", "threadId": "t", "visitedAt": at})
}

#[test]
fn a_read_answer_is_unread_again_and_an_unread_one_read() {
    let mut client = client(json!({}));
    assert_eq!(client.shortcut(Key::Y), [mark_unread()]);
    // The server moves the mark before the answer. The time is that of what came last.
    client.thread_becomes("t", |thread| {
        thread.last_visited_at = Some(Some("2026-12-01T10:04:00.000Z".into()));
    });
    client.sent();
    assert_eq!(client.shortcut(Key::Y), [visit(LATER)]);
    client.thread_becomes("t", |thread| {
        thread.updated_at = "2026-12-01T10:03:00.000Z".into()
    });
    client.sent();
    assert_eq!(client.shortcut(Key::Y), [visit(DONE)]);
}

#[test]
fn a_server_without_marks_has_them_kept_here() {
    let mut done = json!({"latestRunId": "r", "status": "idle", "latestRunCompletedAt": DONE});
    done["updatedAt"] = json!(LATER);
    let threads = vec![thread("t", 1, done)];
    let size = Vec2::new(1440.0, 1000.0);
    let mut client = Client::with(size, settings(), capabilities(), threads);
    client.app().state.config["keybindings"] = json!([
        {"command": "thread.toggleRead", "shortcut": {"key": "y", "modKey": true}}]);
    client.app().select_thread(Some("t".into()));
    client.harness.run_steps(4);
    let unread = |client: &mut Client| {
        let thread = client.app().current_thread().expect("the thread");
        client.app().is_unread(&thread)
    };
    client.sent();
    for expected in [true, false, true] {
        assert_eq!(client.shortcut(Key::Y), Vec::<Value>::new());
        assert_eq!(unread(&mut client), expected);
    }
}

#[test]
fn a_thread_with_nothing_finished_to_read_keeps_its_mark() {
    for (fields, why) in [
        (
            json!({"latestRunId": null, "latestRunCompletedAt": null}),
            "no run",
        ),
        (json!({"latestRunCompletedAt": null}), "nothing finished"),
        (json!({"status": "interrupted"}), "stopped"),
        (json!({"status": "cancelled"}), "cancelled"),
        (json!({"activityRunStatus": "running"}), "working"),
        (json!({"latestRunQuiet": true}), "a quiet run"),
    ] {
        assert_eq!(
            client(fields).shortcut(Key::Y),
            Vec::<Value>::new(),
            "{why}"
        );
    }
    // What a later server says of it is not a reason to refuse.
    let mut odd = client(json!({"latestRunQuiet": "sometimes"}));
    assert_eq!(odd.shortcut(Key::Y), [mark_unread()]);
}

#[test]
fn what_is_open_over_the_thread_keeps_the_keys() {
    let mut client = client(json!({}));
    client.app().open_menu = Some("model-picker".into());
    for key in [Key::Y, Key::G] {
        assert_eq!(
            client.shortcut(key),
            Vec::<Value>::new(),
            "{key:?} under a menu"
        );
    }
    client.app().open_menu = None;
    client.menu("t");
    for key in [Key::Y, Key::G] {
        assert_eq!(
            client.shortcut(key),
            Vec::<Value>::new(),
            "{key:?} under the row's menu"
        );
    }
    client.app().thread_menu = None;
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(3);
    for key in [Key::Y, Key::G] {
        assert_eq!(
            client.shortcut(key),
            Vec::<Value>::new(),
            "{key:?} under the palette"
        );
    }
    assert!(client.app().palette.open);
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(3);
    assert_eq!(client.shortcut(Key::Y), [mark_unread()]);
}

#[test]
fn a_new_title_is_asked_for_one_at_a_time() {
    let asked = json!({"type": "thread.metadata.update", "threadId": "t", "regenerateTitle": true});
    let mut client = client(json!({}));
    client.harness.key_press_modifiers(COMMAND, Key::G);
    client.harness.run_steps(3);
    let mut sent = client.commands();
    let command = sent.remove(0);
    assert!(sent.is_empty());
    let mut fields = command.clone();
    fields.as_object_mut().expect("fields").remove("commandId");
    assert_eq!(fields, asked);
    client.refuse(&command, "The thread is archived.");
    let toasts = client.app().toasts.titles();
    assert_eq!(toasts, ["Failed to regenerate thread title"]);

    client.thread_becomes("t", |thread| {
        thread.title_regeneration = Some(json!({"requestedAt": LATER}));
    });
    assert_eq!(
        client.shortcut(Key::G),
        Vec::<Value>::new(),
        "one is being written"
    );
}

#[test]
fn a_server_that_writes_no_title_is_not_asked() {
    let mut client = with_capabilities(json!({}), capabilities());
    assert_eq!(client.shortcut(Key::G), Vec::<Value>::new());
}
