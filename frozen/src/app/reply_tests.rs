//! Whatever the server answers goes to the thread that asked, and a key pressed elsewhere never
//! answers an agent. A fake connection keeps what the client sends.

use std::sync::mpsc;

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};

use super::{App, Options};
use crate::protocol::{Action, Connection, Event, Route};
use crate::ui::attachments::{Attached, ComposerFile, FileSource};

mod activity_widths;
mod agents_pages;
mod announcements;
mod chats;
mod command_outputs;
mod deleted_threads;
mod effort_choice;
mod fallback_model;
mod files_and_connections;
mod files_being_read;
mod folded_composer;
mod frame_rate;
mod growing_answers;
mod large_images;
mod local_servers;
mod lost_server;
mod merged_lists;
mod opened_at_prompt;
mod outside_the_draw;
mod pasted_keys;
mod queued_edits;
mod read_only_files;
mod recent_threads;
mod refusals;
mod remote_tasks;
mod rewinds;
mod rewound_files;
mod said_in_a_turn;
mod second_presses;
mod sent_and_next;
mod side_by_side;
mod side_chats;
mod subagent_cards;
mod subagents_page;
mod terminal_keys;
mod terminal_writes;
mod tool_calls;
mod typeset_answers;
mod visits;
mod waiting;
mod window_parts;
mod work_locally;
mod work_locally_files;
mod workflow_opening;

const AT: &str = "2026-12-24T10:00:00.000Z";
const NONE: egui::Modifiers = egui::Modifiers::NONE;

/// The window on the thread `a`, with the thread `b` beside it in the list.
struct Desk {
    harness: Harness<'static, App>,
    actions: mpsc::Receiver<Action>,
    events: mpsc::SyncSender<Event>,
    /// The last event of a thread.
    sequence: u64,
}

impl Desk {
    fn new() -> Self {
        Self::by_steps_of(0.25)
    }

    /// A window whose frames are `seconds` apart.
    fn by_steps_of(seconds: f32) -> Self {
        let mut harness = Harness::builder()
            .with_step_dt(seconds)
            .with_size(egui::vec2(1440.0, 900.0))
            .build_eframe(|cc| {
                App::new(
                    cc,
                    Options {
                        server: None,
                        token: None,
                        client_settings_path: None,
                        block_turn_starts: false,
                    },
                )
            });
        // An address nothing answers at, for a reconnection the app starts.
        harness.state_mut().connect.server = "http://127.0.0.1:1".into();
        let (_, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        let mut desk = Self {
            harness,
            actions,
            events,
            sequence: 1,
        };
        desk.connect();
        desk.load();
        desk.open("b", json!({}));
        desk.open("a", json!({}));
        // The server looked for the agents' skills in the project's folder.
        desk.app().workspace_catalogs_answered();
        desk.sent();
        desk
    }

    /// The server's config and its two threads.
    fn load(&mut self) {
        let config = json!({"type": "snapshot", "config": {"settings": {}, "threadFind": true,
            "providers": [{"instanceId": "codex", "driver": "codex", "displayName": "Codex",
                "enabled": true, "status": "ready", "models": [{"slug": "gpt", "name": "GPT"}]}]}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [row("a"), row("b")]}});
        self.app()
            .load_offline(&config, &shell)
            .expect("the shell loads");
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    fn connect(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.app().use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
    }

    fn drop_connection(&mut self) {
        self.receive(Event::Disconnected("gone".into()));
        assert!(!self.app().connected());
        self.connect();
        self.steps(3);
    }

    /// The new connection tells the whole list of threads; the thread `a` still asks `r`, or not.
    fn list_again(&mut self, asks: bool) {
        let mut a = row("a");
        if asks {
            a["pendingRuntimeRequest"] = json!({"id": "r", "kind": "user_input", "createdAt": AT});
        }
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [a, row("b")]}});
        self.receive(Event::Data(Route::Shell, shell));
    }

    /// Opens a thread, whose projection the server sends with `fields`.
    fn open(&mut self, id: &str, fields: Value) {
        self.app().select_thread(Some(id.into()));
        let mut projection = json!({"thread": {"id": id}});
        for (key, value) in fields.as_object().expect("fields") {
            projection[key] = value.clone();
        }
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection});
        self.receive(Event::Data(Route::Thread(id.into()), snapshot));
    }

    fn select(&mut self, id: &str) {
        self.app().select_thread(Some(id.into()));
        self.steps(3);
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.steps(3);
    }

    fn update(&mut self, kind: &str, payload: Value) {
        self.update_of("a", kind, payload);
    }

    fn update_of(&mut self, thread: &str, kind: &str, payload: Value) {
        self.sequence += 1;
        let event = json!({"kind": "event", "sequence": self.sequence,
            "event": {"type": kind, "threadId": thread, "occurredAt": AT, "payload": payload}});
        self.receive(Event::Data(Route::Thread(thread.into()), event));
    }

    /// An agent asks `question` in the thread `a`.
    fn ask(&mut self, asked: Value) {
        self.update(
            "turn-item.updated",
            json!({"id": "i", "threadId": "a", "type": "user_input_request", "ordinal": 1,
                "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": "r",
                "questions": [asked]}),
        );
        self.question_is("pending");
    }

    fn question_is(&mut self, status: &str) {
        self.update("runtime-request.updated", question(status));
    }

    fn steps(&mut self, count: usize) {
        self.harness.run_steps(count);
    }

    /// The time to read what just came: what asks something takes no press before
    /// (`request_wait.rs`).
    fn read(&mut self) {
        // The frame that shows it.
        self.steps(1);
        let came = self.harness.ctx.input(|i| i.time);
        while self.harness.ctx.input(|i| i.time) <= came + crate::ui::request_wait::WAIT {
            self.steps(1);
        }
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        for pressed in [true, false] {
            self.harness.event(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
        self.steps(2);
    }

    /// Types a character, as a keyboard does: its key, then its text.
    fn type_digit(&mut self, digit: usize) {
        let key = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3][digit - 1];
        self.harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: NONE,
        });
        self.harness.event(egui::Event::Text(digit.to_string()));
        self.steps(2);
    }

    /// Past the 200 ms a pick waits before it goes.
    fn wait_for_a_pick(&mut self) {
        std::thread::sleep(std::time::Duration::from_millis(220));
        self.steps(3);
    }

    fn texts(&self) -> Vec<(String, egui::Rect)> {
        crate::ui::changed_files::tests::shown_texts(&self.harness)
    }

    fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(wanted))
    }

    /// Saves a picture of the window in the folder that `PLUTO_SETTINGS_SNAPSHOT_DIR` names, for
    /// whoever wants to look at it.
    fn picture(&mut self, name: &str) {
        self.harness.event(egui::Event::PointerGone);
        self.steps(2);
        assert!(!self.shows("widget ID"), "{name}: {:?}", self.texts());
        let Ok(folder) = std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR") else {
            return;
        };
        let width = self.harness.ctx.content_rect().width();
        let file = std::path::Path::new(&folder).join(format!("{name}-{width}.png"));
        let picture = self.harness.render().expect("the picture");
        picture.save(file).expect("the file");
    }

    fn click(&mut self, label: &str) {
        let texts = self.texts();
        let Some((_, rect)) = texts.iter().rev().find(|(text, _)| text == label) else {
            panic!("{label:?} is not shown: {texts:?}");
        };
        self.click_at(rect.center());
    }

    fn click_at(&mut self, pos: egui::Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NONE,
            });
        }
        self.steps(2);
    }

    /// Puts the caret in the composer.
    fn click_composer(&mut self) {
        let rect = self.app().composer_rect.expect("the composer is drawn");
        self.click_at(rect.min + egui::vec2(37.0, 25.0));
    }

    /// Writes `text` in the open composer and sends it.
    fn send(&mut self, text: &str) {
        self.app().composer = text.into();
        self.steps(2);
        self.click_composer();
        self.key(egui::Key::Enter, NONE);
    }

    /// What left since the last call. Not the favicons' requests: what is known of those is the
    /// whole process's, and so depends on the tests that ran before.
    fn sent(&mut self) -> Vec<Action> {
        let favicon = |action: &Action| matches!(action, Action::Request { key, .. } if key.starts_with("favicon:"));
        self.actions
            .try_iter()
            .filter(|action| !favicon(action))
            .collect()
    }

    fn commands(&mut self) -> Vec<Value> {
        self.sent()
            .into_iter()
            .filter_map(|action| match action {
                Action::Dispatch(command) => Some(command),
                _ => None,
            })
            .collect()
    }

    /// The commands of a type since the last call.
    fn commands_of(&mut self, kind: &str) -> Vec<Value> {
        let mut commands = self.commands();
        commands.retain(|command| command["type"] == kind);
        commands
    }

    fn requests(&mut self) -> Vec<(String, &'static str, Value)> {
        self.sent()
            .into_iter()
            .filter_map(|action| match action {
                Action::Request {
                    key,
                    method,
                    payload,
                } => Some((key, method, payload)),
                _ => None,
            })
            .collect()
    }

    fn answer(&mut self, command: &Value, refusal: Option<&str>) {
        let id = command["commandId"].as_str().expect("an id").to_owned();
        let route = Route::Command(id);
        self.receive(match refusal {
            Some(message) => Event::Failed(route, message.into()),
            None => Event::Data(route, json!({})),
        });
    }

    /// The threads whose stream was asked for or given up since the last call.
    fn subscriptions(&mut self) -> Vec<String> {
        self.sent()
            .into_iter()
            .filter_map(|action| match action {
                Action::Select(id) => Some(format!("select {}", id.unwrap_or_default())),
                Action::Follow(id) => Some(format!("follow {id}")),
                Action::Unfollow(id) => Some(format!("unfollow {id}")),
                _ => None,
            })
            .collect()
    }

    /// Opens `thread` and asks "Edit from here" on its second message.
    fn ask_rewind(&mut self, thread: &str) {
        self.open(thread, two_turns(thread));
        self.app().request_rewind(&second_message(thread));
        self.steps(2);
    }

    /// The server takes the rewind that `command` asks for, then does it.
    fn rewound(&mut self, command: &Value) {
        self.answer(command, None);
        self.roll_back_last_turn(command["threadId"].as_str().expect("a thread"));
    }

    /// The rewind of `thread` to between its `two_turns` is over.
    fn roll_back_last_turn(&mut self, thread: &str) {
        let mut run = two_turns(thread)["runs"][1].take();
        run["status"] = json!("rolled_back");
        self.update_of(thread, "run.updated", run);
    }

    /// Answers the question "Which name?" with `text`; the command that left.
    fn answer_name(&mut self, text: &str) -> Value {
        self.ask(name());
        self.click_composer();
        self.harness.event(egui::Event::Text(text.into()));
        self.steps(2);
        self.click("Submit");
        let mut sent = self.commands_of("runtime-request.respond");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["answers"], json!({"q": text}));
        sent.remove(0)
    }

    /// The program stops as it is, and starts again on the thread `b`.
    fn restart(mut self) -> Self {
        let folder = std::env::temp_dir().join(format!("pluto-reply-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let settings = folder.join("settings.json");
        self.app().client_settings_path = Some(settings.clone());
        let (path, text) = self.app().drafts_text().expect("a path");
        std::fs::write(path, text).expect("the drafts are written");
        self.app().client_settings_path = None;
        let mut next = Self::new();
        next.select("b");
        let saved = crate::ui::drafts::saved(Some(&settings));
        next.app().drafts = crate::ui::drafts::Drafts::read(&saved);
        std::fs::remove_dir_all(folder).expect("the folder goes");
        next
    }

    /// Drags the row that reads `label` onto the composer.
    fn drag_to_composer(&mut self, label: &str) {
        let texts = self.texts();
        let row = texts.iter().find(|(text, _)| text == label);
        let from = row.expect("the row is shown").1.center();
        let composer = self.app().composer_rect.expect("the composer is drawn");
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        };
        self.harness.event(egui::Event::PointerMoved(from));
        self.steps(1);
        self.harness.event(button(from, true));
        self.steps(1);
        for step in 1..=8 {
            let at = from.lerp(composer.center(), step as f32 / 8.0);
            self.harness.event(egui::Event::PointerMoved(at));
            self.steps(1);
        }
        self.harness.event(button(composer.center(), false));
        self.steps(3);
    }

    /// Attaches a file to the open composer; the key of its upload's request.
    fn attach(&mut self, name: &str) -> String {
        push(&self.app().incoming_images.clone(), name);
        self.steps(2);
        let requests = self.requests();
        let upload = requests
            .into_iter()
            .find(|(_, method, _)| *method == "attachments.createUploadUrl");
        upload.expect("the file's upload is asked for").0
    }
}

/// The projection of `thread` after two turns: "Edit from here" may go back to between them.
fn two_turns(thread: &str) -> Value {
    let run = |id: &str, ordinal: u64| {
        json!({"id": id, "threadId": thread, "ordinal": ordinal, "status": "completed",
            "startedAt": AT})
    };
    let checkpoint = |id: &str, run: Option<&str>, ordinal: u64| {
        json!({"id": id, "scopeId": "s", "runId": run, "nodeId": "n",
            "ordinalWithinScope": ordinal, "appRunOrdinal": ordinal, "ref": "x",
            "status": "ready", "files": [], "capturedAt": AT})
    };
    json!({"runs": [run("r1", 1), run("r2", 2)],
        "checkpointScopes": [{"id": "s"}],
        "checkpoints": [checkpoint("start", None, 0), checkpoint("c1", Some("r1"), 1)]})
}

/// The message of `thread` that began its second turn.
fn second_message(thread: &str) -> crate::timeline::Message {
    crate::timeline::Message {
        role: "user".into(),
        text: format!("prompt of {thread}"),
        run_id: Some("r2".into()),
        input_intent: Some("turn_start".into()),
        ..Default::default()
    }
}

fn row(id: &str) -> Value {
    json!({"id": id, "projectId": "p", "title": format!("Thread {id}"), "createdAt": AT,
        "updatedAt": AT, "modelSelection": {"instanceId": "codex", "model": "gpt"},
        "runtimeMode": "full-access", "interactionMode": "default"})
}

/// The state of the request `r`, whose question an agent asks.
fn question(status: &str) -> Value {
    json!({"id": "r", "kind": "user_input", "status": status, "createdAt": AT,
        "responseCapability": {"type": "live"}})
}

/// Which tests to run, by choice only: no text can answer it.
fn choice() -> Value {
    json!({"id": "q", "header": "Tests", "question": "Which tests?", "allowCustomAnswer": false,
        "options": [{"label": "Unit"}, {"label": "Interface"}]})
}

fn name() -> Value {
    json!({"id": "q", "header": "Name", "question": "Which name?", "options": []})
}

/// A file read off the interface's thread reaches the composer it was read for.
fn push(incoming: &crate::ui::attachments::Incoming, name: &str) {
    incoming
        .lock()
        .expect("the queue")
        .push(Ok(Attached::File(ComposerFile {
            id: format!("id-{name}"),
            name: name.into(),
            mime_type: "text/plain".into(),
            size: 3,
            source: FileSource::Pasted(std::sync::Arc::from(&b"abc"[..])),
            upload: None,
        })));
}

#[test]
fn a_digit_typed_in_the_terminal_answers_nobody() {
    let mut desk = Desk::new();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    assert!(desk.app().terminal_focused());
    desk.ask(choice());
    desk.type_digit(1);
    desk.wait_for_a_pick();
    let sent = desk.sent();
    let written = sent.iter().any(|action| {
        matches!(action, Action::Request { method: "terminal.write", payload, .. }
            if payload["data"] == "1")
    });
    assert!(written, "the terminal keeps its key");
    let answered = sent.iter().any(|action| {
        matches!(action, Action::Dispatch(command) if command["type"] == "runtime-request.respond")
    });
    assert!(!answered, "the agent was answered");
}

/// A field, a dialog without one, and a menu.
#[test]
fn a_digit_typed_anywhere_else_answers_nobody() {
    let mut answers = Vec::new();
    for elsewhere in ["search", "dialog", "menu"] {
        let mut desk = Desk::new();
        desk.ask(choice());
        match elsewhere {
            "search" => desk.app().open_thread_find(),
            "dialog" => {
                desk.app().rewind = Some(crate::ui::rewind::Rewind::Confirm {
                    thread: "a".into(),
                    checkpoint: "c".into(),
                    scope: "s".into(),
                    folder: crate::ui::rewind::TaskFolder::Known(Ok(None)),
                    prompt: "".into(),
                });
            }
            _ => {
                let menu = crate::ui::context_menu::State::new(egui::pos2(500.0, 200.0));
                desk.app().text_menu = Some((menu, None, false));
            }
        }
        desk.steps(3);
        desk.type_digit(1);
        desk.wait_for_a_pick();
        let answered = desk.commands_of("runtime-request.respond").len();
        answers.push((elsewhere, answered));
    }
    assert_eq!(answers, [("search", 0), ("dialog", 0), ("menu", 0)]);
}

/// With nothing else to take it, the key picks its option; held with a modifier it is a
/// shortcut, and repeated it is the same press.
#[test]
fn a_digit_answers_the_question_in_front() {
    let mut desk = Desk::new();
    desk.ask(choice());
    desk.key(egui::Key::Num1, egui::Modifiers::ALT);
    desk.key(egui::Key::Num1, egui::Modifiers::COMMAND);
    desk.key(egui::Key::Num3, NONE);
    desk.wait_for_a_pick();
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 0);
    desk.type_digit(2);
    desk.wait_for_a_pick();
    let sent = desk.commands_of("runtime-request.respond");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["answers"], json!({"q": "Interface"}));

    // An open search that has not the caret leaves the keys alone.
    let mut desk = Desk::new();
    desk.ask(choice());
    desk.app().open_thread_find();
    desk.steps(3);
    desk.click("Which tests?");
    desk.type_digit(1);
    desk.wait_for_a_pick();
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 1);

    let mut desk = Desk::new();
    let mut several = choice();
    several["multiSelect"] = json!(true);
    desk.ask(several);
    desk.read();
    for repeat in [false, true, true, true] {
        desk.harness.event(egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: NONE,
        });
        desk.steps(1);
    }
    desk.click("Submit");
    let sent = desk.commands_of("runtime-request.respond");
    assert_eq!(sent[0]["answers"], json!({"q": ["Unit"]}));
}

/// A question's field has the focus as soon as it shows. There a digit is typed, and Alt picks,
/// as the options then say (`ComposerPendingUserInputPanel`).
#[test]
fn alt_and_a_digit_answer_from_the_answers_field() {
    let ask = || {
        let mut asked = choice();
        asked["allowCustomAnswer"] = json!(true);
        let mut desk = Desk::new();
        desk.ask(asked);
        desk.click_composer();
        desk
    };

    // The platform sends the character too, and the place of the key counts: here the second
    // of a layout that types `-` there.
    let mut desk = ask();
    // Both in the same frame, as the platform gives them.
    desk.harness.input_mut().events.extend([
        egui::Event::Key {
            key: egui::Key::Minus,
            physical_key: Some(egui::Key::Num2),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        },
        egui::Event::Text("-".into()),
    ]);
    desk.steps(1);
    desk.wait_for_a_pick();
    let sent = desk.commands_of("runtime-request.respond");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["answers"], json!({"q": "Interface"}));

    let mut desk = ask();
    assert!(desk.shows("Alt+1") && desk.shows("Alt+2"));
    desk.harness.ctx.memory_mut(|m| m.stop_text_input());
    desk.steps(2);
    assert!(!desk.shows("Alt+"), "a digit alone picks again");
    desk.click_composer();
    // Alt with another modifier is someone else's shortcut.
    for more in [egui::Modifiers::SHIFT, egui::Modifiers::COMMAND] {
        desk.key(egui::Key::Num1, egui::Modifiers::ALT | more);
    }
    desk.type_digit(1);
    desk.wait_for_a_pick();
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 0);
    desk.click("Submit");
    let sent = desk.commands_of("runtime-request.respond");
    assert_eq!(sent[0]["answers"], json!({"q": "1"}), "a digit is typed");
}

/// The key a question takes is not read again by what is drawn after it.
#[test]
fn a_digit_a_question_takes_is_consumed() {
    let mut desk = Desk::new();
    desk.ask(choice());
    desk.harness.event(egui::Event::Key {
        key: egui::Key::Num1,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    });
    desk.steps(1);
    let left = desk.harness.ctx.input(|i| i.key_pressed(egui::Key::Num1));
    assert!(!left);
}

/// Home and End typed in the terminal move its caret, not the timeline.
#[test]
fn the_terminal_keeps_the_keys_that_page_the_timeline() {
    let mut desk = Desk::new();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    desk.sent();
    desk.key(egui::Key::Home, NONE);
    let written = desk
        .requests()
        .into_iter()
        .any(|(_, method, _)| method == "terminal.write");
    assert!(written);
}

#[test]
fn a_refused_message_says_which_thread_has_it_back() {
    let mut desk = Desk::new();
    desk.send("for a");
    let sent = desk.commands_of("message.dispatch");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["threadId"], "a");
    desk.select("b");
    desk.app().composer = "for b".into();
    desk.answer(&sent[0], Some("Refused."));
    assert_eq!(desk.app().composer, "for b");
    // The composer in sight is `b`'s: the notice names the other one.
    assert!(!desk.shows("Your text is back in the composer."));
    assert!(desk.shows("Refused."));
    assert!(
        desk.shows("Your text is back in “Thread a”."),
        "{:?}",
        desk.texts()
    );
    desk.click("Open thread");
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    assert_eq!(desk.app().composer, "for a");
}

/// The connection drops with a message on its way: the same one goes again once it is back. Only
/// the server's refusal gives it back, and the notice says which composer has it.
#[test]
fn a_message_the_connection_took_away_says_where_it_is() {
    let mut desk = Desk::new();
    desk.send("for a");
    let sent = desk.commands_of("message.dispatch");
    desk.select("b");
    desk.drop_connection();
    assert_eq!(desk.commands_of("message.dispatch"), sent);
    assert!(!desk.shows("Your text is back"), "{:?}", desk.texts());
    desk.answer(&sent[0], Some("Refused."));
    assert!(!desk.shows("your message is back in the composer"));
    assert!(
        desk.shows("Your text is back in “Thread a”."),
        "{:?}",
        desk.texts()
    );
    desk.select("a");
    assert_eq!(desk.app().composer, "for a");
}

/// The upload's address comes while another thread is open, then its end: the file is the
/// first thread's, and its message can go.
#[test]
fn a_file_uploads_while_another_thread_is_open() {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}", server.local_addr().expect("an address"));
    std::thread::spawn(move || {
        let (mut stream, _) = server.accept().expect("the upload");
        let mut read = Vec::new();
        let mut buffer = [0; 1024];
        while !read.ends_with(b"abc") {
            let count = stream.read(&mut buffer).expect("the bytes");
            read.extend_from_slice(&buffer[..count]);
        }
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").expect("the answer");
    });
    let mut desk = Desk::new();
    desk.app().connect.server = address;
    let key = desk.attach("notes.txt");
    let failing = desk.attach("refused.txt");
    let unreadable = desk.attach("odd.txt");
    desk.select("b");
    let target = json!({"attachmentId": "stored", "relativeUrl": "/upload"});
    desk.receive(Event::Data(Route::Rpc(key), target));
    desk.receive(Event::Failed(Route::Rpc(failing), "Refused.".into()));
    desk.receive(Event::Data(Route::Rpc(unreadable), json!({})));
    // The bytes go on a thread of their own, and their end is taken in the next frames.
    for _ in 0..100 {
        desk.steps(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let deleted = desk
        .requests()
        .into_iter()
        .any(|(_, method, _)| method == "attachments.delete");
    assert!(!deleted, "the upload was deleted");
    assert!(desk.app().composer_files.is_empty());
    desk.select("a");
    let files: Vec<_> = desk
        .app()
        .composer_files
        .iter()
        .map(|file| (file.name.clone(), file.upload.clone()))
        .collect();
    assert_eq!(
        files,
        [
            ("notes.txt".to_owned(), Some(Ok("stored".to_owned()))),
            ("refused.txt".to_owned(), Some(Err("Refused.".to_owned()))),
            (
                "odd.txt".to_owned(),
                Some(Err("No upload was created.".to_owned()))
            ),
        ]
    );
    // Removed from its composer while it uploaded, a file is the server's to forget.
    let removed = desk.attach("removed.txt");
    desk.app().composer_files.pop();
    let target = json!({"attachmentId": "orphan", "relativeUrl": "/upload"});
    desk.receive(Event::Data(Route::Rpc(removed), target));
    let requests = desk.requests();
    let deleted = requests
        .iter()
        .find(|(_, method, _)| *method == "attachments.delete");
    let deleted = deleted.expect("the upload is deleted");
    assert_eq!(deleted.2, json!({"attachmentId": "orphan"}));
}

/// A queued message is being edited: the files wait in the thread's own draft.
#[test]
fn a_file_uploads_behind_a_queued_message() {
    let mut desk = Desk::new();
    let key = desk.attach("notes.txt");
    desk.update(
        "message.updated",
        json!({"id": "m1", "threadId": "a", "role": "user", "text": "queued text",
            "attachments": [], "createdAt": AT, "updatedAt": AT}),
    );
    desk.update(
        "run.created",
        json!({"id": "r1", "threadId": "a", "ordinal": 1, "status": "queued",
            "userMessageId": "m1", "requestedAt": AT, "queuePosition": 1}),
    );
    let ctx = desk.harness.ctx.clone();
    assert!(desk.app().edit_latest_queued(&ctx));
    desk.steps(2);
    assert_eq!(desk.app().composer, "queued text");
    desk.receive(Event::Failed(Route::Rpc(key), "Refused.".into()));
    desk.app().end_queued_edit(&ctx);
    let upload = desk.app().composer_files[0].upload.clone();
    assert_eq!(upload, Some(Err("Refused.".into())));
}

/// Read while the thread was left: the file and its upload are the first thread's.
#[test]
fn a_file_goes_to_the_composer_it_was_dropped_on() {
    let mut desk = Desk::new();
    // What a thread reading files holds.
    let reading = desk.app().incoming_images.clone();
    desk.select("b");
    push(&reading, "late.txt");
    desk.steps(2);
    assert!(desk.app().composer_files.is_empty());
    let asked = desk.requests();
    let asked: Vec<_> = asked
        .iter()
        .filter(|(_, method, _)| *method == "attachments.createUploadUrl")
        .collect();
    assert_eq!(asked.len(), 1);
    desk.select("a");
    let names: Vec<_> = desk
        .app()
        .composer_files
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names, ["late.txt"]);
    // The same reading goes on with its thread open again.
    push(&reading, "later.txt");
    desk.steps(2);
    assert_eq!(desk.app().composer_files.len(), 2);
}

/// The connection drops before the upload has an address: the file says so, and does not stay
/// "uploading" with a message that can never go.
#[test]
fn an_upload_the_connection_took_away_says_so() {
    let mut desk = Desk::new();
    desk.attach("notes.txt");
    desk.select("b");
    desk.drop_connection();
    desk.select("a");
    assert!(matches!(desk.app().composer_files[0].upload, Some(Err(_))));
}

/// A stopped run and a held message.
fn stopped(thread: &str) -> Value {
    let run = |id: &str, ordinal: u64, status: &str, held: bool| {
        json!({"id": id, "threadId": thread, "ordinal": ordinal, "status": status,
            "userMessageId": format!("m{ordinal}"), "requestedAt": AT, "queuePosition": 1,
            "queueHeld": held})
    };
    json!({"runs": [run("r1", 1, "interrupted", false), run("r2", 2, "queued", true)]})
}

/// Resume in one thread, then in another before the server answered the first.
#[test]
fn each_resumed_thread_has_its_queue_released() {
    let mut desk = Desk::new();
    let mut continued = Vec::new();
    for thread in ["a", "b"] {
        desk.open(thread, stopped(thread));
        desk.app().resume_thread();
        continued.extend(desk.commands_of("message.dispatch"));
    }
    assert_eq!(continued.len(), 2);
    let mut released = Vec::new();
    for command in &continued {
        desk.answer(command, None);
        let resumed = desk.commands_of("queue.resume");
        released.extend(resumed.iter().map(|c| c["threadId"].clone()));
    }
    assert_eq!(released, ["a", "b"]);
}

/// A late answer to a search in one thread, once another thread is searched.
#[test]
fn a_threads_search_takes_no_other_threads_answer() {
    let mut desk = Desk::new();
    let mut keys = Vec::new();
    for thread in ["a", "b"] {
        desk.select(thread);
        desk.app().open_thread_find();
        desk.steps(2);
        desk.app().find.query = "parser".into();
        for _ in 0..100 {
            desk.steps(1);
        }
        let asked = desk.requests();
        let asked = asked
            .into_iter()
            .find(|(_, method, _)| *method == "orchestration.searchThread");
        let (key, _, payload) = asked.expect("a search");
        assert_eq!(payload["threadId"], thread);
        keys.push(key);
    }
    assert_ne!(keys[0], keys[1]);
}

/// Two rewinds on their way: each prompt comes back to its thread.
#[test]
fn each_rewound_thread_has_its_prompt_back() {
    let mut desk = Desk::new();
    let mut sent = Vec::new();
    for thread in ["a", "b"] {
        desk.ask_rewind(thread);
        desk.click("Revert and keep changes");
        assert!(desk.app().rewinding());
        sent.extend(desk.commands_of("checkpoint.rollback"));
    }
    assert_eq!(sent.len(), 2);
    for command in &sent {
        desk.rewound(command);
    }
    assert!(!desk.app().rewinding());
    assert_eq!(desk.app().composer, "prompt of b");
    desk.select("a");
    assert_eq!(desk.app().composer, "prompt of a");
}

/// Refused once another thread is open: the notice names the one it was asked for.
#[test]
fn a_refused_rewind_names_its_thread() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click("Revert and keep changes");
    let sent = desk.commands_of("checkpoint.rollback");
    desk.select("b");
    desk.answer(&sent[0], Some("Refused."));
    assert!(desk.shows("Refused."));
    assert!(desk.shows("In “Thread a”."), "{:?}", desk.texts());
    desk.select("a");
    assert!(!desk.app().rewinding());
    assert_eq!(desk.app().composer, "");
}

/// A rewind under way in one thread holds back no other.
#[test]
fn a_rewind_waits_in_its_own_thread() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click("Revert and keep changes");
    assert!(desk.app().rewinding());
    desk.select("b");
    assert!(!desk.app().rewinding());
}

/// No receipt will come: the prompt returns, and the thread can be rewound again.
#[test]
fn a_rewind_the_connection_took_away_gives_its_prompt_back() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click("Revert and keep changes");
    desk.select("b");
    desk.drop_connection();
    desk.select("a");
    assert!(!desk.app().rewinding());
    assert_eq!(desk.app().composer, "prompt of a");
}

/// A new thread the server refused, once another one is open: its message returns to the draft
/// it came from, with what was written meanwhile in the thread that will not exist.
#[test]
fn a_refused_new_thread_leaves_nothing_behind() {
    let mut desk = Desk::new();
    desk.app().start_draft(Some("p".into()));
    desk.steps(2);
    desk.send("a new task");
    let launch = desk.requests();
    let launch = launch
        .into_iter()
        .find(|(_, method, _)| *method == "orchestration.launchThread");
    let (key, _, payload) = launch.expect("a launch");
    let launched = payload["threadId"].as_str().expect("an id").to_owned();
    assert_eq!(desk.app().selected.as_deref(), Some(launched.as_str()));
    desk.app().composer = "and tests".into();
    desk.select("b");
    desk.receive(Event::Failed(Route::Rpc(key), "Refused.".into()));
    assert_eq!(desk.app().composer, "");
    assert!(!desk.shows("Your text is back in the composer."));
    let place = "Your text is back in the new thread you were writing.";
    assert!(desk.shows(place), "{:?}", desk.texts());
    assert!(!desk.app().has_draft(&launched));
    desk.app().select_thread(None);
    assert_eq!(desk.app().composer, "a new task\n\nand tests");
}

/// The composer still holds what was written for another thread: nothing goes, nothing is lost.
/// No path leads here; the test puts the two apart by hand.
#[test]
fn a_message_never_goes_to_another_thread() {
    let mut desk = Desk::new();
    desk.app().composer = "for a".into();
    desk.steps(2);
    desk.app().selected = Some("b".into());
    desk.steps(2);
    desk.click_composer();
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.commands_of("message.dispatch"), [] as [Value; 0]);
    assert_eq!(desk.app().composer, "for a");
    desk.app().selected = Some("a".into());
    desk.steps(2);
    desk.click_composer();
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.commands_of("message.dispatch")[0]["threadId"], "a");
}

/// Every normal way to change what the composer writes for, then a message.
#[test]
fn the_composer_knows_its_thread_however_it_was_opened() {
    let mut desk = Desk::new();
    let check = |desk: &mut Desk, to: &str| {
        desk.steps(2);
        desk.send(&format!("for {to}"));
        let sent = desk.commands_of("message.dispatch");
        assert_eq!(sent.len(), 1, "{to}");
        assert_eq!(sent[0]["threadId"], to);
        desk.answer(&sent[0], None);
    };
    check(&mut desk, "a");
    desk.select("b");
    check(&mut desk, "b");
    // Two drafts, then a thread again.
    desk.app().start_draft(Some("p".into()));
    desk.app().composer = "one".into();
    desk.app().start_draft(Some("p".into()));
    desk.app().composer = "two".into();
    let rows = desk.app().draft_rows(None);
    let first = rows.iter().find(|row| row.preview == "one");
    let first = first.expect("the first draft is listed").key.clone();
    desk.app().open_draft_session(&first);
    assert_eq!(desk.app().composer, "one");
    desk.steps(2);
    desk.click_composer();
    desk.key(egui::Key::Enter, NONE);
    let launched = desk
        .requests()
        .into_iter()
        .any(|(_, method, _)| method == "orchestration.launchThread");
    assert!(launched, "{:?}", desk.texts());
    desk.select("a");
    check(&mut desk, "a");
    // Another connection to the same server, then another server.
    desk.drop_connection();
    check(&mut desk, "a");
    desk.app().forget_server();
    desk.connect();
    desk.load();
    desk.open("b", json!({}));
    check(&mut desk, "b");
}

/// A thread followed beside the open one: its failures, its deletion and the connection's
/// return are its own.
#[test]
fn a_followed_thread_is_subscribed_again_on_its_own() {
    let mut desk = Desk::new();
    // The panel's tab follows it.
    desk.app()
        .open_related_thread("b", Some(crate::ui::thread_pane::OpenIntent::Primary));
    desk.steps(2);
    assert_eq!(desk.subscriptions(), ["follow b"]);
    let failed = |id: &str| Event::Failed(Route::Thread(id.into()), "Not loaded.".into());
    desk.receive(failed("b"));
    desk.receive(failed("a"));
    let mut sent = desk.subscriptions();
    sent.sort();
    assert_eq!(sent, ["follow b", "select a"]);
    assert!(!desk.shows("Not loaded."));

    // Both come back with the connection.
    desk.receive(Event::Disconnected("gone".into()));
    let (connection, actions, events) = Connection::fake(crate::repaint(&desk.harness.ctx));
    desk.app().link.hold(connection);
    (desk.actions, desk.events) = (actions, events);
    desk.receive(Event::Data(
        Route::Config,
        json!({"type": "snapshot", "config": {"settings": {}}}),
    ));
    let mut sent = desk.subscriptions();
    sent.sort();
    assert_eq!(sent, ["follow b", "select a"]);

    // Deleted, it is followed no more, and the open thread stays.
    desk.receive(Event::Data(
        Route::Shell,
        json!({"kind": "thread.removed", "sequence": 2, "threadId": "b"}),
    ));
    assert_eq!(desk.subscriptions(), ["unfollow b"]);
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    // What still comes for it says nothing here.
    desk.receive(failed("b"));
    assert_eq!(desk.subscriptions(), [] as [&str; 0]);
    assert!(!desk.shows("Not loaded."));
}

/// The connection screen brings back the server it had left: its open thread is live again.
#[test]
fn the_open_thread_comes_back_from_the_connection_screen() {
    let mut desk = Desk::new();
    desk.app().shell_server = Some("http://127.0.0.1:1".into());
    desk.receive(Event::Disconnected("gone".into()));
    desk.app().change_server();
    let ctx = desk.harness.ctx.clone();
    desk.app().connect_now(&ctx);
    let (connection, actions, events) = Connection::fake(crate::repaint(&ctx));
    desk.app().link.hold(connection);
    (desk.actions, desk.events) = (actions, events);
    desk.receive(Event::Data(
        Route::Config,
        json!({"type": "snapshot", "config": {"settings": {}}}),
    ));
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    assert_eq!(desk.subscriptions(), ["select a"]);
}

/// The answer was taken while another thread was open; the program stops before its own says
/// so. The next run neither repeats it in the prompt nor says it was not sent.
#[test]
fn an_answer_the_server_took_does_not_come_back() {
    let mut desk = Desk::new();
    desk.app().composer = "the prompt".into();
    let sent = desk.answer_name("pluto");
    desk.select("b");
    desk.answer(&sent, None);
    let mut next = desk.restart();
    next.open("a", json!({"runtimeRequests": [question("resolved")]}));
    assert_eq!(next.app().composer, "the prompt");
    assert!(!next.shows("before your answer was sent"));
}

/// No receipt came: the client cannot know, and says so with the text it kept.
#[test]
fn an_answer_without_a_receipt_comes_back_with_the_truth() {
    for restarted in [false, true] {
        let mut desk = Desk::new();
        desk.app().composer = "the prompt".into();
        desk.answer_name("pluto");
        desk.select("b");
        let mut desk = if restarted {
            desk.restart()
        } else {
            desk.drop_connection();
            assert_eq!(
                desk.commands_of("runtime-request.respond"),
                [] as [Value; 0]
            );
            // The question ended meanwhile: what waited is not sent again.
            desk.list_again(false);
            assert_eq!(
                desk.commands_of("runtime-request.respond"),
                [] as [Value; 0]
            );
            desk
        };
        desk.open("a", json!({"runtimeRequests": [question("resolved")]}));
        assert_eq!(desk.app().composer, "the prompt\n\npluto");
        assert!(!desk.shows("before your answer was sent"));
        assert!(
            desk.shows("Your answer may have reached the agent"),
            "{:?}",
            desk.texts()
        );
    }
}

/// Words of an answer in the thread `a`, as the composer holds them.
fn quoted() -> String {
    let citation = crate::ui::citations::Citation {
        environment_id: "e".into(),
        thread_id: "a".into(),
        message_id: "m".into(),
        text: "quoted".into(),
        comment: None,
        start: 0,
        end: 6,
        prefix: String::new(),
        suffix: String::new(),
    };
    citation.serialize()
}

/// A citation of the prompt, its comment open.
fn commenting(desk: &mut Desk, comment: &str) {
    desk.app().composer = format!("{} look", quoted());
    desk.steps(3);
    let pencil = egui::Id::new(("composer-citation", false, 0usize)).with("pencil");
    let pencil = desk.harness.ctx.read_response(pencil);
    desk.click_at(pencil.expect("the citation is drawn").rect.center());
    desk.steps(2);
    desk.harness.event(egui::Event::Text(comment.into()));
    desk.steps(2);
    assert!(desk.shows(comment), "{:?}", desk.texts());
}

#[test]
fn a_comment_being_written_waits_for_the_question() {
    let mut desk = Desk::new();
    commenting(&mut desk, "half a comment");
    // Not mid-sentence, or the question would wait.
    desk.app().typing_guard.idle();
    desk.ask(name());
    desk.steps(3);
    desk.question_is("resolved");
    desk.steps(3);
    assert!(desk.shows("half a comment"), "{:?}", desk.texts());
}

/// Another thread takes the composer: the comment stays in the citation it is about.
#[test]
fn a_comment_being_written_stays_with_its_thread() {
    let mut desk = Desk::new();
    commenting(&mut desk, "half a comment");
    let citation = desk.app().composer.clone();
    desk.select("b");
    assert!(!desk.shows("half a comment"));
    desk.app().composer = citation.clone();
    desk.steps(3);
    assert!(!desk.shows("half a comment"), "{:?}", desk.texts());
    desk.select("a");
    assert_ne!(desk.app().composer, citation);
    assert!(desk.shows("half a comment"), "{:?}", desk.texts());
}

/// Neither sends the message, nor closes a citation's comment.
#[test]
fn enter_with_shift_or_alt_is_a_new_line() {
    for held in [egui::Modifiers::SHIFT, egui::Modifiers::ALT] {
        let mut desk = Desk::new();
        desk.app().composer = "one".into();
        desk.steps(2);
        desk.click_composer();
        desk.key(egui::Key::Enter, held);
        assert_eq!(desk.commands(), [] as [Value; 0], "{held:?}");
        assert_eq!(desk.app().composer.matches('\n').count(), 1, "{held:?}");

        commenting(&mut desk, "half");
        desk.key(egui::Key::Enter, held);
        let editor = desk.app().cite.comment.as_ref();
        assert!(
            editor.is_some_and(|editor| editor.draft() == "half\n"),
            "{held:?}"
        );
        desk.key(egui::Key::Enter, NONE);
        assert!(desk.app().cite.comment.is_none(), "{held:?}");
        assert_eq!(desk.commands(), [] as [Value; 0], "{held:?}");
    }
}

/// Ctrl+Enter in a citation's comment sends the prompt it is in, not an answer; and nothing goes
/// by itself later.
#[test]
fn a_citations_comment_answers_nobody() {
    let mut optional = choice();
    optional["required"] = json!(false);
    let mut desk = Desk::new();
    desk.app().composer = "the prompt".into();
    desk.ask(optional);
    desk.app().cite.send = true;
    desk.steps(3);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    desk.question_is("resolved");
    desk.steps(3);
    assert_eq!(desk.commands(), [] as [Value; 0]);

    // Nor does it decline an approval.
    let mut desk = Desk::new();
    desk.app().composer = "the prompt".into();
    let approval = |status: &str| {
        json!({"id": "r", "kind": "command", "status": status, "createdAt": AT,
            "responseCapability": {"type": "live"}})
    };
    desk.update(
        "turn-item.updated",
        json!({"id": "i", "threadId": "a", "type": "approval_request", "ordinal": 1,
            "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": "r",
            "requestKind": "command", "prompt": "make"}),
    );
    desk.update("runtime-request.updated", approval("pending"));
    desk.app().cite.send = true;
    desk.steps(3);
    desk.update("runtime-request.updated", approval("resolved"));
    desk.steps(3);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(desk.app().composer, "the prompt");
}

/// What joins the prompt while a question has its field says where it went.
#[test]
fn what_is_added_out_of_sight_says_so() {
    let mut desk = Desk::new();
    desk.app().composer = "the prompt".into();
    desk.ask(name());
    let ctx = desk.harness.ctx.clone();
    let record = json!({"kind": "thread", "contextId": "c", "label": "Other"});
    desk.app().add_composer_context(&ctx, record);
    desk.steps(2);
    assert!(desk.app().composer.starts_with("the prompt"));
    assert_eq!(desk.app().composer_contexts.len(), 1);
    assert!(desk.shows("Added to your prompt"), "{:?}", desk.texts());

    // A thread dragged from the list.
    let mut desk = Desk::new();
    desk.ask(name());
    desk.drag_to_composer("Thread b");
    assert_eq!(desk.app().composer_contexts.len(), 1);
    assert!(desk.shows("Added to your prompt"), "{:?}", desk.texts());

    // A file read since the question came.
    let mut desk = Desk::new();
    desk.ask(name());
    push(&desk.app().incoming_images.clone(), "notes.txt");
    desk.steps(2);
    assert_eq!(desk.app().composer_files.len(), 1);
    assert!(desk.shows("Added to your prompt"), "{:?}", desk.texts());

    // In sight, nothing is said.
    let mut desk = Desk::new();
    desk.drag_to_composer("Thread b");
    assert_eq!(desk.app().composer_contexts.len(), 1);
    assert!(!desk.shows("Added to your prompt"));
}

/// The field is the composer's whether it holds the prompt or an answer.
#[test]
fn the_composers_field_is_known_during_a_question() {
    let mut desk = Desk::new();
    desk.ask(name());
    let field = desk.app().cite.editor_id.expect("the field is known");
    desk.click_composer();
    assert!(desk.harness.ctx.memory(|m| m.has_focus(field)));
    // PageUp pages the timeline.
    desk.harness.event(egui::Event::Key {
        key: egui::Key::PageUp,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    });
    desk.steps(1);
    let left = desk.harness.ctx.input(|i| i.key_pressed(egui::Key::PageUp));
    assert!(!left);
    // Escape in the search gives the field the focus back.
    desk.app().open_thread_find();
    desk.steps(3);
    assert!(!desk.harness.ctx.memory(|m| m.has_focus(field)));
    desk.key(egui::Key::Escape, NONE);
    assert!(desk.harness.ctx.memory(|m| m.has_focus(field)));
    // A context goes to the prompt, and leaves the answer's caret alone.
    desk.harness.event(egui::Event::Text("plu".into()));
    desk.steps(2);
    let caret = |desk: &Desk| {
        let state = egui::TextEdit::load_state(&desk.harness.ctx, field);
        state.and_then(|state| state.cursor.char_range())
    };
    let before = caret(&desk);
    let ctx = desk.harness.ctx.clone();
    let record = json!({"kind": "thread", "contextId": "c", "label": "Other"});
    desk.app().add_composer_context(&ctx, record);
    desk.steps(2);
    assert_eq!(caret(&desk), before);
}
