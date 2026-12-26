//! What an agent asks, shown and answered in the drawn interface: the link,
//! move, report and secret cards, the questions and the approvals. A fake
//! connection keeps what the client sends.

use std::sync::mpsc;

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::{Action, Connection, Event, Route};
use pluto_core::server_link::REQUEST_ENDED;

mod approval_keyboard;
mod approval_replies;
mod force_stop;
mod outcomes;
mod previews;
mod widths;

const AT: &str = "2026-12-24T10:00:00.000Z";

struct Scene {
    harness: Harness<'static, App>,
    actions: mpsc::Receiver<Action>,
    events: mpsc::SyncSender<Event>,
    /// The thread's last event.
    sequence: u64,
}

impl Scene {
    /// The thread `t`, open, holding `items` and the pending `requests`.
    fn new(items: Value, requests: Value) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(egui::vec2(1440.0, 900.0));
        // An address nothing answers at, for a reconnection the app starts.
        harness.state_mut().connect.server = "http://127.0.0.1:1".into();
        let (_, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        let mut scene = Self {
            harness,
            actions,
            events,
            sequence: 1,
        };
        scene.open(items, requests);
        scene
    }

    /// A new connection, synchronized, whose actions and events are the
    /// scene's from now on.
    fn connect(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.app().use_connection_for_tests(connection);
        self.actions = actions;
        self.events = events;
    }

    /// The connection drops, and another one replaces it.
    fn drop_connection(&mut self) {
        self.receive(Event::Disconnected("gone".into()));
        assert!(!self.app().connected());
        self.connect();
        self.harness.run_steps(3);
    }

    /// Connects to a server whose thread `t` holds `items` and `requests`.
    fn open(&mut self, items: Value, requests: Value) {
        let config = json!({"type": "snapshot", "config": {"settings": {},
            "providers": [{"instanceId": "codex", "driver": "codex", "displayName": "Codex"}]}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [row("t"), row("other")]}});
        self.connect();
        self.sequence = 1;
        self.app().load_offline(&config, &shell).unwrap();
        self.show("t", items, requests);
        while self.actions.try_recv().is_ok() {}
    }

    /// Opens a thread, whose content the server sends anew.
    fn show(&mut self, id: &str, items: Value, requests: Value) {
        let visible: Vec<Value> = items
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(position, item)| {
                json!({"position": position, "visibility": "local", "sourceThreadId": id,
                    "sourceItemId": item["id"], "item": item})
            })
            .collect();
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
            "thread": {"id": id}, "turnItems": items, "visibleTurnItems": visible,
            "runtimeRequests": requests}});
        let app = self.app();
        app.select_thread(Some(id.into()));
        app.state.thread(id, &snapshot).unwrap();
        self.harness.run_steps(4);
    }

    /// The new connection tells the whole list: `t` waits for the answer to `request`, or for none.
    fn list_again(&mut self, request: Option<(&str, &str)>) {
        let mut thread = row("t");
        if let Some((id, kind)) = request {
            thread["pendingRuntimeRequest"] = json!({"id": id, "kind": kind, "createdAt": AT});
        }
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [thread]}});
        self.receive(Event::Data(Route::Shell, shell));
    }

    /// Goes back to the thread `t`, as the client kept it.
    fn back(&mut self) {
        self.app().select_thread(Some("t".into()));
        self.harness.run_steps(4);
    }

    /// The question `r` reaches the open thread.
    fn ask(&mut self, questions: Value) {
        self.update("turn-item.updated", asked(questions));
        self.update("runtime-request.updated", question_is("pending"));
    }

    /// The question `r` ends, whoever ended it.
    fn end_question(&mut self) {
        self.update("runtime-request.updated", question_is("resolved"));
    }

    /// Where the composer's text starts.
    fn field_at(&self) -> egui::Pos2 {
        self.harness.state().composer_rect.unwrap().min + egui::vec2(17.0, 17.0)
    }

    /// The text in the composer's field, or its placeholder.
    fn field(&self) -> String {
        let at = self.field_at();
        let texts = self.texts();
        let found = texts
            .iter()
            .rev()
            .find(|(text, rect)| !text.is_empty() && (rect.min - at).length() < 8.0);
        found.map(|(text, _)| text.clone()).unwrap_or_default()
    }

    /// Types `text` in the composer's field, in place of what it holds.
    fn write(&mut self, text: &str) {
        let at = self.field_at();
        self.click_at(at + egui::vec2(20.0, 8.0));
        for (key, modifiers) in [
            (egui::Key::A, egui::Modifiers::COMMAND),
            (egui::Key::Backspace, egui::Modifiers::NONE),
        ] {
            for pressed in [true, false] {
                self.harness.event(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                });
            }
            self.harness.run_steps(1);
        }
        if !text.is_empty() {
            self.harness.event(egui::Event::Text(text.into()));
        }
        self.harness.run_steps(2);
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    /// The texts drawn last frame, with where they were drawn.
    fn texts(&self) -> Vec<(String, egui::Rect)> {
        self.harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(wanted))
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        let texts = self.texts();
        let Some((_, rect)) = texts.iter().rev().find(|(text, _)| text == label) else {
            let shown: Vec<_> = texts.iter().map(|(text, _)| text).collect();
            panic!("{label:?} is not shown: {shown:?}");
        };
        self.click_at(rect.center());
    }

    /// The time to read what just came: what asks something takes no press before
    /// (`request_wait.rs`).
    fn read(&mut self) {
        self.harness.run_steps(4);
    }

    fn click_at(&mut self, pos: egui::Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.run_steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        self.harness.run_steps(2);
    }

    /// Clicks the field whose hint is `hint`, then types `text`.
    #[track_caller]
    fn fill(&mut self, hint: &str, text: &str) {
        self.click(hint);
        self.harness.event(egui::Event::Text(text.into()));
        self.harness.run_steps(2);
    }

    /// The requests sent since the last call: key, method and payload. Not the favicons': what is
    /// known of them is shared by the whole process, so a test beside this one has them asked again.
    fn requests(&self) -> Vec<(String, &'static str, Value)> {
        self.actions
            .try_iter()
            .filter_map(|action| match action {
                Action::Request {
                    key,
                    method,
                    payload,
                } if !key.starts_with("favicon:") => Some((key, method, payload)),
                _ => None,
            })
            .collect()
    }

    /// The commands sent since the last call.
    fn commands(&self) -> Vec<Value> {
        self.actions
            .try_iter()
            .filter_map(|action| match action {
                Action::Dispatch(command) => Some(command),
                _ => None,
            })
            .collect()
    }

    /// The server took `command`.
    fn receipt(&mut self, command: &Value) {
        let id = command["commandId"].as_str().unwrap().to_owned();
        self.receive(Event::Data(Route::Command(id), json!({})));
    }

    /// The server refused `command`.
    fn refusal(&mut self, command: &Value) {
        let id = command["commandId"].as_str().unwrap().to_owned();
        self.receive(Event::Failed(Route::Command(id), "Refused.".into()));
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).unwrap();
        self.harness.run_steps(3);
    }

    fn update(&mut self, kind: &str, payload: Value) {
        self.sequence += 1;
        let event = json!({"kind": "event", "sequence": self.sequence,
            "event": {"type": kind, "threadId": "t", "occurredAt": AT, "payload": payload}});
        self.receive(Event::Data(Route::Thread("t".into()), event));
    }
}

/// A thread's row in the shell.
fn row(id: &str) -> Value {
    json!({"id": id, "projectId": "p", "title": format!("Thread {id}"), "createdAt": AT,
        "updatedAt": AT, "modelSelection": {"instanceId": "codex", "model": "gpt"},
        "runtimeMode": "full-access"})
}

/// The state of the question's runtime request `r`.
fn question_is(status: &str) -> Value {
    json!({"id": "r", "kind": "user_input", "status": status, "createdAt": AT,
        "responseCapability": {"type": "live"}})
}

fn item(kind: &str, fields: Value) -> Value {
    let mut item = json!({"id": "i", "threadId": "t", "type": kind, "ordinal": 1,
        "status": "waiting", "title": "Asked", "startedAt": AT, "updatedAt": AT});
    for (key, value) in fields.as_object().unwrap() {
        item[key] = value.clone();
    }
    item
}

fn pending(kind: &str) -> Value {
    json!([{"id": "r", "kind": kind, "status": "pending", "createdAt": AT,
        "responseCapability": {"type": "live"}}])
}

fn link(status: &str) -> Value {
    item(
        "link_request",
        json!({"url": "https://studio.example:3773/x", "reason": "Deploy from the studio",
            "requestedAccess": "auto", "linkStatus": status}),
    )
}

#[test]
fn a_link_request_can_be_declined() {
    let mut scene = Scene::new(json!([link("pending")]), json!([]));
    for text in [
        "Codex asks",
        "Link https://studio.example:3773 to this environment",
        "Deploy from the studio",
        // This one links none.
        "This server does not link machines: the request can only be declined.",
    ] {
        assert!(scene.shows(text), "{text}: {:?}", scene.texts());
    }
    scene.click("Decline");
    let sent = scene.requests();
    assert_eq!(sent.len(), 1);
    let (key, method, payload) = &sent[0];
    assert_eq!(*method, "peerLinks.answerRequest");
    assert_eq!(
        *payload,
        json!({"threadId": "t", "turnItemId": "i", "answer": {"type": "decline"}})
    );
    // One answer at a time.
    scene.click("Decline");
    assert!(scene.requests().is_empty());

    // A failure says so, and the answer can be sent again.
    scene.receive(Event::Failed(Route::Rpc(key.clone()), "Refused.".into()));
    assert!(scene.shows("Refused."));
    scene.click("Decline");
    assert_eq!(scene.requests().len(), 1);
    assert!(!scene.shows("Refused."));

    // The card goes with the request.
    scene.update("turn-item.updated", link("declined"));
    assert!(!scene.shows("Codex asks"));
}

#[test]
fn a_move_request_can_be_put_off() {
    let mut scene = Scene::new(
        json!([item(
            "handoff_request",
            json!({"label": "Studio", "handoffStatus": "pending"})
        )]),
        json!([]),
    );
    assert!(scene.shows("Move this thread to another machine?"));
    assert!(scene.shows("Studio"));
    scene.click("Not now");
    let sent = scene.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, "threadHandoff.cancel");
    assert_eq!(sent[0].2, json!({"threadId": "t", "turnItemId": "i"}));
}

#[test]
fn a_report_is_shown_whole_then_sent_or_not() {
    let trace = |text: Value| {
        let mut entry = json!({"turn": 1, "type": "user", "length": 12});
        if !text.is_null() {
            entry["text"] = text;
        }
        json!({"turns": 1, "textTurns": 1, "truncated": false, "entries": [entry]})
    };
    let request = item(
        "feedback_request",
        json!({"feedbackStatus": "pending", "conversationTrace": trace(json!("Find the bug")),
            "preview": {"kind": "bug", "subject": "Search", "expected": "Results",
                "actual": "Nothing", "workaround": "", "trace": trace(json!(null))}}),
    );
    let mut scene = Scene::new(json!([request]), json!([]));
    for text in ["Send this report to the T3 team?", "Bug", "Nothing"] {
        assert!(scene.shows(text), "{text}");
    }
    let outline = "Outline of 1 recent turn, no message text";
    scene.click(outline);
    assert!(scene.shows("Turn 1 · You · 12 characters"));
    assert!(!scene.shows("Find the bug"));

    // The switch is right of its label, at the card's edge.
    let label = |scene: &Scene| {
        let texts = scene.texts();
        let found = texts.iter().find(|(t, _)| t == "Include the conversation");
        found.unwrap().1
    };
    let text = label(&scene);
    let send = scene.texts().into_iter().find(|(t, _)| t == "Don't send");
    let right = send.unwrap().1.right();
    scene.click_at(egui::pos2(right - 8.0, text.bottom()));
    assert!(scene.shows("Find the bug"), "{:?}", scene.texts());
    scene.click("Send");
    let sent = scene.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, "agentFeedback.answerRequest");
    assert_eq!(
        sent[0].2,
        json!({"threadId": "t", "turnItemId": "i", "answer": "send", "includeConversation": true})
    );
    scene.receive(Event::Failed(Route::Rpc(sent[0].0.clone()), "No.".into()));
    scene.click("Don't send");
    assert_eq!(scene.requests()[0].2["answer"], json!("decline"));
}

fn secret(fields: Value) -> Value {
    let mut request = json!({"label": "Mail account", "reason": "To read the inbox",
        "secretStatus": "pending"});
    for (key, value) in fields.as_object().unwrap() {
        request[key] = value.clone();
    }
    item("secret_request", request)
}

/// Whether egui still holds something typed in the card's fields.
fn egui_remembers(scene: &Scene) -> bool {
    let empty = (egui::text::CCursorRange::default(), String::new());
    (0..3).any(|index| {
        let id = egui::Id::new(("secret-field", "i", index));
        egui::text_edit::TextEditState::load(&scene.harness.ctx, id)
            .is_some_and(|state| state.undoer().has_undo(&empty))
    })
}

#[test]
fn a_secret_request_has_a_field_per_value() {
    let request = secret(json!({"url": "https://keys.example/new", "fields": [
        {"name": "EMAIL", "label": "Email", "placeholder": "you@example.com", "secret": false},
        {"name": "PASSWORD", "label": "Password", "placeholder": "The password"},
        {"name": "OTP", "label": "Code", "placeholder": "The code", "optional": true},
    ]}));
    let mut scene = Scene::new(json!([request]), json!([]));
    for text in ["Email", "Password", "Code (optional)", "keys.example"] {
        assert!(scene.shows(text), "{text}: {:?}", scene.texts());
    }
    scene.fill("The password", "hunter-2-typed");
    // The email is still missing.
    scene.click("Save securely");
    assert!(scene.requests().is_empty());
    scene.fill("you@example.com", "me@example.com");
    assert!(scene.shows("me@example.com"));
    assert!(!scene.shows("hunter-2-typed"));
    assert!(!egui_remembers(&scene));

    scene.click("Save securely");
    let sent = scene.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, "secrets.answerRequest");
    assert_eq!(
        sent[0].2["answer"],
        json!({"type": "save", "values": {"EMAIL": "me@example.com",
            "PASSWORD": "hunter-2-typed"}})
    );
    // A failure keeps the fields, and never repeats a value.
    let failure = "Invalid value hunter-2-typed".to_owned();
    scene.receive(Event::Failed(Route::Rpc(sent[0].0.clone()), failure));
    assert!(scene.shows("Could not answer the request. Try again."));
    assert!(!scene.shows("hunter-2-typed"));
    scene.click("Save securely");
    let again = scene.requests();
    assert_eq!(again[0].2, sent[0].2);

    // Answered: nothing of it is kept.
    scene.receive(Event::Data(Route::Rpc(again[0].0.clone()), json!({})));
    assert!(!scene.shows("me@example.com"));
    assert!(!egui_remembers(&scene));
}

#[test]
fn a_secret_answered_elsewhere_is_forgotten() {
    let mut scene = Scene::new(json!([secret(json!({}))]), json!([]));
    scene.fill("Paste the secret", "typed-here");
    scene.click("Save securely");
    let sent = scene.requests();
    assert_eq!(
        sent[0].2["answer"],
        json!({"type": "save", "secret": "typed-here"})
    );
    let held = |scene: &mut Scene| scene.app().secrets.holds_values();
    assert!(held(&mut scene));
    let mut answered = secret(json!({}));
    answered["secretStatus"] = json!("saved");
    scene.update("turn-item.updated", answered);
    assert!(!held(&mut scene));
    assert!(scene.shows("Saved securely and kept private"));
}

/// The thread's row says whether its request still waits, while another thread
/// is open: nothing typed is kept until the thread is opened again.
#[test]
fn a_secret_ended_while_away_is_forgotten() {
    let shell = |sequence: u64, mut event: Value| {
        event["sequence"] = json!(sequence);
        Event::Data(Route::Shell, event)
    };
    let waits_for = |request: Value| {
        let mut thread = row("t");
        thread["pendingRuntimeRequest"] = request;
        json!({"kind": "thread.updated", "location": "active", "thread": thread})
    };
    let request = |id: &str| json!({"id": id, "kind": "user_input", "createdAt": AT});
    for ended in [
        waits_for(json!(null)),
        json!({"kind": "thread.updated", "location": "archive", "thread": row("t")}),
        json!({"kind": "thread.removed", "threadId": "t"}),
    ] {
        let mut scene = Scene::new(json!([secret(json!({}))]), json!([]));
        scene.fill("Paste the secret", "typed-here");
        scene.show("other", json!([]), json!([]));
        // Another request, or this one, still waits.
        for (sequence, id) in [(2, "approval"), (3, "i")] {
            scene.receive(shell(sequence, waits_for(request(id))));
            assert!(scene.app().secrets.holds_values(), "{id}");
        }
        scene.receive(shell(4, ended.clone()));
        assert!(!scene.app().secrets.holds_values(), "{ended}");
    }
}

/// The thread is open but another page covers its timeline.
#[test]
fn a_secret_ended_out_of_sight_is_forgotten() {
    let mut scene = Scene::new(json!([secret(json!({}))]), json!([]));
    scene.fill("Paste the secret", "typed-here");
    scene.app().open_settings_page(0);
    scene.harness.run_steps(2);
    assert!(scene.app().secrets.holds_values());
    let mut answered = secret(json!({}));
    answered["secretStatus"] = json!("saved");
    scene.update("turn-item.updated", answered);
    assert!(!scene.app().secrets.holds_values());
}

/// What a request says when the connection dropped before the receipt.
const LOST: &str = "The connection dropped while answering.";

#[test]
fn a_secret_answer_lost_with_the_connection_can_be_sent_again() {
    let mut scene = Scene::new(json!([secret(json!({}))]), json!([]));
    scene.fill("Paste the secret", "typed-here");
    scene.click("Save securely");
    let sent = scene.requests();
    assert_eq!(sent.len(), 1);
    scene.drop_connection();
    assert!(scene.shows(LOST), "{:?}", scene.texts());
    assert!(!scene.shows("typed-here"));
    // The values typed are still there.
    scene.click("Save securely");
    let again = scene.requests();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].2, sent[0].2);
    assert!(!scene.shows(LOST));
}

#[test]
fn a_link_answer_lost_with_the_connection_can_be_sent_again() {
    let mut scene = Scene::new(json!([link("pending")]), json!([]));
    scene.click("Decline");
    assert_eq!(scene.requests().len(), 1);
    scene.receive(Event::Disconnected("gone".into()));
    assert!(scene.shows(LOST), "{:?}", scene.texts());
    // Meanwhile an answer fails at once.
    scene.click("Decline");
    assert!(scene.shows("Not connected"));
    scene.connect();
    scene.click("Decline");
    assert_eq!(scene.requests().len(), 1);
}

/// It goes again once the list shows that the approval still waits, and never when it ended.
#[test]
fn an_approval_lost_with_the_connection_goes_again_while_it_waits() {
    let request = item(
        "approval_request",
        json!({"requestId": "r", "requestKind": "command", "prompt": "make"}),
    );
    let mut scene = Scene::new(json!([request]), pending("command"));
    scene.click("Approve");
    let sent = scene.commands();
    assert_eq!(sent.len(), 1);
    scene.drop_connection();
    assert!(!scene.shows(LOST), "{:?}", scene.texts());
    assert_eq!(scene.commands(), [] as [Value; 0]);
    scene.list_again(Some(("r", "command")));
    assert_eq!(scene.commands(), sent);

    scene.drop_connection();
    scene.list_again(None);
    assert_eq!(scene.commands(), [] as [Value; 0]);
    assert!(scene.shows(REQUEST_ENDED), "{:?}", scene.texts());
}

#[test]
fn an_answer_lost_with_the_connection_goes_again_while_it_waits() {
    let request = asked(json!([
        {"id": "name", "header": "Name", "question": "Which name?", "options": []},
        {"id": "note", "header": "Note", "question": "Any note?", "required": false,
            "options": [{"label": "None"}]},
    ]));
    let mut scene = Scene::new(json!([request]), pending("user_input"));
    scene.write("pluto");
    scene.click("Next");
    scene.read();
    scene.click("Submit");
    let sent = scene.commands();
    assert_eq!(sent[0]["answers"], json!({"name": "pluto"}));
    scene.drop_connection();
    assert!(!scene.shows(LOST), "{:?}", scene.texts());
    scene.list_again(Some(("r", "user_input")));
    assert_eq!(scene.commands(), sent);
    // Refused, it is the owner's again, under another id.
    scene.refusal(&sent[0]);
    scene.click("Submit");
    let again = scene.commands();
    assert_eq!(again[0]["answers"], json!({"name": "pluto"}));
    assert_ne!(again[0]["commandId"], sent[0]["commandId"]);
}

/// The other server's thread and requests even have the same ids.
#[test]
fn another_server_gets_nothing_typed_for_the_last_one() {
    // Typed, then on its way.
    for sent in [false, true] {
        let mut scene = Scene::new(json!([secret(json!({}))]), json!([]));
        scene.fill("Paste the secret", "typed-here");
        if sent {
            scene.click("Save securely");
            assert_eq!(scene.requests().len(), 1);
        }
        scene.app().forget_server();
        assert!(!scene.app().secrets.holds_values());
        scene.open(json!([secret(json!({}))]), json!([]));
        scene.click("Save securely");
        assert_eq!(scene.requests(), []);
        scene.click("Decline");
        assert_eq!(scene.requests()[0].2["answer"], json!({"type": "decline"}));
    }
}

#[test]
fn another_server_waits_for_its_own_answers() {
    let mut scene = Scene::new(json!([link("pending")]), json!([]));
    scene.click("Decline");
    assert_eq!(scene.requests().len(), 1);
    scene.app().forget_server();
    scene.open(json!([link("pending")]), json!([]));
    scene.click("Decline");
    assert_eq!(scene.requests().len(), 1);

    // An answer on its way does not fill the other server's question.
    let question = |initial: &str| {
        json!([asked(
            json!([{"id": "name", "header": "Name", "options": [],
            "question": "Which name?", "initialAnswer": initial}])
        )])
    };
    let mut scene = Scene::new(question("first"), pending("user_input"));
    scene.click("Submit");
    assert_eq!(scene.commands().len(), 1);
    scene.app().forget_server();
    assert!(scene.app().composer.is_empty());
    scene.open(question("second"), pending("user_input"));
    scene.click("Submit");
    assert_eq!(scene.commands()[0]["answers"], json!({"name": "second"}));

    // Nor does an answer half typed, which waits for its own server; the
    // prompt stays in the composer.
    let question = json!([asked(json!([{"id": "q", "header": "Name", "options": [],
        "question": "Which name?"}]))]);
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.harness.run_steps(2);
    scene.show("t", question.clone(), pending("user_input"));
    scene.write("half");
    let first = std::mem::replace(
        &mut scene.app().connect.server,
        "http://127.0.0.1:2".to_owned(),
    );
    scene.app().forget_server();
    assert_eq!(scene.app().composer, PROMPT);
    scene.open(question.clone(), pending("user_input"));
    assert_eq!(scene.field(), "Type your answer");
    scene.click("Submit");
    assert!(scene.commands().is_empty());
    scene.app().connect.server = first;
    scene.app().forget_server();
    scene.open(question, pending("user_input"));
    assert_eq!(scene.field(), "half");
}

/// A pick waits a moment before it goes: the next request, whose question may
/// have the same id, is not answered by it.
#[test]
fn a_pick_does_not_answer_the_next_request() {
    let question = json!([{"id": "q", "header": "Tests", "question": "Which tests?",
        "required": false, "options": [{"label": "Unit"}]}]);
    let mut scene = Scene::new(json!([asked(question.clone())]), pending("user_input"));
    scene.click("Unit");
    let mut next = asked(question);
    next["id"] = json!("i2");
    next["requestId"] = json!("r2");
    let state = |id: &str, status: &str| {
        json!({"id": id, "kind": "user_input", "status": status, "createdAt": AT,
            "responseCapability": {"type": "live"}})
    };
    scene.update("turn-item.updated", next);
    scene.update("runtime-request.updated", state("r2", "pending"));
    scene.update("runtime-request.updated", state("r", "resolved"));
    std::thread::sleep(std::time::Duration::from_millis(250));
    scene.harness.run_steps(3);
    assert!(scene.commands().is_empty());

    // It is the one shown, and nothing is picked for it.
    scene.click("Submit");
    let command = &scene.commands()[0];
    assert_eq!(command["requestId"], "r2");
    assert_eq!(command["answers"], json!({}));
}

#[test]
fn an_unreadable_secret_request_can_only_be_declined() {
    let request = secret(json!({"fields": [{"label": "No name"}], "delivery": "file"}));
    let mut scene = Scene::new(json!([request]), json!([]));
    assert!(scene.shows("Pluto cannot read what this request asks for."));
    assert!(!scene.shows("Save securely"));
    // The agent's commands can read a value delivered as a file.
    assert!(!scene.shows("never shown to the agent"));
    scene.click("Decline");
    assert_eq!(scene.requests()[0].2["answer"], json!({"type": "decline"}));
}

fn asked(questions: Value) -> Value {
    item(
        "user_input_request",
        json!({"requestId": "r", "questions": questions}),
    )
}

#[test]
fn a_question_starts_from_its_initial_answer() {
    let request = asked(json!([
        {"id": "name", "header": "Name", "question": "Which name?", "options": [],
            "initialAnswer": "pluto "},
        {"id": "note", "header": "Note", "question": "Anything else?", "required": false,
            "options": [{"label": "No", "description": "Nothing", "preview": "+--+\n|ok|"}]},
    ]));
    let mut scene = Scene::new(json!([request]), pending("user_input"));
    assert_eq!(scene.field(), "pluto ");
    scene.click("Next");
    assert!(scene.shows("+--+\n|ok|"));
    assert!(scene.field().starts_with("Type your own answer"));
    // The second one is optional: it can be left as it is.
    scene.read();
    scene.click("Submit");
    let sent = scene.commands();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["type"], json!("runtime-request.respond"));
    assert_eq!(sent[0]["answers"], json!({"name": "pluto "}));
}

/// T3's `questionAnswerModel`: an answer that starts a run takes the agent picked meanwhile.
#[test]
fn an_answer_that_starts_a_run_takes_the_agent_picked() {
    let picks = |instance: &str| crate::model::ModelSelection {
        instance_id: instance.into(),
        model: "newer".into(),
        options: Some(json!([{"id": "effort", "value": "high"}])),
    };
    let choice = json!({"instanceId": "claude", "model": "newer",
        "options": [{"id": "effort", "value": "high"}]});
    for (capability, picked, wanted) in [
        ("message", Some("claude"), Some(&choice)),
        // The run goes on with the thread's own agent.
        ("message", Some("codex"), None),
        ("message", None, None),
        // The live turn takes the answer: it cannot change its agent.
        ("live", Some("claude"), None),
    ] {
        let mut request = pending("user_input");
        request[0]["responseCapability"] = json!({"type": capability});
        let asked = asked(
            json!([{"id": "name", "header": "Name", "question": "Which name?",
            "options": [], "initialAnswer": "pluto"}]),
        );
        let mut scene = Scene::new(json!([asked]), request);
        if let Some(instance) = picked {
            let app = scene.app();
            let key = app.composer_key(false);
            app.composer_selection.insert(key, picks(instance));
        }
        scene.click("Submit");
        let sent = scene.commands();
        assert_eq!(sent.len(), 1, "{capability} {picked:?}");
        assert_eq!(
            sent[0].get("modelSelection"),
            wanted,
            "{capability} {picked:?}"
        );
    }
}

/// The text a question starts from is no prompt: it goes with it.
#[test]
fn an_initial_answer_leaves_with_its_question() {
    let request = asked(
        json!([{"id": "name", "header": "Name", "question": "Which name?",
        "options": [], "initialAnswer": "pluto"}]),
    );
    let ended = json!({"id": "r", "kind": "user_input", "status": "resolved", "createdAt": AT,
        "responseCapability": {"type": "live"}});
    let mut scene = Scene::new(json!([request.clone()]), pending("user_input"));
    scene.click("Submit");
    let failed = scene.commands()[0]["commandId"]
        .as_str()
        .unwrap()
        .to_owned();
    // A failed answer is still there to send again.
    scene.receive(Event::Failed(Route::Command(failed), "Refused.".into()));
    assert_eq!(scene.field(), "pluto");
    scene.click("Submit");
    assert_eq!(scene.commands()[0]["answers"], json!({"name": "pluto"}));
    scene.update("runtime-request.updated", ended.clone());
    assert!(scene.app().composer.is_empty());

    // What the user wrote stays.
    let mut scene = Scene::new(json!([request]), pending("user_input"));
    scene.write("pluto, then");
    scene.update("runtime-request.updated", ended);
    assert_eq!(scene.app().composer, "pluto, then");
}

/// What the box shows is the answer: a text erased is not sent, and one whose
/// sending failed is still there.
#[test]
fn an_erased_answer_is_not_sent() {
    let request = asked(json!([
        {"id": "note", "header": "Note", "question": "Any note?", "required": false,
            "options": [{"label": "None"}]},
        {"id": "name", "header": "Name", "question": "Which name?", "options": []},
    ]));
    let mut scene = Scene::new(json!([request]), pending("user_input"));
    scene.write("too early");
    scene.click("Next");
    scene.write("pluto");
    // The arrow back is just before the button.
    let submit = scene.texts().into_iter().find(|(t, _)| t == "Submit");
    let submit = submit.unwrap().1;
    scene.click_at(egui::pos2(submit.left() - 28.0, submit.center().y));
    assert_eq!(scene.field(), "too early");
    scene.write("");
    scene.click("Next");
    assert_eq!(scene.field(), "pluto");
    scene.read();
    scene.click("Submit");
    let sent = scene.commands();
    assert_eq!(sent[0]["answers"], json!({"name": "pluto"}));
    scene.refusal(&sent[0]);
    assert_eq!(scene.field(), "pluto");

    // Once the question ends, an answer the server took is no prompt.
    scene.click("Submit");
    let again = scene.commands();
    assert_eq!(again[0]["answers"], sent[0]["answers"]);
    scene.receipt(&again[0]);
    scene.end_question();
    assert!(scene.app().composer.is_empty());
}

const PROMPT: &str = "Refactor the parser next";

/// A prompt waits in the composer when the question comes: it is neither the
/// answer nor lost, however the question ends.
#[test]
fn a_prompt_waits_while_a_question_is_answered() {
    let choice = json!({"id": "q", "header": "Tests", "question": "Which tests?",
        "allowCustomAnswer": false, "options": [{"label": "Unit"}, {"label": "Interface"}]});
    let with = |fields: Value| {
        let mut question = choice.clone();
        for (key, value) in fields.as_object().unwrap() {
            question[key] = value.clone();
        }
        question
    };
    let several = with(json!({"multiSelect": true}));
    let optional = with(json!({"required": false}));
    let text = json!({"id": "q", "header": "Name", "question": "Which name?", "options": []});
    let both = with(json!({"allowCustomAnswer": true, "multiSelect": true}));
    // What is picked, what is typed, and the answers sent, if any are.
    let cases = [
        (&several, &["Unit"][..], "", Some(json!({"q": ["Unit"]}))),
        (&optional, &[], "", Some(json!({}))),
        (&text, &[], "pluto", Some(json!({"q": "pluto"}))),
        (&both, &["Unit"], "", Some(json!({"q": ["Unit"]}))),
        // Put aside, or answered in another client.
        (&several, &[], "", None),
    ];
    for (question, picks, typed, answers) in cases {
        let mut scene = Scene::new(json!([]), json!([]));
        scene.app().composer = PROMPT.into();
        scene.harness.run_steps(2);
        assert_eq!(scene.field(), PROMPT);
        scene.ask(json!([question]));
        assert!(!scene.shows(PROMPT), "{question}: {:?}", scene.texts());
        for pick in picks {
            scene.click(pick);
        }
        if !typed.is_empty() {
            scene.write(typed);
        }
        if let Some(answers) = answers {
            scene.click("Submit");
            let sent = scene.commands();
            assert_eq!(sent.len(), 1, "{question}");
            assert_eq!(sent[0]["answers"], answers, "{question}");
        }
        scene.end_question();
        assert_eq!(scene.app().composer, PROMPT, "{question}");
        assert_eq!(scene.field(), PROMPT, "{question}");
    }
}

#[test]
fn a_waiting_prompt_is_not_an_answer() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.harness.run_steps(2);
    scene.ask(json!([{"id": "q", "header": "Name", "question": "Which name?", "options": []}]));
    scene.click("Submit");
    assert!(scene.commands().is_empty());
}

#[test]
fn an_initial_answer_shows_over_a_prompt() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.harness.run_steps(2);
    scene.ask(
        json!([{"id": "q", "header": "Name", "question": "Which name?", "options": [],
        "initialAnswer": "pluto"}]),
    );
    assert_eq!(scene.field(), "pluto");
    scene.click("Submit");
    assert_eq!(scene.commands()[0]["answers"], json!({"q": "pluto"}));
    scene.end_question();
    assert_eq!(scene.app().composer, PROMPT);
}

/// Two questions half answered, another thread, then back.
#[test]
fn an_answer_stays_with_its_question() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.harness.run_steps(2);
    scene.ask(json!([
        {"id": "a", "header": "A", "question": "First?", "options": []},
        {"id": "b", "header": "B", "question": "Second?", "options": []}]));
    scene.write("one");
    scene.click("Next");
    scene.write("two");

    scene.show("other", json!([]), json!([]));
    assert!(scene.app().composer.is_empty());
    assert!(!scene.shows("two"), "{:?}", scene.texts());
    scene.back();
    assert_eq!(scene.app().question_index, 1);
    assert_eq!(scene.field(), "two");
    scene.click("Submit");
    assert_eq!(
        scene.commands()[0]["answers"],
        json!({"a": "one", "b": "two"})
    );
    scene.end_question();
    assert_eq!(scene.app().composer, PROMPT);
}

/// What is typed right after an answer is the prompt's, without a click in its field.
#[test]
fn the_prompt_has_the_keyboard_again_after_a_question() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.ask(json!([{"id": "a", "header": "A", "question": "First?", "options": []}]));
    scene.write("one");
    scene.click("Submit");
    scene.end_question();
    scene.harness.event(egui::Event::Text("!".into()));
    scene.harness.run_steps(1);
    assert!(scene.app().composer.contains('!'));
}

/// An approval has the front while it waits, over a question half answered.
#[test]
fn an_approval_in_between_keeps_the_answers() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.ask(json!([
        {"id": "a", "header": "A", "question": "First?", "options": []},
        {"id": "b", "header": "B", "question": "Second?", "options": []}]));
    scene.write("one");
    scene.click("Next");
    // An approval waits for the end of the typing (`ui/typing_guard.rs`).
    scene.app().typing_guard.idle();
    let mut approval = item(
        "approval_request",
        json!({"requestId": "r2", "requestKind": "command", "prompt": "make audit"}),
    );
    approval["id"] = json!("i2");
    scene.update("turn-item.updated", approval);
    let state = |status: &str| {
        json!({"id": "r2", "kind": "command", "status": status, "createdAt": AT,
            "responseCapability": {"type": "live"}})
    };
    scene.update("runtime-request.updated", state("pending"));
    assert!(scene.shows("Command approval"));
    assert!(!scene.shows("one"));
    scene.update("runtime-request.updated", state("resolved"));
    scene.write("two");
    scene.click("Submit");
    let answers = &scene.commands()[0]["answers"];
    assert_eq!(*answers, json!({"a": "one", "b": "two"}));
    assert_eq!(scene.app().composer, PROMPT);
}

/// The program stops in the middle of an answer: the next run finds the
/// answer and the prompt, each in its place.
#[test]
fn a_restart_keeps_the_answer_and_the_prompt_apart() {
    let folder = std::env::temp_dir().join(format!("pluto-answers-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let settings = folder.join("settings.json");
    let question = json!([{"id": "q", "header": "Name", "question": "Which name?",
        "options": []}]);
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.ask(question.clone());
    scene.write("half a na");
    scene.app().client_settings_path = Some(settings.clone());
    let (path, text) = scene.app().drafts_text().unwrap();
    std::fs::write(path, text).unwrap();

    let mut next = Scene::new(json!([asked(question)]), pending("user_input"));
    next.show("other", json!([]), json!([]));
    let saved = crate::ui::drafts::saved(Some(&settings));
    next.app().drafts = crate::ui::drafts::Drafts::read(&saved);
    next.back();
    assert_eq!(next.field(), "half a na");
    assert_eq!(next.app().composer, PROMPT);
    std::fs::remove_dir_all(folder).unwrap();
}

/// `refuseRestoreDuringQuestion`: the prompt is out of sight, so the stash
/// neither takes it nor adds to it.
#[test]
fn the_stash_waits_for_the_question() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.app().composer = PROMPT.into();
    scene.ask(json!([{"id": "q", "header": "Name", "question": "Which name?", "options": []}]));
    scene.app().stash_shortcut();
    scene.harness.run_steps(2);
    assert!(scene.shows("Answer the agent's question to use the stash."));
    assert_eq!(scene.app().composer, PROMPT);
    scene.end_question();
    scene.app().stash_shortcut();
    assert!(scene.app().composer.is_empty());
}

/// Answered, then another thread before the server says so.
#[test]
fn an_answered_question_is_not_asked_again() {
    let mut scene = Scene::new(json!([]), json!([]));
    scene.ask(
        json!([{"id": "q", "header": "Tests", "question": "Which tests?",
        "multiSelect": true, "options": [{"label": "Unit"}]}]),
    );
    scene.click("Unit");
    scene.click("Submit");
    let sent = scene.commands();
    assert_eq!(sent.len(), 1);
    scene.show("other", json!([]), json!([]));
    scene.back();
    assert!(scene.shows("Submitting..."), "{:?}", scene.texts());

    // Refused, it can be sent again as it was.
    scene.refusal(&sent[0]);
    scene.click("Submit");
    let again = scene.commands();
    assert_eq!(again[0]["answers"], json!({"q": ["Unit"]}));

    // Taken, it is not offered while the thread still shows it as pending.
    scene.show("other", json!([]), json!([]));
    scene.receipt(&again[0]);
    scene.back();
    assert!(scene.shows("Submitting..."), "{:?}", scene.texts());
    scene.end_question();
    assert!(!scene.shows("Which tests?"));
}

/// A question answered in another client while text was typed for it.
#[test]
fn typed_text_outlives_its_question() {
    for away in [false, true] {
        let mut scene = Scene::new(json!([]), json!([]));
        scene.app().composer = PROMPT.into();
        scene.harness.run_steps(2);
        scene.ask(
            json!([{"id": "q", "header": "Name", "question": "Which name?",
            "options": []}]),
        );
        scene.write("half a na");
        if away {
            scene.show("other", json!([]), json!([]));
            assert!(scene.app().composer.is_empty());
            scene.show("t", json!([]), json!([question_is("resolved")]));
        } else {
            scene.end_question();
        }
        assert_eq!(scene.app().composer, format!("{PROMPT}\n\nhalf a na"));
    }
}

/// `carryDisplacedCustomAnswerIntoPrompt`: an option takes the place of the
/// text typed for the question, which returns once the question is answered.
#[test]
fn text_an_option_replaces_returns_to_the_composer() {
    // Then sent, or typed again and sent: it is the answer, and does not return.
    for typed_again in [false, true] {
        let mut scene = Scene::new(json!([]), json!([]));
        scene.app().composer = PROMPT.into();
        scene.harness.run_steps(2);
        scene.ask(
            json!([{"id": "q", "header": "Tests", "question": "Which tests?",
            "multiSelect": true, "options": [{"label": "Unit"}, {"label": "Interface"}]}]),
        );
        scene.write("neither");
        scene.click("Unit");
        assert!(scene.shows("Your typed text was set aside"));
        assert!(scene.field().starts_with("Type your own answer"));
        if typed_again {
            scene.write("neither");
        }
        scene.click("Submit");
        let answer = if typed_again {
            json!("neither")
        } else {
            json!(["Unit"])
        };
        let sent = scene.commands();
        assert_eq!(sent[0]["answers"], json!({"q": answer}));
        // The receipt may come after the thread's news.
        scene.end_question();
        scene.receipt(&sent[0]);
        let left = if typed_again {
            PROMPT.to_owned()
        } else {
            format!("{PROMPT}\n\nneither")
        };
        assert_eq!(scene.app().composer, left);
    }
}

/// Checking nothing is an answer to T3's servers since 0.1.12. An older one,
/// or one that does not say what it is, may refuse it.
#[test]
fn nothing_checked_is_sent_only_where_the_server_takes_it() {
    for (version, taken) in [
        (json!(null), false),
        (json!(""), false),
        (json!("later"), false),
        (json!("0.1.0"), false),
        (json!("0.1.12-nightly.3"), false),
        (json!("0.1.17"), true),
        (json!("1.0.0"), true),
    ] {
        let mut scene = Scene::new(json!([]), json!([]));
        scene.app().state.config["environment"] = json!({"serverVersion": version});
        scene.ask(
            json!([{"id": "q", "header": "Tests", "question": "Which tests?",
            "multiSelect": true, "options": [{"label": "Unit"}]}]),
        );
        scene.click("Submit");
        let sent = scene.commands();
        let answers = sent.first().map(|command| &command["answers"]);
        let expected = json!({"q": []});
        assert_eq!(answers, taken.then_some(&expected), "{version}");
    }
}

#[test]
fn a_question_waits_for_its_minimum() {
    let request = asked(
        json!([{"id": "q", "header": "Tests", "question": "Which tests?",
        "multiSelect": true, "minSelections": 2, "required": true,
        "options": [{"label": "Unit"}, {"label": "Interface"}]}]),
    );
    let mut scene = Scene::new(json!([request]), pending("user_input"));
    assert!(scene.shows("Select at least 2 options."));
    scene.click("Unit");
    scene.click("Submit");
    assert!(scene.commands().is_empty());
    scene.click("Interface");
    scene.click("Submit");
    assert_eq!(
        scene.commands()[0]["answers"],
        json!({"q": ["Unit", "Interface"]})
    );
}

/// A question the client cannot read holds the composer: it says so, and can
/// be put aside when the agent does not wait for it.
#[test]
fn an_unreadable_question_is_shown() {
    let mut request = asked(json!("later"));
    request["responseMode"] = json!("message");
    let mut scene = Scene::new(json!([request]), pending("user_input"));
    let shown = scene.texts();
    let notice = shown
        .iter()
        .find(|(text, _)| text.starts_with("Pluto cannot read this question."))
        .expect("the question is not shown");
    // The dismiss button ends the banner's first line.
    let surface = scene.app().composer_rect.unwrap();
    let dismiss = egui::pos2(surface.right() - 22.0 - 4.0 - 12.0, notice.1.center().y);
    scene.click_at(dismiss);
    let sent = scene.commands();
    assert_eq!(sent[0]["type"], json!("thread.user-input.dismiss"));
    assert_eq!(sent[0]["requestId"], json!("r"));
}

#[test]
fn an_approval_is_readable_in_full() {
    let command: Vec<String> = (1..=60).map(|line| format!("step-{line} --run")).collect();
    let request = item(
        "approval_request",
        json!({"requestId": "r", "requestKind": "command", "prompt": command.join("\n"),
            "reason": "The release needs it", "fullAccessOverride": "provider_check"}),
    );
    let mut scene = Scene::new(json!([request]), pending("command"));
    let shown = scene.texts();
    // Every line is laid out, unlike in the timeline's one-line row.
    let whole = |(text, rect): &(String, egui::Rect)| {
        text.ends_with("step-60 --run") && rect.height() >= 60.0 * 16.0
    };
    assert!(shown.iter().any(whole), "the command is cut: {shown:?}");
    assert!(scene.shows("The release needs it"));
    assert!(scene.shows("Why am I being asked this?"));
    // The end is under the banner's edge: the wheel brings it up.
    let composer = scene.app().composer_rect.unwrap();
    let last = |scene: &Scene| {
        let texts = scene.texts();
        let found = texts.iter().find(|(t, _)| t.contains("safety checks"));
        found.unwrap().1.bottom()
    };
    assert!(last(&scene) > composer.top());
    let over = egui::pos2(composer.center().x - 100.0, composer.top() - 60.0);
    scene.harness.event(egui::Event::PointerMoved(over));
    for _ in 0..12 {
        scene.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -300.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        scene.harness.run_steps(8);
    }
    assert!(
        last(&scene) <= composer.top(),
        "{} {composer}",
        last(&scene)
    );
    scene.click("Approve");
    assert_eq!(scene.commands()[0]["decision"], json!("accept"));
}

/// `ApprovalText.tsx`: a character that would not show is named, in all that
/// the approval says.
#[test]
fn an_approval_names_what_would_not_show() {
    let shown = |fields: Value| {
        let mut request = item(
            "approval_request",
            json!({"requestId": "r", "requestKind": "command"}),
        );
        for (key, value) in fields.as_object().unwrap() {
            request[key] = value.clone();
        }
        Scene::new(json!([request]), pending("command"))
    };
    for (command, readable) in [
        ("rm -rf /srv/\u{200b}build", "rm -rf /srv/U+200Bbuild"),
        ("rm -rf /srv/\u{202e}build", "rm -rf /srv/U+202Ebuild"),
        ("rm -rf /srv\rbuild", "rm -rf /srv\\rbuild"),
        ("printf \u{1b}[2J\u{8}\u{0}", "printf \\e[2J\\bU+0000"),
    ] {
        let scene = shown(json!({"prompt": command}));
        assert!(scene.shows(readable), "{command:?}: {:?}", scene.texts());
    }
    let scene = shown(json!({"prompt": "Push?", "reason": "Needed\u{2066} now",
        "pushHooks": {"branch": "ma\u{200d}in", "files": ["a\u{feff}b"],
            "commands": [{"name": "au\u{ad}dit", "command": "make\u{2028}audit"}]}}));
    for readable in [
        "NeededU+2066 now",
        "maU+200Din",
        "aU+FEFFb",
        "auU+00ADdit",
        "makeU+2028audit",
    ] {
        assert!(scene.shows(readable), "{readable}: {:?}", scene.texts());
    }
    // Lines, tabs and emoji show.
    let plain = "echo '⚠\u{fe0f} 1\u{fe0f}\u{20e3} 👩\u{200d}🔧 👍🏽'\n\tdone";
    let scene = shown(json!({"prompt": plain}));
    assert!(scene.shows(plain), "{:?}", scene.texts());
}

/// A thread whose composer is not drawn, after one whose approval scrolls.
#[test]
fn a_request_left_behind_does_not_hold_the_wheel() {
    let command: Vec<String> = (1..=60).map(|line| format!("step-{line} --run")).collect();
    let request = item(
        "approval_request",
        json!({"requestId": "r", "requestKind": "command", "prompt": command.join("\n")}),
    );
    let mut scene = Scene::new(json!([request]), pending("command"));
    assert!(scene.app().request_scroll.is_some());
    let mut subagent = row("other");
    subagent["creationSource"] = json!("provider");
    subagent["lineage"] = json!({"parentThreadId": "t", "relationshipToParent": "subagent"});
    let event = json!({"kind": "thread.updated", "sequence": 2, "location": "active",
        "thread": subagent});
    scene.receive(Event::Data(Route::Shell, event));
    scene.show("other", json!([]), json!([]));
    assert!(scene.app().request_scroll.is_none());
}

#[test]
fn a_push_approval_shows_its_hooks_and_what_always_covers() {
    let request = item(
        "approval_request",
        json!({"requestId": "r", "requestKind": "command", "prompt": "Push?",
            "pushHooks": {"branch": "release", "files": [".husky/pre-push"],
                "commands": [{"name": "audit", "command": "make audit"}]},
            "options": [{"decision": "decline", "label": "Decline"},
                {"decision": "accept", "label": "Run hooks"},
                {"decision": "acceptAlways", "label": "Always", "scope": "project"}]}),
    );
    let mut scene = Scene::new(json!([request]), pending("command"));
    for text in [
        "Push hooks approval",
        "Run this repository's push hooks?",
        "release",
        ".husky/pre-push",
        "audit",
        "make audit",
    ] {
        assert!(scene.shows(text), "{text}: {:?}", scene.texts());
    }
    scene.app().open_menu = Some("approval-more".into());
    scene.harness.run_steps(3);
    assert!(scene.shows("Always allow in this project"));
}
