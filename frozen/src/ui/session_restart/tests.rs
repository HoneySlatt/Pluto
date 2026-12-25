use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Key};
use egui_kittest::Harness;
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::{Action, Connection, Event, Route};
use crate::ui::palette::View;

const AT: &str = "2026-12-01T10:00:00Z";
const TITLE: &str = "Restart agent session";
const RESTARTS: &str = "Agent session will restart";

struct Client {
    harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Client {
    /// The thread `t` open, `row` added to its row, on a server that has two sessions of its agent.
    fn new(row: Value) -> Self {
        Self::with(row, json!({}))
    }

    /// The same, `content` added to what the thread holds.
    fn with(row: Value, content: Value) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(egui::Vec2::new(1440.0, 900.0));
        let mut thread = json!({"id": "t", "projectId": "p", "title": "Fix the build",
            "createdAt": AT, "updatedAt": AT, "worktreePath": "/srv/trees/fix",
            "latestRunId": "r", "status": "idle", "providerInstanceId": "codex_work",
            "activeProviderThreadId": "provider-thread",
            "modelSelection": {"instanceId": "codex", "model": "gpt-6"}});
        for (key, value) in row.as_object().expect("fields") {
            thread[key] = value.clone();
        }
        let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [],
            "environment": {"environmentId": "e", "label": "Workshop"}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "projects": [
            {"id": "p", "title": "App", "workspaceRoot": "/srv/app", "createdAt": AT,
                "updatedAt": AT}], "threads": [thread]}});
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        let app = harness.state_mut();
        app.load_offline(&config, &shell).expect("the shell loads");
        app.use_connection_for_tests(connection);
        app.select_thread(Some("t".into()));
        let mut client = Self {
            harness,
            actions,
            events,
        };
        client.holds(content);
        client.sent();
        client
    }

    /// The thread's content as the server has it now.
    fn holds(&mut self, content: Value) {
        let mut projection = json!({"thread": {"id": "t"}, "turnItems": [],
            "visibleTurnItems": [], "runtimeRequests": [],
            "providerSessions": [{"id": "one"}, {"name": "without an id"}, {"id": "two"}]});
        for (key, value) in content.as_object().expect("fields") {
            projection[key] = value.clone();
        }
        let detail = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection});
        let state = &mut self.app().state;
        state.thread("t", &detail).expect("the thread loads");
        self.harness.run_steps(4);
    }

    /// The connection came back, or another one is there: what was asked is no longer known to it.
    fn connect_again(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.app().use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
        self.harness.run_steps(3);
        self.sent();
    }

    fn press(&mut self, key: Key) {
        self.harness.key_press(key);
        self.harness.run_steps(3);
    }

    /// The question on screen.
    fn asked(&mut self) -> Option<String> {
        let confirm = self.app().confirm.as_ref()?;
        assert_eq!(confirm.title, "Restart agent session?");
        assert_eq!(confirm.confirm_label, "Restart");
        Some(confirm.message.clone())
    }

    /// Takes both sessions out, and what the notice says then.
    fn restarted(&mut self) -> String {
        for session in ["one", "two"] {
            let command = self.command();
            detach(&command, session);
            self.take(&command);
        }
        assert_eq!(self.toasts(), [RESTARTS]);
        let texts = self.texts();
        let next = texts.iter().find_map(|text| {
            let next = text.strip_suffix(" This conversation is kept.")?;
            Some(next.to_owned())
        });
        next.unwrap_or_else(|| panic!("no description in {texts:?}"))
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    fn sent(&mut self) -> Vec<Action> {
        // Reading the thread marks it, and the palette asks for what it lists.
        let kept = |action: &Action| match action {
            Action::Dispatch(command) => command["type"] != "thread.visit",
            Action::Request { method, .. } => *method == "server.refreshProviders",
            _ => false,
        };
        self.actions.try_iter().filter(kept).collect()
    }

    /// The only command sent since the last look.
    #[track_caller]
    fn command(&mut self) -> Value {
        match &self.sent()[..] {
            [Action::Dispatch(command)] => command.clone(),
            sent => panic!("{} sent", sent.len()),
        }
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.harness.run_steps(3);
    }

    fn take(&mut self, command: &Value) {
        let id = command["commandId"].as_str().expect("an id").to_owned();
        self.receive(Event::Data(Route::Command(id), json!({})));
    }

    /// Runs the palette's first answer to "restart".
    fn run_from_palette(&mut self) {
        self.app().toggle_palette(View::Root);
        self.harness.run_steps(3);
        self.harness.event(egui::Event::Text("restart".into()));
        self.harness.run_steps(3);
        assert!(self.offers(), "{:?}", self.texts());
        self.press(Key::Enter);
    }

    fn texts(&self) -> Vec<String> {
        let shapes = &self.harness.output().shapes;
        let texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        });
        texts.collect()
    }

    fn offers(&self) -> bool {
        self.texts().iter().any(|text| text == TITLE)
    }

    fn toasts(&mut self) -> Vec<String> {
        let titles = self.app().toasts.titles();
        titles.into_iter().map(str::to_owned).collect()
    }
}

fn detach(command: &Value, session: &str) {
    let mut fields = command.clone();
    let id = fields
        .as_object_mut()
        .expect("a command")
        .remove("commandId");
    let id = id.expect("an id");
    let suffix = format!(":detach:{session}");
    assert!(id.as_str().is_some_and(|id| id.ends_with(&suffix)), "{id}");
    let wanted = json!({"type": "provider-session.detach", "threadId": "t",
        "providerSessionId": session, "reason": "client-requested"});
    assert_eq!(fields, wanted);
}

#[test]
fn the_sessions_leave_one_after_the_other_and_no_message_is_sent() {
    let mut client = Client::new(json!({}));
    client.run_from_palette();
    let first = client.command();
    detach(&first, "one");
    assert!(client.toasts().is_empty());
    client.take(&first);
    let second = client.command();
    detach(&second, "two");
    assert!(client.toasts().is_empty(), "not before the last is out");
    client.take(&second);
    assert_eq!(client.toasts(), [RESTARTS]);
    let sent = client.sent();
    let [
        Action::Request {
            method: "server.refreshProviders",
            payload,
            key,
        },
    ] = &sent[..]
    else {
        panic!("{} sent", sent.len())
    };
    let folder = json!({"instanceId": "codex_work", "cwd": "/srv/trees/fix", "fresh": true});
    assert_eq!(*payload, folder);
    let key = key.clone();
    client.receive(Event::Data(Route::Rpc(key), json!({"providers": []})));
    assert_eq!(client.toasts(), [RESTARTS]);
}

#[test]
fn a_refusal_is_told_and_nothing_follows_it() {
    let mut client = Client::new(json!({}));
    client.run_from_palette();
    let first = client.command();
    let id = first["commandId"].as_str().expect("an id").to_owned();
    client.receive(Event::Failed(
        Route::Command(id),
        "A turn is running.".into(),
    ));
    assert_eq!(client.toasts(), ["Unable to run command"]);
    assert!(
        client
            .texts()
            .iter()
            .any(|text| text == "A turn is running.")
    );
    assert!(client.sent().is_empty());
}

#[test]
fn an_agent_that_cannot_be_read_again_is_told() {
    let mut client = Client::new(json!({"worktreePath": null, "latestRunId": null,
        "activeProviderThreadId": null}));
    client.run_from_palette();
    // It never ran: nothing to stop.
    let sent = client.sent();
    let [Action::Request { key, payload, .. }] = &sent[..] else {
        panic!("{} sent", sent.len())
    };
    let folder = json!({"instanceId": "codex", "cwd": "/srv/app", "fresh": true});
    assert_eq!(*payload, folder);
    let key = key.clone();
    client.receive(Event::Failed(
        Route::Rpc(key),
        "Codex is not installed.".into(),
    ));
    assert_eq!(client.toasts(), [RESTARTS, "Unable to run command"]);
}

#[test]
fn it_is_offered_on_an_open_thread_only() {
    let mut client = Client::new(json!({}));
    client.app().select_thread(None);
    client.app().toggle_palette(View::Root);
    client.harness.run_steps(3);
    assert!(!client.offers());
    // Its sessions are not known while it loads.
    client.app().palette = Default::default();
    client.app().select_thread(Some("t".into()));
    client.app().state.detail = None;
    client.app().toggle_palette(View::Root);
    client.harness.run_steps(3);
    assert!(!client.offers());
}

#[test]
fn a_restart_that_the_connection_cut_says_so_and_goes_no_further() {
    let mut client = Client::new(json!({}));
    client.run_from_palette();
    let first = client.command();
    client.receive(Event::Disconnected(
        "The server closed the connection".into(),
    ));
    assert_eq!(client.toasts(), ["Unable to run command"]);
    let why = "The connection dropped while the agent's session was restarting.";
    let texts = client.texts();
    assert!(texts.iter().any(|text| text.starts_with(why)), "{texts:?}");
    assert!(client.app().pending_commands.is_empty());
    client.connect_again();
    client.take(&first);
    assert!(client.sent().is_empty(), "the second session stays");
    assert_eq!(client.toasts(), ["Unable to run command"]);
    // Another command that waited is not a restart.
    client.app().dispatch_titled(json!({"commandId": "c"}), "");
    client.receive(Event::Disconnected("Again".into()));
    assert_eq!(client.toasts(), ["Unable to run command"]);
}

/// Their receipts never come: the button of a notice can be pressed again.
#[test]
fn a_lost_connection_frees_the_notices_that_waited() {
    for lose in [
        |client: &mut Client| client.receive(Event::Disconnected("Gone".into())),
        |client: &mut Client| client.app().forget_server(),
    ] {
        let mut client = Client::new(json!({}));
        let stop = json!({"commandId": "c"});
        client
            .app()
            .dispatch_busy(stop, "the notice", "Not stopped");
        assert_eq!(client.app().notice_busy.len(), 1);
        lose(&mut client);
        assert!(client.app().notice_busy.is_empty());
        assert!(client.app().pending_commands.is_empty());
    }
}

#[test]
fn another_server_is_not_asked_to_go_on() {
    let mut client = Client::new(json!({}));
    client.run_from_palette();
    let first = client.command();
    client.app().forget_server();
    client.connect_again();
    client.take(&first);
    assert!(client.sent().is_empty());
}

#[test]
fn without_a_connection_it_says_so() {
    let mut client = Client::new(json!({}));
    client.receive(Event::Disconnected("Gone".into()));
    client.app().restart_session();
    client.harness.run_steps(3);
    assert_eq!(client.toasts(), ["Unable to run command"]);
    assert!(client.sent().is_empty());
}

fn run(id: &str, ordinal: u64, status: &str) -> Value {
    json!({"id": id, "threadId": "t", "ordinal": ordinal, "status": status,
        "providerThreadId": "pt", "userMessageId": format!("m-{id}")})
}

fn held(id: &str, ordinal: u64) -> Value {
    let mut run = run(id, ordinal, "queued");
    run["queueHeld"] = json!(true);
    run
}

fn request(id: &str, kind: &str, status: &str, answer: &str) -> Value {
    json!({"id": id, "nodeId": "n", "kind": kind, "status": status, "createdAt": AT,
        "responseCapability": {"type": answer, "providerSessionId": "one"}})
}

/// `content`, with an agent that serves several threads or has a process for this one.
fn at_work(shared: bool, mut content: Value) -> Value {
    content["providerThreads"] = json!([{"id": "pt", "providerSessionId": "one"}]);
    let capabilities = json!({"sessions": {"supportsMultipleProviderThreadsPerSession": shared}});
    content["providerSessions"] =
        json!([{"id": "one", "capabilities": capabilities}, {"id": "two"}]);
    content
}

#[test]
fn what_it_stops_or_cancels_is_asked_first() {
    const NEXT: &str = "Your next message restarts the agent.";
    const QUEUED: &str = "The queued message restarts the agent.";
    const RESUMED: &str = "Resuming the thread restarts the agent.";
    let turn = || run("r", 1, "running");
    let queued = |id, ordinal| run(id, ordinal, "queued");
    let question = |id| request(id, "user_input", "pending", "live");
    let approval = |id| request(id, "command_execution", "pending", "live");
    let cases = [
        (
            at_work(true, json!({"runs": [turn()]})),
            "The turn under way is stopped.",
            NEXT,
        ),
        (
            at_work(
                false,
                json!({"runs": [run("r", 1, "waiting")],
                "runtimeRequests": [question("a"), request("b", "user_input", "resolved", "live"),
                    request("c", "user_input", "pending", "message")]}),
            ),
            "The turn under way is stopped. The agent's question is cancelled.",
            NEXT,
        ),
        (
            at_work(
                true,
                json!({"runs": [turn()], "runtimeRequests":
                [question("a"), question("b"), approval("c")]}),
            ),
            "The turn under way is stopped. The agent's questions are cancelled. The approval it waits for is cancelled.",
            NEXT,
        ),
        (
            at_work(
                true,
                json!({"runs": [turn()],
                "runtimeRequests": [approval("a"), approval("b")]}),
            ),
            "The turn under way is stopped. The approvals it waits for are cancelled.",
            NEXT,
        ),
        // One agent of the server's goes on with the queue; one of the thread's own fails its turn,
        // which holds it.
        (
            at_work(true, json!({"runs": [turn(), queued("q", 2)]})),
            "The turn under way is stopped. The queued message then starts by itself.",
            QUEUED,
        ),
        (
            at_work(
                true,
                json!({"runs": [turn(), queued("q", 2), queued("s", 3)]}),
            ),
            "The turn under way is stopped. The next queued message then starts by itself.",
            QUEUED,
        ),
        (
            at_work(false, json!({"runs": [turn(), queued("q", 2)]})),
            "The turn under way is stopped. The queued message then waits for you to resume the thread.",
            RESUMED,
        ),
        (
            at_work(
                false,
                json!({"runs": [turn(), queued("q", 2), queued("s", 3)]}),
            ),
            "The turn under way is stopped. The queued messages then wait for you to resume the thread.",
            RESUMED,
        ),
        // Nothing runs: what waits goes on waiting for the same thing.
        (
            at_work(
                false,
                json!({"runs": [run("r", 1, "completed"), queued("q", 2)]}),
            ),
            "The queued message then starts by itself.",
            QUEUED,
        ),
        (
            at_work(
                true,
                json!({"runs": [run("r", 1, "interrupted"), held("q", 2)]}),
            ),
            "The queued message then waits for you to resume the thread.",
            RESUMED,
        ),
    ];
    for (content, message, next) in cases {
        let mut client = Client::with(json!({}), content);
        client.run_from_palette();
        assert_eq!(client.asked().as_deref(), Some(message));
        assert!(client.sent().is_empty(), "{message}: not before the answer");
        client.press(Key::Enter);
        assert_eq!(client.restarted(), next, "{message}");
    }
    let tasks = json!([{"id": "b", "kind": "command", "description": "npm run dev"}]);
    let mut client = Client::new(json!({"pendingBackgroundTasks": tasks}));
    client.run_from_palette();
    let asked = client.asked();
    assert_eq!(asked.as_deref(), Some("Its background work may stop."));
}

#[test]
fn at_rest_it_asks_nothing() {
    let rest = json!({"runs": [run("r", 1, "completed"), run("s", 2, "cancelled")],
        "runtimeRequests": [request("a", "user_input", "cancelled", "live")]});
    let mut client = Client::with(json!({}), at_work(true, rest));
    client.run_from_palette();
    assert_eq!(client.asked(), None);
    assert_eq!(client.restarted(), "Your next message restarts the agent.");
}

#[test]
fn a_question_left_restarts_nothing() {
    let working = at_work(true, json!({"runs": [run("r", 1, "running")]}));
    let mut client = Client::with(json!({}), working);
    client.app().toggle_palette(View::Root);
    client.harness.run_steps(3);
    client.harness.event(egui::Event::Text("restart".into()));
    client.harness.run_steps(3);
    // The same press, held, does not answer what it opened.
    client.harness.key_down(Key::Enter);
    client.harness.run_steps(3);
    let repeat = egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: true,
        modifiers: egui::Modifiers::NONE,
    };
    client.harness.event(repeat);
    client.harness.run_steps(3);
    assert!(client.asked().is_some());
    client.harness.key_up(Key::Enter);
    client.press(Key::Escape);
    assert_eq!(client.asked(), None);
    assert!(client.sent().is_empty());
    assert!(client.toasts().is_empty());
}

#[test]
fn what_changed_since_is_asked_again() {
    let turn = run("r", 1, "running");
    let mut client = Client::with(json!({}), at_work(true, json!({"runs": [&turn]})));
    client.run_from_palette();
    let queued = json!({"runs": [&turn, run("q", 2, "queued")]});
    client.holds(at_work(true, queued));
    client.harness.key_down(Key::Enter);
    client.harness.run_steps(3);
    assert!(client.sent().is_empty());
    let asked = client.asked().expect("a message was queued since");
    assert!(asked.ends_with("The queued message then starts by itself."));
    // The press that answered the first question does not answer the second.
    let repeat = egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: true,
        modifiers: egui::Modifiers::NONE,
    };
    client.harness.event(repeat);
    client.harness.run_steps(3);
    assert_eq!(client.asked(), Some(asked));
    client.harness.key_up(Key::Enter);
    client.harness.run_steps(2);
    // Both turns ended: nothing is taken away any more.
    let ended = json!({"runs": [run("r", 1, "interrupted"), run("q", 2, "completed")]});
    client.holds(at_work(true, ended));
    client.press(Key::Enter);
    assert_eq!(client.restarted(), "Your next message restarts the agent.");
}

#[test]
fn an_answer_is_for_the_thread_it_was_asked_about() {
    let working = at_work(true, json!({"runs": [run("r", 1, "running")]}));
    let mut client = Client::with(json!({}), working);
    client.run_from_palette();
    let mut asked = client.app().confirm.take().expect("asked");
    asked.command["threadId"] = json!("another");
    client.app().restart_confirmed(&asked);
    client.harness.run_steps(3);
    assert!(client.sent().is_empty());
    assert_eq!(client.asked(), None);
}
