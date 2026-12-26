//! What a screen reader hears of the threads and of what goes wrong, wherever the keyboard is.

use egui::accesskit::Live;
use egui_kittest::kittest::{NodeT, Queryable};

use super::side_by_side::{both, list};
use super::*;
use crate::ui::toasts::{Kind, Toast};

/// The texts read out as they come, of this urgency, from the oldest.
fn spoken_as(desk: &Desk, urgency: Live) -> Vec<String> {
    let live = desk
        .harness
        .query_all_by(|_| true)
        .filter(|node| node.accesskit_node().live() == urgency);
    live.filter_map(|node| node.accesskit_node().value())
        .filter(|text| !text.is_empty())
        .collect()
}

fn spoken(desk: &Desk) -> Vec<String> {
    spoken_as(desk, Live::Polite)
}

/// The time for what was said to be read, and to go.
fn silence(desk: &mut Desk) {
    desk.steps(40);
    assert_eq!(spoken(desk), [""; 0]);
}

/// The row of `thread` with its run `run` at `status`, and `more`.
fn at(thread: &str, run: &str, status: &str, more: Value) -> Value {
    let mut row = row(thread);
    row["latestRunId"] = json!(run);
    row["latestRunStartedAt"] = json!(AT);
    row["status"] = json!(status);
    if status == "running" {
        row["activeRunId"] = json!(run);
    }
    for (key, value) in more.as_object().expect("fields") {
        row[key] = value.clone();
    }
    row
}

fn waits(kind: &str, id: &str) -> Value {
    json!({"pendingRuntimeRequest": {"id": id, "kind": kind, "createdAt": AT}})
}

#[test]
fn the_open_thread_is_heard_once_and_the_keyboard_stays_where_it_is() {
    let mut desk = Desk::new();
    desk.click_composer();
    desk.harness.event(egui::Event::Text("Meanwhile".into()));
    desk.steps(3);
    let keyboard = desk.harness.ctx.memory(|memory| memory.focused());
    assert!(keyboard.is_some());
    let mut heard = Vec::new();
    for (row, words) in [
        (at("a", "r1", "running", json!({})), "Working"),
        (
            at("a", "r1", "running", waits("command", "q1")),
            "Needs approval",
        ),
        (
            at("a", "r1", "running", waits("user_input", "q2")),
            "Needs your input",
        ),
        (
            at("a", "r1", "completed", json!({"latestRunCompletedAt": AT})),
            "Done",
        ),
    ] {
        list(&mut desk, row);
        heard.push(words);
        assert_eq!(spoken(&desk), heard);
        // Frames that bring nothing say nothing.
        desk.steps(2);
        assert_eq!(spoken(&desk), heard);
        let now = desk.harness.ctx.memory(|memory| memory.focused());
        assert_eq!(now, keyboard, "{words}");
    }
    assert_eq!(desk.app().composer, "Meanwhile");
    // None of it is on screen.
    assert!(!desk.texts().iter().any(|(text, _)| text == "Done"));
    silence(&mut desk);
}

#[test]
fn another_thread_is_heard_by_its_title_unless_it_is_snoozed_or_hidden() {
    let mut desk = Desk::new();
    let done = |run: &str, more: Value| at("b", run, "completed", more);
    list(&mut desk, at("b", "r1", "running", json!({})));
    assert_eq!(spoken(&desk), [""; 0]);
    list(&mut desk, done("r1", json!({})));
    assert_eq!(spoken(&desk), ["Done: Thread b"]);
    silence(&mut desk);

    let snoozed = json!({"snoozedAt": AT, "snoozedUntil": "9999-12-31T23:59:59.000Z"});
    list(&mut desk, done("r2", snoozed));
    assert_eq!(spoken(&desk), [""; 0]);

    desk.app().state.config["settings"]["hideTaggedThreads"] = json!(true);
    desk.app().state.config["settings"]["hiddenThreadTags"] = json!(["later"]);
    list(&mut desk, done("r3", json!({"tags": ["later"]})));
    assert_eq!(spoken(&desk), [""; 0]);
    // Shown again, it says what comes from then on.
    list(&mut desk, done("r3", json!({})));
    assert_eq!(spoken(&desk), [""; 0]);
    list(
        &mut desk,
        at("b", "r4", "failed", json!({"lastError": "No"})),
    );
    assert_eq!(spoken(&desk), ["Failed: Thread b"]);
}

/// A page over the conversation hides it: the thread is then one among the others.
#[test]
fn a_thread_that_a_page_covers_is_heard_by_its_title() {
    let mut desk = Desk::new();
    list(&mut desk, at("a", "r1", "running", json!({})));
    assert_eq!(spoken(&desk), ["Working"]);
    silence(&mut desk);
    desk.app().open_settings_page(0);
    desk.steps(3);
    list(&mut desk, at("a", "r1", "completed", json!({})));
    assert_eq!(spoken(&desk), ["Done: Thread a"]);
    silence(&mut desk);
    desk.app().settings_page = None;
    desk.steps(3);
    assert_eq!(spoken(&desk), [""; 0]);
}

/// So does the panel once it takes the whole view.
#[test]
fn a_thread_that_the_panel_covers_is_heard_by_its_title() {
    let mut desk = Desk::new();
    let panel = desk.app().panels.entry("a".into()).or_default();
    (panel.open, panel.maximized) = (true, true);
    desk.steps(3);
    list(&mut desk, at("a", "r1", "running", json!({})));
    list(&mut desk, at("a", "r1", "completed", json!({})));
    assert_eq!(spoken(&desk), ["Done: Thread a"]);
}

/// What a subagent asks is told by the thread above it, once for both.
#[test]
fn a_subagent_beside_its_thread_is_heard_there() {
    let mut desk = both();
    let subagent = |status: &str, more: Value| {
        let mut row = at("s", "r1", status, more);
        row["lineage"] = json!({"parentThreadId": "a", "relationshipToParent": "subagent",
            "rootThreadId": "a"});
        row
    };
    list(&mut desk, subagent("running", json!({})));
    assert_eq!(spoken(&desk), [""; 0]);
    list(&mut desk, subagent("running", waits("command", "q")));
    assert_eq!(spoken(&desk), ["Needs approval"]);
    silence(&mut desk);
    list(&mut desk, subagent("running", json!({})));
    list(&mut desk, subagent("completed", json!({})));
    assert_eq!(spoken(&desk), [""; 0]);
}

fn goes_away(desk: &mut Desk) {
    desk.receive(Event::Disconnected("gone".into()));
}

/// The server is there again, with these threads.
fn comes_back(desk: &mut Desk, threads: &[Value]) {
    desk.connect();
    desk.sequence += 90;
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": desk.sequence,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": threads}});
    desk.receive(Event::Data(Route::Shell, shell));
    desk.steps(3);
    assert!(desk.app().connected());
}

/// An agent that waits for the user since the connection dropped would wait for ever: it is told,
/// once, unlike what was asked, and told, before.
#[test]
fn a_request_made_while_the_server_was_away_is_told() {
    for in_app in [false, true] {
        let mut desk = Desk::new();
        desk.app().client_settings["inAppNotificationsEnabled"] = json!(in_app);
        let asks = |thread: &str, id: &str| at(thread, "r1", "running", waits("command", id));
        let works = |thread: &str| at(thread, "r1", "running", json!({}));
        list(&mut desk, works("a"));
        list(&mut desk, works("b"));
        list(&mut desk, asks("b", "q1"));
        assert_eq!(spoken(&desk), ["Working", "Needs approval: Thread b"]);
        silence(&mut desk);

        goes_away(&mut desk);
        comes_back(&mut desk, &[works("a"), asks("b", "q1")]);
        assert_eq!(spoken(&desk), [""; 0], "{in_app}");

        goes_away(&mut desk);
        comes_back(&mut desk, &[asks("a", "q2"), asks("b", "q3")]);
        assert_eq!(spoken(&desk), ["Needs approval. Needs approval: Thread b"]);
        silence(&mut desk);

        // The thread was opened meanwhile.
        goes_away(&mut desk);
        desk.select("b");
        comes_back(&mut desk, &[asks("a", "q2"), asks("b", "q4")]);
        assert_eq!(spoken(&desk), ["Needs approval"], "{in_app}");
        silence(&mut desk);

        // From then on each says what comes.
        list(&mut desk, at("a", "r1", "completed", json!({})));
        assert_eq!(spoken(&desk), ["Done: Thread a"]);
    }
}

#[test]
fn what_happened_while_the_server_was_away_is_not_told() {
    let mut desk = Desk::new();
    list(&mut desk, at("b", "r1", "running", json!({})));
    list(&mut desk, at("a", "r1", "running", json!({})));
    silence(&mut desk);
    goes_away(&mut desk);
    comes_back(
        &mut desk,
        &[
            at("a", "r1", "failed", json!({})),
            at("b", "r1", "completed", json!({})),
        ],
    );
    assert_eq!(spoken(&desk), [""; 0]);
    list(&mut desk, at("b", "r2", "completed", json!({})));
    assert_eq!(spoken(&desk), ["Done: Thread b"]);
}

/// Another server may hold a copy of the same threads, further on.
#[test]
fn another_servers_threads_say_nothing_of_what_the_last_ones_did() {
    let mut desk = Desk::new();
    list(&mut desk, at("b", "r1", "running", json!({})));
    silence(&mut desk);
    desk.app().forget_server();
    desk.load();
    desk.sequence = 1;
    list(&mut desk, at("b", "r1", "completed", json!({})));
    let more = at("b", "r2", "completed", json!({}));
    assert_eq!(spoken(&desk), [""; 0]);
    list(&mut desk, more);
    assert_eq!(spoken(&desk), ["Done: Thread b"]);
}

/// The words of the banner are read as it comes, and are there to be found.
#[test]
fn a_threads_error_is_read_before_anything_else() {
    for width in [360.0, 720.0, 1440.0] {
        let mut desk = Desk::new();
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(3);
        assert_eq!(spoken_as(&desk, Live::Assertive), [""; 0]);
        let error = json!({"lastError": "The provider hung up"});
        list(&mut desk, at("a", "r1", "failed", error));
        let said = spoken_as(&desk, Live::Assertive);
        assert_eq!(said, ["The provider hung up"], "{width}");
        desk.picture("announced-error");
    }
}

#[test]
fn a_toast_is_read_once_and_again_when_it_settles() {
    let mut desk = Desk::new();
    let error = Toast::new(Kind::Error, "Could not push").description("No route to host.");
    desk.app().toasts.add(error.clone());
    desk.steps(3);
    assert_eq!(spoken(&desk), ["Could not push. No route to host."]);
    // The same one told again only stays longer.
    desk.app().toasts.add_once(error);
    desk.steps(3);
    assert_eq!(spoken(&desk).len(), 1);
    silence(&mut desk);

    let push = |after: &str| Toast::new(Kind::Loading, "Pushing…").description(after);
    let toast = desk.app().toasts.add(push("Running for 1s"));
    desk.steps(3);
    assert_eq!(spoken(&desk), ["Pushing… Running for 1s"]);
    silence(&mut desk);
    desk.app().toasts.update(toast, push("Running for 2s"));
    desk.steps(3);
    assert_eq!(spoken(&desk), [""; 0]);
    desk.app()
        .toasts
        .update(toast, Toast::new(Kind::Success, "Pushed"));
    desk.steps(3);
    assert_eq!(spoken(&desk), ["Pushed"]);
    silence(&mut desk);

    // One that belongs to a thread is read where it is shown.
    let mut of_b = Toast::new(Kind::Error, "Could not commit");
    of_b.thread = Some("b".into());
    of_b.timeout = None;
    desk.app().toasts.add(of_b);
    desk.steps(3);
    assert_eq!(spoken(&desk), [""; 0]);
    desk.select("b");
    assert_eq!(spoken(&desk), ["Could not commit"]);
}

/// The toast of a thread's event says what was announced.
#[test]
fn an_event_shown_in_a_toast_is_heard_once() {
    let mut desk = Desk::new();
    desk.app().client_settings["inAppNotificationsEnabled"] = json!(true);
    list(&mut desk, at("b", "r1", "running", json!({})));
    list(
        &mut desk,
        at("b", "r1", "completed", json!({"latestRunCompletedAt": AT})),
    );
    assert!(desk.shows("Thread completed"));
    assert_eq!(spoken(&desk), ["Done: Thread b"]);
}

/// The toast of an end that waits comes seconds after its announcement (`Scanner::released`).
#[test]
fn a_toast_that_comes_later_is_heard_once_too() {
    let woken = |run: &str, status: &str, more: Value| {
        let mut row = at("b", run, status, more);
        row["latestRunBackgroundWake"] = json!(true);
        row
    };
    let ends = |run: &str, at: &str| woken(run, "completed", json!({"latestRunCompletedAt": at}));
    let mut desk = Desk::new();
    desk.app().client_settings["inAppNotificationsEnabled"] = json!(true);
    list(&mut desk, woken("r1", "running", json!({})));
    list(&mut desk, ends("r1", AT));
    assert_eq!(spoken(&desk), ["Done: Thread b"]);
    assert!(!desk.shows("Thread completed"));
    let mut said = spoken(&desk);
    for _ in 0..60 {
        desk.steps(1);
        for text in spoken(&desk) {
            if !said.contains(&text) {
                said.push(text);
            }
        }
        if desk.shows("Thread completed") {
            break;
        }
    }
    desk.steps(2);
    assert!(desk.shows("Thread completed"));
    said.extend(spoken(&desk));
    said.sort();
    said.dedup();
    assert_eq!(said, ["Done: Thread b"]);
}

/// The toast of an event that was not announced is read, as any other.
#[test]
fn an_event_shown_in_a_toast_alone_is_heard_there() {
    let ends = |more: Value| {
        let mut row = at("b", "r1", "completed", more);
        row["latestRunCompletedAt"] = json!(AT);
        row
    };
    let with_toasts = || {
        let mut desk = Desk::new();
        desk.app().client_settings["inAppNotificationsEnabled"] = json!(true);
        list(&mut desk, at("b", "r1", "running", json!({})));
        desk
    };
    let toast = "Thread completed. Thread b";
    // It ends without a word, nor a toast: it was asked to stop, or to say nothing.
    for quiet in ["latestRunStopRequested", "latestRunQuiet"] {
        let mut desk = with_toasts();
        list(&mut desk, ends(json!({quiet: true})));
        assert!(!desk.shows("Thread completed"), "{quiet}");
        assert_eq!(spoken(&desk), [""; 0], "{quiet}");
    }
    // It ended while the server was away.
    let mut desk = with_toasts();
    goes_away(&mut desk);
    comes_back(&mut desk, &[row("a"), ends(json!({}))]);
    assert_eq!(spoken(&desk), [toast]);
    silence(&mut desk);
    // What is said of another thread leaves the toast to be read.
    list(&mut desk, at("b", "r2", "running", json!({})));
    list(&mut desk, at("a", "r1", "running", json!({})));
    silence(&mut desk);
    goes_away(&mut desk);
    comes_back(
        &mut desk,
        &[
            at("a", "r1", "running", waits("command", "q")),
            at("b", "r2", "failed", json!({})),
        ],
    );
    assert_eq!(spoken(&desk), ["Needs approval. Thread failed. Thread b"]);
    // "Failed" does not say that it is a limit.
    let mut desk = with_toasts();
    let limit = json!({"lastError": "Later", "lastErrorClass": "usage_limit"});
    list(&mut desk, at("b", "r1", "failed", limit));
    assert_eq!(
        spoken(&desk),
        ["Failed: Thread b. Usage limit reached. Thread b"]
    );
}

/// The tree is built for a screen reader alone. Without one the threads are not even followed, and
/// one that starts to listen hears nothing of what was there.
#[test]
fn nothing_is_followed_while_no_screen_reader_listens() {
    let mut desk = Desk::new();
    list(&mut desk, at("b", "r1", "running", json!({})));
    let alone = egui::Context::default();
    let frame = |desk: &mut Desk| {
        let input = egui::RawInput::default();
        let mut drawn = alone.run_ui(input, |ui| desk.app().announce(ui.ctx()));
        drawn.textures_delta.clear();
    };
    frame(&mut desk);
    assert!(desk.app().announcer.knows_nothing());
    desk.app()
        .toasts
        .add(Toast::new(Kind::Error, "Could not push"));
    frame(&mut desk);
    assert!(desk.app().announcer.knows_nothing());
    // The harness listens again.
    desk.steps(2);
    assert!(!desk.app().announcer.knows_nothing());
    assert_eq!(spoken(&desk), [""; 0]);
}

/// A text that waits to go asks for no frame.
#[test]
fn a_text_that_was_said_draws_nothing_at_rest() {
    let mut desk = Desk::by_steps_of(0.1);
    desk.steps(60);
    list(&mut desk, at("b", "r1", "running", json!({})));
    desk.steps(20);
    list(&mut desk, at("b", "r1", "completed", json!({})));
    desk.steps(10);
    assert_eq!(spoken(&desk), ["Done: Thread b"]);
    let windows = &desk.harness.output().viewport_output;
    let rest = windows[&egui::ViewportId::ROOT].repaint_delay;
    assert!(rest > std::time::Duration::from_secs(7), "{rest:?}");
}
