//! A thread and its side chat, each with its composer on screen: what is typed, sent, dropped or
//! pressed reaches the one it is for, whichever that is.

use super::super::side_by_side::{ask_in, command_waits_in, content, drop_and_come_back, long};
use super::super::subagents_page::{merge, rests};
use super::*;

/// Each of the two in turn, and the other.
pub(in super::super) const TURNS: [(&str, &str); 2] = [("s", "a"), ("a", "s")];

/// The thread `a` and its side chat `s`, their rows and their content with these fields.
pub(in super::super) fn two_with(row: Value, fields: fn(&str) -> Value) -> Desk {
    let mut desk = desk();
    list(&mut desk, merge(super::super::row("a"), row.clone()));
    list(&mut desk, merge(used("s", "a"), row));
    desk.open("a", fields("a"));
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    content(&mut desk, "s", fields("s"));
    desk.steps(2);
    desk.sent();
    desk
}

pub(in super::super) fn two() -> Desk {
    two_with(json!({}), |_| json!({}))
}

/// Both work, and each has a message that waits for its turn.
pub(in super::super) fn both_run() -> Desk {
    let row = json!({"latestRunId": "r1", "activeRunId": "r1", "status": "running"});
    two_with(row, |thread| {
        let run = |id: &str, ordinal: u64, status: &str| {
            json!({"id": id, "threadId": thread, "ordinal": ordinal, "status": status,
                "userMessageId": format!("m{ordinal}"), "requestedAt": AT, "queuePosition": ordinal,
                "activeAttemptId": "t"})
        };
        json!({"runs": [run("r1", 1, "running"), run("r2", 2, "queued")],
            "messages": [{"id": "m2", "threadId": thread, "role": "user", "createdAt": AT,
                "text": format!("queued in {thread}"), "attachments": [], "updatedAt": AT}],
            "providerTurns": [{"id": "pt", "runAttemptId": "t", "status": "running"}],
            "providerSessions": [{"id": "ps", "status": "running", "capabilities": {"turns":
                {"supportsQueuedMessages": true, "supportsActiveSteering": true}}}]})
    })
}

/// Both in the middle of a turn, with a message that waits and one being written.
pub(in super::super) fn at_work() -> Desk {
    let mut desk = both_run();
    for (thread, prompt) in [("a", "a prompt"), ("s", "a side prompt")] {
        desk.update_of(thread, "turn-item.updated", long(thread));
        of(&mut desk, thread, |app| app.composer = prompt.into());
    }
    desk
}

/// A side chat that just opened beside its parent.
pub(in super::super) fn unused() -> Desk {
    let mut desk = desk();
    desk.update("turn-item.updated", long("a"));
    list(&mut desk, chat("s", "a"));
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    content(&mut desk, "s", json!({}));
    desk
}

pub(in super::super) fn of<R>(desk: &mut Desk, thread: &str, act: impl FnOnce(&mut App) -> R) -> R {
    let done = desk.app().in_composer(thread, act);
    done.expect("its composer is on screen")
}

pub(in super::super) fn text_of(desk: &mut Desk, thread: &str) -> String {
    of(desk, thread, |app| app.composer.clone())
}

pub(in super::super) fn box_of(desk: &mut Desk, thread: &str) -> egui::Rect {
    of(desk, thread, |app| app.composer_rect).expect("its composer is drawn")
}

pub(in super::super) fn press_in(desk: &mut Desk, thread: &str) {
    let at = box_of(desk, thread).min + egui::vec2(37.0, 25.0);
    desk.click_at(at);
}

pub(in super::super) fn write(desk: &mut Desk, text: &str) {
    desk.harness.event(egui::Event::Text(text.into()));
    desk.steps(2);
}

/// The round button of a composer: it sends, or stops when there is nothing to send.
pub(super) fn press_button(desk: &mut Desk, thread: &str) {
    let at = box_of(desk, thread).right_bottom() - egui::vec2(33.0, 33.0);
    desk.click_at(at);
}

pub(in super::super) fn shortcuts(desk: &mut Desk, keys: &[(&str, &str)]) {
    let bound = keys.iter().map(
        |(command, key)| json!({"command": command, "shortcut": {"key": key, "altKey": true}}),
    );
    desk.app().state.config["keybindings"] = bound.collect();
}

/// What a message is: its thread, its words and how it joins the turn.
fn message(sent: &Value) -> (&str, &str, &str) {
    assert_eq!(sent["type"], "message.dispatch", "{sent}");
    (
        sent["threadId"].as_str().expect("a thread"),
        sent["text"].as_str().expect("words"),
        sent["deliveryIntent"].as_str().unwrap_or("queue"),
    )
}

/// By Enter or the button, a message is the one written in that composer, for its own thread.
#[test]
fn a_message_goes_to_its_own_thread() {
    for (thread, other) in TURNS {
        for by in ["enter", "button"] {
            let mut desk = two();
            for each in [other, thread] {
                press_in(&mut desk, each);
                write(&mut desk, &format!("to {each}"));
            }
            assert_eq!(text_of(&mut desk, other), format!("to {other}"));
            match by {
                "enter" => desk.key(egui::Key::Enter, NONE),
                _ => press_button(&mut desk, thread),
            }
            let sent = command(&mut desk);
            assert_eq!(
                message(&sent),
                (thread, &*format!("to {thread}"), "auto"),
                "{by}"
            );
            assert_eq!(text_of(&mut desk, thread), "");
            assert_eq!(text_of(&mut desk, other), format!("to {other}"));
            // Refused, it is back where it was written.
            desk.answer(&sent, Some("No."));
            assert_eq!(text_of(&mut desk, thread), format!("to {thread}"));
            assert_eq!(text_of(&mut desk, other), format!("to {other}"));
        }
    }
}

/// The button of the thread that is not the active one sends that one's words.
#[test]
fn the_button_pressed_is_the_one_that_sends() {
    for (thread, other) in TURNS {
        let mut desk = two();
        for each in [thread, other] {
            press_in(&mut desk, each);
            write(&mut desk, &format!("to {each}"));
        }
        press_button(&mut desk, thread);
        assert_eq!(message(&command(&mut desk)).0, thread);
        assert_eq!(text_of(&mut desk, other), format!("to {other}"));
    }
}

/// During a turn, with the settings as installed: Enter steers its own thread's agent, as T3's
/// default does, Ctrl+Enter puts the message in its own thread's queue, the empty composer's
/// button stops the turn, and the shortcuts act on its queue.
#[test]
fn a_turn_is_steered_queued_and_stopped_in_its_own_thread() {
    for (thread, other) in TURNS {
        let mut desk = both_run();
        press_in(&mut desk, other);
        press_in(&mut desk, thread);
        write(&mut desk, "now");
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(message(&command(&mut desk)), (thread, "now", "steer"));
        write(&mut desk, "later");
        let held = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
        desk.harness.key_press_modifiers(held, egui::Key::Enter);
        desk.steps(3);
        assert_eq!(message(&command(&mut desk)), (thread, "later", "queue"));

        press_button(&mut desk, thread);
        let stop = command(&mut desk);
        assert_eq!(stop["type"], "run.interrupt");
        assert_eq!(
            (&stop["threadId"], &stop["runId"]),
            (&json!(thread), &json!("r1"))
        );

        let keys = [
            ("thread.steerQueuedMessage", "g"),
            ("thread.editQueuedMessage", "e"),
        ];
        shortcuts(&mut desk, &keys);
        press_in(&mut desk, thread);
        desk.key(egui::Key::G, egui::Modifiers::ALT);
        let steer = command(&mut desk);
        assert_eq!(steer["type"], "queued-message.promote-to-steer");
        assert_eq!(steer["threadId"], thread);

        write(&mut desk, "kept");
        desk.key(egui::Key::E, egui::Modifiers::ALT);
        assert_eq!(text_of(&mut desk, thread), format!("queued in {thread}"));
        assert_eq!(text_of(&mut desk, other), "");
        write(&mut desk, "!");
        desk.key(egui::Key::Enter, NONE);
        let edit = command(&mut desk);
        assert_eq!(edit["type"], "queued-run.edit");
        assert_eq!(
            (&edit["threadId"], &edit["runId"]),
            (&json!(thread), &json!("r2"))
        );
        assert_eq!(edit["text"], format!("queued in {thread}!"));
        assert_eq!(text_of(&mut desk, thread), "kept");
    }
}

/// Both have a plan that waits for the user.
pub(super) fn in_plan_mode() -> Desk {
    let row = json!({"interactionMode": "plan", "latestRunId": "r1", "status": "completed"});
    let mut desk = two_with(row, |thread| {
        json!({"runs": [{"id": "r1", "threadId": thread, "ordinal": 1, "status": "completed",
                "requestedAt": AT, "completedAt": AT}],
            "plans": [{"id": format!("plan-{thread}"), "runId": "r1", "nodeId": "n",
                "status": "active", "kind": "proposed_plan", "steps": [],
                "markdown": format!("# Plan of {thread}\n\nRead it.")}]})
    });
    desk.app().client_settings["planModeEnabled"] = json!(true);
    desk.steps(2);
    assert_eq!(
        desk.texts()
            .iter()
            .filter(|(text, _)| text == "Plan ready")
            .count(),
        2
    );
    desk
}

/// A notice is tucked under the banner that it is attached to.
#[test]
fn a_notice_does_not_cover_the_plan_under_it() {
    let mut desk = in_plan_mode();
    desk.app().state.config["environment"] = json!({"serverVersion": "0.0.9"});
    desk.steps(2);
    assert!(desk.shows("Server update available"));
    let shapes = &desk.harness.output().shapes;
    let ready = shapes.iter().enumerate().filter_map(|(at, shape)| {
        let egui::Shape::Text(text) = &shape.shape else {
            return None;
        };
        let rect = text.galley.rect.translate(text.pos.to_vec2());
        (text.galley.text() == "Plan ready").then_some((at, rect))
    });
    let ready: Vec<_> = ready.collect();
    assert_eq!(ready.len(), 2);
    for (at, words) in ready {
        let over = shapes[at..].iter().any(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => {
                rect.fill.a() > 0 && rect.rect.intersects(words) && rect.rect.width() > 100.0
            }
            _ => false,
        });
        assert!(!over, "something is painted over {words:?}");
    }
}

/// A plan that waits: Enter on nothing builds the active thread's, words change it.
#[test]
fn a_plan_is_followed_up_in_its_own_thread() {
    for (thread, other) in TURNS {
        for words in ["", "shorter"] {
            let mut desk = in_plan_mode();
            press_in(&mut desk, other);
            write(&mut desk, "not this");
            press_in(&mut desk, thread);
            if !words.is_empty() {
                write(&mut desk, words);
            }
            desk.key(egui::Key::Enter, NONE);
            let sent = desk.commands();
            assert!(
                sent.iter().all(|sent| sent["threadId"] == thread),
                "{sent:?}"
            );
            // Built, the thread leaves plan mode before the message.
            let message = match sent.last() {
                Some(mode) if mode["type"] == "thread.interaction-mode.set" => {
                    assert_eq!((words, &mode["interactionMode"]), ("", &json!("default")));
                    desk.answer(&sent[0], None);
                    command(&mut desk)
                }
                Some(message) => message.clone(),
                None => panic!("nothing left: {:?}", desk.texts()),
            };
            assert_eq!(message["threadId"], thread);
            let text = message["text"].as_str().expect("words");
            if words.is_empty() {
                assert!(text.contains(&format!("Plan of {thread}")), "{text}");
                assert_eq!(message["sourcePlanRef"]["planId"], format!("plan-{thread}"));
            } else {
                assert_eq!(text, words);
            }
            assert_eq!(text_of(&mut desk, other), "not this");
        }
    }
}

/// A question in each: what is typed answers the active one, with the prompts set aside.
#[test]
fn an_answer_leaves_the_other_prompt_alone() {
    for (thread, other) in TURNS {
        let mut desk = two();
        for each in [other, thread] {
            of(&mut desk, each, |app| {
                app.composer = format!("prompt of {each}")
            });
        }
        ask_in(&mut desk, thread, &name());
        press_in(&mut desk, other);
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        desk.key(egui::Key::Enter, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["type"], "runtime-request.respond");
        assert_eq!(
            (&sent["threadId"], &sent["answers"]),
            (&json!(thread), &json!({"q": "blue"}))
        );
        assert_eq!(text_of(&mut desk, other), format!("prompt of {other}"));
        assert_eq!(text_of(&mut desk, thread), format!("prompt of {thread}"));
        // The other one can be written to while this one waits for a yes or a no.
        command_waits_in(&mut desk, thread);
        press_in(&mut desk, other);
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(message(&command(&mut desk)).0, other);
    }
}

/// A file dropped on the window; the tests run beside this one.
#[derive(Debug)]
pub(in super::super) struct Dropped(pub(in super::super) std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

/// Pasted text goes to the field that has the keyboard, a dropped file to the composer it falls on;
/// and the answer to its upload finds it.
#[test]
fn what_is_pasted_or_dropped_stays_where_it_fell() {
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, thread);
        desk.harness.event(egui::Event::Paste("pasted".into()));
        desk.steps(2);
        assert_eq!(text_of(&mut desk, thread), "pasted");
        assert_eq!(text_of(&mut desk, other), "");

        // The other one is active: where the file falls counts.
        press_in(&mut desk, other);
        let at = box_of(&mut desk, thread).center();
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(1);
        let file = std::sync::Arc::new(Dropped("Cargo.toml".into()));
        desk.harness.input_mut().dropped_files.push(file);
        desk.steps(1);
        desk.harness.input_mut().dropped_files.clear();
        let names = |desk: &mut Desk, thread: &str| {
            of(desk, thread, |app| {
                let files = app.composer_files.iter();
                files.map(|file| file.name.clone()).collect::<Vec<_>>()
            })
        };
        for _ in 0..200 {
            if !names(&mut desk, thread).is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            desk.steps(1);
        }
        assert_eq!(names(&mut desk, thread), ["Cargo.toml"]);
        assert_eq!(names(&mut desk, other), [""; 0]);
        let asked = desk.requests();
        let (key, _, _) = asked
            .into_iter()
            .find(|(_, method, _)| *method == "attachments.createUploadUrl")
            .expect("its upload is asked for");
        desk.receive(Event::Failed(Route::Rpc(key), "Too large.".into()));
        let upload = of(&mut desk, thread, |app| {
            app.composer_files[0].upload.clone()
        });
        assert_eq!(upload, Some(Err("Too large.".into())));
    }
}

/// The primary button goes down at `from` and comes up at `to`.
fn drag(desk: &mut Desk, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    desk.harness.event(egui::Event::PointerMoved(from));
    desk.steps(1);
    desk.harness.event(button(from, true));
    desk.steps(1);
    for step in 1..=8 {
        let at = from.lerp(to, step as f32 / 8.0);
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(1);
    }
    desk.harness.event(button(to, false));
    desk.steps(3);
}

/// A thread dragged from the list is dropped on the composer under it.
#[test]
fn a_thread_dropped_on_a_composer_is_its_own() {
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, other);
        let texts = desk.texts();
        let row = texts.iter().find(|(text, _)| text == "Thread b");
        let from = row.expect("the row is shown").1.center();
        let to = box_of(&mut desk, thread).center();
        drag(&mut desk, from, to);
        assert!(text_of(&mut desk, thread).contains("Thread b"));
        assert_eq!(text_of(&mut desk, other), "");
    }
}

/// Escape closes what is open in the active thread, and only that.
#[test]
fn escape_is_the_active_threads() {
    for (thread, other) in TURNS {
        let mut desk = two();
        for each in [thread, other] {
            press_in(&mut desk, each);
            write(&mut desk, "/mo");
        }
        press_in(&mut desk, thread);
        desk.steps(2);
        desk.key(egui::Key::Escape, NONE);
        // Closed by the key in one, the menu of the other waits for its own field.
        press_in(&mut desk, other);
        desk.steps(2);
        desk.key(egui::Key::Enter, NONE);
        let menu = of(&mut desk, other, |app| app.open_menu.clone());
        assert_eq!(
            menu.as_deref(),
            Some("model-picker"),
            "{other} picks /model"
        );
        assert_eq!(of(&mut desk, thread, |app| app.open_menu.clone()), None);
        assert_eq!(text_of(&mut desk, thread), "/mo");
        assert_eq!(desk.commands(), [] as [Value; 0]);
    }
}

/// The shortcuts of a composer open its own menus, by the active thread.
#[test]
fn a_shortcut_opens_the_active_composers_menu() {
    for (thread, other) in TURNS {
        let mut desk = two();
        shortcuts(
            &mut desk,
            &[("modelPicker.toggle", "m"), ("composer.mode", "r")],
        );
        for (key, menu) in [
            (egui::Key::M, "model-picker"),
            (egui::Key::R, "runtime-picker"),
        ] {
            press_in(&mut desk, other);
            press_in(&mut desk, thread);
            desk.key(key, egui::Modifiers::ALT);
            let open = |desk: &mut Desk, thread| of(desk, thread, |app| app.open_menu.clone());
            assert_eq!(open(&mut desk, thread).as_deref(), Some(menu));
            assert_eq!(open(&mut desk, other), None);
            desk.key(key, egui::Modifiers::ALT);
        }
    }
}

/// Each composer keeps its words, whatever takes its thread off the screen: another tab, another
/// thread, the main view, a restart.
#[test]
fn words_stay_with_their_thread() {
    let mut desk = two();
    for thread in ["a", "s"] {
        press_in(&mut desk, thread);
        write(&mut desk, &format!("of {thread}"));
    }
    desk.app().open_subagents();
    desk.steps(3);
    assert!(desk.app().has_draft("s"));
    assert_eq!(desk.app().composer, "of a");
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    assert_eq!(text_of(&mut desk, "s"), "of s");
    desk.select("b");
    assert_eq!(desk.app().composer, "");
    desk.select("a");
    assert_eq!(
        (text_of(&mut desk, "a"), text_of(&mut desk, "s")),
        ("of a".into(), "of s".into())
    );
    // In the main view, it is the same draft; and back in its tab.
    desk.select("s");
    assert_eq!(desk.app().composer, "of s");
    desk.select("a");
    assert_eq!(
        (text_of(&mut desk, "a"), text_of(&mut desk, "s")),
        ("of a".into(), "of s".into())
    );

    let mut desk = desk.restart();
    offer(&mut desk);
    list(&mut desk, used("s", "a"));
    desk.select("a");
    assert_eq!(desk.app().composer, "of a");
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    assert_eq!(text_of(&mut desk, "s"), "of s");
}

/// The connection drops with a message of each on its way: both go again, what was being typed stays,
/// and a refusal finds the composer where its message was written.
#[test]
fn a_dropped_connection_gives_each_its_words() {
    let mut desk = two();
    for thread in ["a", "s"] {
        press_in(&mut desk, thread);
        write(&mut desk, &format!("sent to {thread}"));
        desk.key(egui::Key::Enter, NONE);
        write(&mut desk, &format!("next for {thread}"));
    }
    let messages = desk.commands_of("message.dispatch");
    assert_eq!(messages.len(), 2);
    drop_and_come_back(&mut desk);
    let (mut again, mut asked) = (Vec::new(), Vec::new());
    for action in desk.sent() {
        match action {
            Action::Dispatch(command) => again.push(command),
            Action::Select(Some(id)) => asked.push(format!("select {id}")),
            Action::Follow(id) => asked.push(format!("follow {id}")),
            _ => {}
        }
    }
    again.retain(|command| command["type"] == "message.dispatch");
    assert_eq!(again, messages);
    asked.sort();
    assert_eq!(asked, ["follow s", "select a"]);
    for (thread, message) in ["a", "s"].into_iter().zip(&messages) {
        assert_eq!(text_of(&mut desk, thread), format!("next for {thread}"));
        desk.answer(message, Some("No."));
        let text = text_of(&mut desk, thread);
        assert!(text.contains(&format!("sent to {thread}")), "{text:?}");
        assert!(text.contains(&format!("next for {thread}")), "{text:?}");
    }
}

/// The main thread changes, is archived or is deleted with a message of its side chat on its way:
/// the refusal finds the side chat's draft.
#[test]
fn a_refusal_finds_the_side_chat_wherever_it_is() {
    for away in ["b", "gone"] {
        let mut desk = two();
        press_in(&mut desk, "s");
        write(&mut desk, "aside");
        desk.key(egui::Key::Enter, NONE);
        let sent = command(&mut desk);
        match away {
            "b" => desk.select("b"),
            _ => unlist(&mut desk, "a"),
        }
        desk.steps(3);
        desk.app().composer = "elsewhere".into();
        desk.answer(&sent, Some("No."));
        assert_eq!(desk.app().composer, "elsewhere", "{away}");
        assert!(desk.shows("Aside s"), "{:?}", desk.texts());
        desk.app().composer.clear();
        desk.select("s");
        assert_eq!(desk.app().composer, "aside", "{away}");
    }
}

/// In a window that the panel covers, the main composer lies under it: a press there is the
/// panel's, and so is every key.
#[test]
fn nothing_reaches_the_composer_under_the_panel() {
    let mut desk = two();
    of(&mut desk, "a", |app| app.composer = "of a".into());
    for width in [360.0, 640.0] {
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(5);
        let place = box_of(&mut desk, "s");
        assert!(place.left() >= 0.0 && place.right() <= width, "{place:?}");
        let mut x = place.left() + 4.0;
        while x < place.right() {
            // Between the field and the edges, the controls open what they open.
            desk.click_at(egui::pos2(x, place.top() + 25.0));
            x += 16.0;
        }
        press_in(&mut desk, "s");
        write(&mut desk, "of s");
        assert_eq!(text_of(&mut desk, "s"), "of s", "{width}");
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(message(&command(&mut desk)).0, "s");
        assert_eq!(text_of(&mut desk, "a"), "of a");
    }
}

/// The field that has the keyboard is that of `thread`'s composer.
fn has_keyboard(desk: &mut Desk, thread: &str) -> bool {
    let field = of(desk, thread, |app| app.cite.editor_id);
    let focused = desk.harness.ctx.memory(|m| m.focused());
    field.is_some() && focused == field
}

/// A dialog closed gives the keyboard back to the thread that had it; a press beside the composers
/// takes it from both, and neither asks for it again.
#[test]
fn a_dialog_gives_the_keyboard_back() {
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, other);
        press_in(&mut desk, thread);
        desk.app().confirm = Some(crate::ui::thread_menu::Confirm {
            title: "Sure?".into(),
            message: "Really.".into(),
            confirm_label: "Yes",
            command: json!({"type": "none"}),
            more: Vec::new(),
        });
        desk.steps(3);
        desk.key(egui::Key::Escape, NONE);
        desk.steps(3);
        assert!(desk.app().confirm.is_none());
        assert!(has_keyboard(&mut desk, thread), "{thread}");
        write(&mut desk, "k");
        assert_eq!(text_of(&mut desk, thread), "k");
        assert_eq!(text_of(&mut desk, other), "");
        for x in [500.0, 1100.0] {
            desk.click_at(egui::pos2(x, 300.0));
            desk.steps(6);
            assert_eq!(desk.harness.ctx.memory(|m| m.focused()), None);
        }
    }
}

/// With both composers on screen a frame is laid out once, whatever each shows, and at rest none is
/// drawn; hidden, the side chat's composer is not laid out at all.
#[test]
fn two_composers_cost_a_frame_and_nothing_at_rest() {
    let mut desk = two();
    for thread in ["a", "s"] {
        desk.update_of(thread, "turn-item.updated", long(thread));
        of(&mut desk, thread, |app| {
            app.composer = format!("{} {thread}", "word ".repeat(120))
        });
    }
    let once = |desk: &mut Desk| {
        desk.steps(4);
        for _ in 0..4 {
            desk.steps(1);
            let output = &desk.harness.output().platform_output;
            assert_eq!(output.num_completed_passes, 1);
        }
    };
    once(&mut desk);
    for width in [1440.0, 720.0, 640.0, 360.0] {
        desk.harness.set_size(egui::vec2(width, 900.0));
        once(&mut desk);
        assert!(!desk.shows("widget ID"), "{width}");
    }
    desk.harness.set_size(egui::vec2(1440.0, 900.0));
    // With the caret in either of them.
    for thread in ["a", "s"] {
        press_in(&mut desk, thread);
        let wait = rests(&mut desk);
        assert!(
            wait > std::time::Duration::from_secs(1),
            "{thread}: {wait:?}"
        );
    }

    let prompts = |desk: &Desk| {
        let texts = desk.texts();
        texts
            .iter()
            .filter(|(text, _)| text.starts_with("word word"))
            .count()
    };
    assert_eq!(prompts(&desk), 2, "{:?}", desk.texts());
    desk.app().open_subagents();
    desk.steps(3);
    assert_eq!(prompts(&desk), 1);
    assert!(!desk.app().composer_on_screen("s"));
}

/// `/side` leads aside from wherever a message is written: during a turn, over a plan. A queued
/// message stays in its thread, and says so.
#[test]
fn a_question_leads_aside_from_a_turn_and_from_a_plan() {
    for busy in [both_run, in_plan_mode] {
        let mut desk = busy();
        let first = fork(&mut desk, "/side why?");
        assert_eq!(first["sourceThreadId"], "a");
        assert_eq!(text_of(&mut desk, "a"), "");
        made(&mut desk, &first);
        assert_eq!(message(&command(&mut desk)).1, "why?");
    }

    let mut desk = both_run();
    let ctx = desk.harness.ctx.clone();
    assert!(desk.app().edit_latest_queued(&ctx));
    send(&mut desk, "/btw why?");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert!(
        desk.shows("Queued message not updated"),
        "{:?}",
        desk.texts()
    );
    assert_eq!(text_of(&mut desk, "a"), "/btw why?");
    send(&mut desk, "why?");
    assert_eq!(command(&mut desk)["type"], "queued-run.edit");
}

/// Closed as soon as it opened, before the list says that it was used: the server is asked, and
/// keeps it.
#[test]
fn a_tab_closed_at_once_asks_the_server() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let sent = command(&mut desk);
    desk.answer(&sent, None);
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    desk.app().close_panel_tab(0, true);
    desk.steps(3);
    let delete = command(&mut desk);
    if_unused(&delete, &id);
    desk.answer(&delete, Some("The side chat is in use."));
    assert!(!desk.shows("in use"));
    assert_eq!(desk.app().composer, "", "the message was sent");
}

/// The arrows walk through what was sent in the active thread, each from where it was.
#[test]
fn a_prompt_is_recalled_in_its_own_thread() {
    for (thread, other) in TURNS {
        let mut desk = two();
        for each in [thread, other] {
            for n in 1..=3 {
                let item = json!({"id": format!("u{n}"), "threadId": each, "type": "user_message",
                    "ordinal": n, "status": "completed", "messageId": format!("m{n}"),
                    "text": format!("{n} in {each}"), "startedAt": AT, "updatedAt": AT});
                desk.update_of(each, "turn-item.updated", item);
            }
        }
        press_in(&mut desk, thread);
        desk.key(egui::Key::ArrowUp, NONE);
        assert_eq!(text_of(&mut desk, thread), format!("3 in {thread}"));
        assert_eq!(text_of(&mut desk, other), "");
        press_in(&mut desk, other);
        desk.key(egui::Key::ArrowUp, NONE);
        desk.key(egui::Key::ArrowUp, NONE);
        assert_eq!(text_of(&mut desk, other), format!("2 in {other}"));
        press_in(&mut desk, thread);
        desk.key(egui::Key::ArrowUp, NONE);
        assert_eq!(text_of(&mut desk, thread), format!("2 in {thread}"));
        assert_eq!(text_of(&mut desk, other), format!("2 in {other}"));
    }
}

/// The prompts put aside are the window's; the list of them, its keys and what it gives back are
/// the active composer's.
#[test]
fn a_prompt_put_aside_comes_back_in_the_active_composer() {
    for (thread, other) in TURNS {
        let mut desk = two();
        shortcuts(&mut desk, &[("composer.stash", "s")]);
        for words in ["first", "second"] {
            press_in(&mut desk, other);
            write(&mut desk, words);
            desk.key(egui::Key::S, egui::Modifiers::ALT);
            assert_eq!(text_of(&mut desk, other), "", "put aside");
        }
        // Open in the other one, its keys are for whoever writes there.
        desk.key(egui::Key::S, egui::Modifiers::ALT);
        assert!(of(&mut desk, other, |app| app.stash.open));
        assert!(!of(&mut desk, thread, |app| app.stash.open));
        // The keyboard alone goes there: a press would close the list.
        let field = of(&mut desk, thread, |app| app.cite.editor_id);
        desk.harness
            .ctx
            .memory_mut(|m| m.request_focus(field.expect("a field")));
        desk.steps(2);
        write(&mut desk, "kept");
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(message(&command(&mut desk)), (thread, "kept", "auto"));
        assert_eq!(text_of(&mut desk, other), "");
        desk.key(egui::Key::S, egui::Modifiers::ALT);
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(text_of(&mut desk, thread), "second");
        assert_eq!(text_of(&mut desk, other), "");
    }
}

/// A queued message open in one composer starts while the other is written in: its edit ends there,
/// and the keyboard stays.
#[test]
fn an_edit_that_ends_leaves_the_keyboard() {
    for (thread, other) in TURNS {
        let mut desk = both_run();
        press_in(&mut desk, thread);
        write(&mut desk, "draft");
        let ctx = desk.harness.ctx.clone();
        assert!(of(&mut desk, thread, |app| app.edit_latest_queued(&ctx)));
        press_in(&mut desk, other);
        write(&mut desk, "one");
        let started = json!({"id": "r2", "threadId": thread, "ordinal": 2, "status": "running",
            "userMessageId": "m2", "requestedAt": AT});
        desk.update_of(thread, "run.updated", started);
        assert_eq!(text_of(&mut desk, thread), "draft");
        write(&mut desk, " two");
        assert_eq!(text_of(&mut desk, other), "one two");
        assert_eq!(text_of(&mut desk, thread), "draft");
    }
}

/// An approval waits in the thread that is not the active one: the keyboard goes there when it is
/// sent there, as by Tab, and not when a press only makes that thread the active one.
#[test]
fn an_approval_beside_leaves_its_field_to_the_reader() {
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, other);
        command_waits_in(&mut desk, thread);
        desk.steps(2);
        let field = of(&mut desk, thread, |app| app.cite.editor_id).expect("a field");
        let has_it = |desk: &Desk| desk.harness.ctx.memory(|m| m.has_focus(field));
        desk.harness.ctx.memory_mut(|m| m.request_focus(field));
        desk.steps(4);
        assert!(has_it(&desk), "in {thread}");
        // Beside its composer, on the thread itself.
        press_in(&mut desk, other);
        let above = box_of(&mut desk, thread).center_top() - egui::vec2(0.0, 200.0);
        desk.click_at(above);
        desk.steps(4);
        assert!(!has_it(&desk), "in {thread}");
        write(&mut desk, "Go on");
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(desk.commands(), Vec::<Value>::new());
        assert_eq!(text_of(&mut desk, thread), "");
    }
}

/// The comment of a quote is written in its own composer, and its keys are its own.
#[test]
fn a_comment_is_written_in_its_own_composer() {
    for (thread, other) in TURNS {
        let mut desk = two();
        for each in [thread, other] {
            of(&mut desk, each, |app| {
                app.composer = format!("{} look", quoted())
            });
        }
        desk.steps(3);
        let pencil = egui::Id::new(("composer-citation", thread == "s", 0usize)).with("pencil");
        let pencil = desk
            .harness
            .ctx
            .read_response(pencil)
            .expect("the quote is drawn");
        desk.click_at(pencil.rect.center());
        write(&mut desk, "half a comment");
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        let comment = |desk: &mut Desk, thread: &str| {
            let quotes = crate::ui::citations::collect(&text_of(desk, thread));
            quotes[0].0.comment.clone()
        };
        assert_eq!(
            comment(&mut desk, thread).as_deref(),
            Some("half a comment")
        );
        assert_eq!(comment(&mut desk, other), None);
    }
}

/// Each composer says what is wrong with its own provider, and one dismissal does not undo the
/// other.
#[test]
fn a_providers_state_is_dismissed_once() {
    let mut desk = two();
    let broken = |id: &str| {
        json!({"instanceId": id, "driver": "codex", "displayName": format!("Agent {id}"),
            "enabled": true, "status": "error", "message": format!("{id} is broken"),
            "models": [{"slug": "gpt", "name": "GPT"}]})
    };
    desk.app().state.config["providers"] = json!([broken("codex"), broken("other")]);
    let mut aside = used("s", "a");
    aside["modelSelection"] = json!({"instanceId": "other", "model": "gpt"});
    list(&mut desk, aside);
    desk.steps(3);
    assert!(
        desk.shows("codex is broken") && desk.shows("other is broken"),
        "{:?}",
        desk.texts()
    );
    for (agent, message) in [("codex", "codex is broken"), ("other", "other is broken")] {
        let title = format!("Agent {agent} provider status");
        let texts = desk.texts();
        let title = texts.iter().find(|(text, _)| *text == title);
        let title = title.expect("the banner is shown").1;
        // Its cross, right of the longest line.
        desk.click_at(title.right_center() + egui::vec2(18.0, 0.0));
        desk.steps(3);
        assert!(!desk.shows(message), "{:?}", desk.texts());
    }
    assert!(!desk.shows("codex is broken"));
}

/// Words selected in an answer are cited in the composer of their own thread. "Ask in side chat" is
/// beside it in the main one: they go in a side chat, and the prompt keeps what it holds.
#[test]
fn selected_words_go_where_they_are_asked_to() {
    let answered = |desk: &mut Desk| {
        for thread in ["a", "s"] {
            let item = json!({"id": "w", "threadId": thread, "type": "assistant_message",
                "messageId": "w", "ordinal": 1, "status": "completed", "startedAt": AT,
                "updatedAt": AT, "text": format!("Answer{thread}")});
            desk.update_of(thread, "turn-item.updated", item);
        }
    };
    let select = |desk: &mut Desk, words: &str| {
        let texts = desk.texts();
        let words = texts.iter().find(|(text, _)| text == words);
        let words = words.expect("the answer is drawn").1;
        drag(
            desk,
            words.left_center(),
            words.right_center() - egui::vec2(1.0, 0.0),
        );
        desk.steps(4);
        assert!(desk.shows("Cite"), "{:?}", desk.texts());
    };
    let quote = |desk: &mut Desk, thread: &str| {
        let quotes = crate::ui::citations::collect(&text_of(desk, thread));
        quotes
            .first()
            .map(|(quote, _)| (quote.thread_id.clone(), quote.text.clone()))
    };
    for (thread, other) in TURNS {
        let mut desk = two();
        answered(&mut desk);
        let words = format!("Answer{thread}");
        select(&mut desk, &words);
        assert_eq!(desk.shows("Ask in side chat"), thread == "a");
        desk.click("Cite");
        assert_eq!(quote(&mut desk, thread), Some((thread.to_owned(), words)));
        assert_eq!(quote(&mut desk, other), None);
    }

    // Over the main one's answers, in a window that the panel covers, they are the panel's.
    let mut desk = two();
    answered(&mut desk);
    let under = json!({"id": "w", "threadId": "a", "type": "assistant_message", "messageId": "w",
        "ordinal": 1, "status": "completed", "startedAt": AT, "updatedAt": AT,
        "text": "under the panel ".repeat(60)});
    desk.update_of("a", "turn-item.updated", under);
    desk.harness.set_size(egui::vec2(640.0, 900.0));
    desk.steps(5);
    select(&mut desk, "Answers");
    let cites = desk.texts();
    let cites = cites
        .iter()
        .filter(|(text, _)| text == "Cite" || text == "Ask in side chat");
    assert_eq!(cites.count(), 1);

    let mut desk = two();
    answered(&mut desk);
    of(&mut desk, "a", |app| app.composer = "mine".into());
    select(&mut desk, "Answera");
    desk.click("Ask in side chat");
    let first = command(&mut desk);
    assert_eq!(first["type"], "thread.fork");
    let id = made(&mut desk, &first);
    assert_eq!(text_of(&mut desk, "a"), "mine");
    let asked = quote(&mut desk, &id);
    assert_eq!(asked, Some(("a".to_owned(), "Answera".to_owned())));
    assert!(has_keyboard(&mut desk, &id));
}

/// The buttons of the line under a prompt, from left to right.
fn buttons_of(desk: &mut Desk, thread: &str) -> Vec<egui::Rect> {
    let prompt = box_of(desk, thread);
    let mut buttons: Vec<_> = desk.harness.ctx.viewport(|viewport| {
        let widgets = viewport.prev_pass.widgets.layers().flat_map(|(_, w)| w);
        let line = widgets.filter(|widget| {
            widget.sense.senses_click()
                && widget.rect.height() <= 32.0
                && prompt.contains_rect(widget.rect)
                && widget.rect.top() > prompt.bottom() - 60.0
        });
        line.map(|widget| widget.rect).collect()
    });
    buttons.sort_by(|a, b| a.left().total_cmp(&b.left()));
    buttons
}

/// With all that a composer can hold: a model that takes an effort, the context's meter and the
/// microphone. What has no room waits behind "…", and the effort can still be chosen there.
#[test]
fn nothing_overlaps_under_a_narrow_prompt() {
    let options = json!([{"id": "effort", "label": "Effort", "type": "select",
        "options": [{"id": "medium", "label": "Medium", "isDefault": true},
            {"id": "high", "label": "High"}]}]);
    for (width, folded) in [(1440.0, false), (727.0, true), (720.0, true), (360.0, true)] {
        let mut desk = two_with(json!({}), |_| {
            json!({"providerTurns": [{"id": "pt", "status": "completed",
                "tokenUsage": {"usedTokens": 10, "maxTokens": 100, "updatedAt": AT}}]})
        });
        let config = &mut desk.app().state.config;
        config["environment"]["capabilities"]["voiceTranscription"] = json!(true);
        config["providers"][0]["models"][0]["capabilities"]["optionDescriptors"] = options.clone();
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(5);
        let shown: &[&str] = if width == 360.0 { &["s"] } else { &["a", "s"] };
        for thread in shown {
            of(&mut desk, thread, |app| app.composer = "words".into());
            desk.steps(2);
            let buttons = buttons_of(&mut desk, thread);
            // The model, what follows it, the clip, the microphone, the meter and Send.
            let count = if folded { 6 } else { 7 };
            assert_eq!(buttons.len(), count, "{thread} at {width}: {buttons:?}");
            for pair in buttons.windows(2) {
                assert!(
                    pair[0].right() <= pair[1].left(),
                    "{thread} at {width}: {buttons:?}"
                );
            }
            if !folded {
                continue;
            }
            // The model, then "…".
            desk.click_at(buttons[1].center());
            desk.steps(2);
            desk.click("Medium");
            desk.steps(2);
            desk.click("High");
            let selection = of(&mut desk, thread, |app| app.composer_model_selection(false));
            let options = selection.options.expect("its options");
            assert!(options.to_string().contains("high"), "{options}");
        }
    }
}

/// A prompt that fits its box has no scroll bar; one of thirty lines has.
#[test]
fn only_a_long_prompt_scrolls() {
    let mut desk = two();
    for (text, bars) in [(String::new(), 0), ("line\n".repeat(30), 1)] {
        of(&mut desk, "a", |app| app.composer = text);
        desk.steps(3);
        let prompt = box_of(&mut desk, "a");
        let shown = desk.harness.ctx.viewport(|viewport| {
            let widgets = viewport.prev_pass.widgets.layers().flat_map(|(_, w)| w);
            let thin = widgets.filter(|widget| {
                widget.sense.senses_drag()
                    && widget.rect.width() <= 8.0
                    && prompt.contains_rect(widget.rect)
            });
            thin.count()
        });
        assert_eq!(shown, bars);
    }
}

/// The offer to compact before a send reads the thread it is made in.
#[test]
fn an_old_session_is_compacted_in_its_own_thread() {
    for (thread, other) in TURNS {
        let mut desk = two();
        desk.app().state.config["providers"][0]["driver"] = json!("claudeAgent");
        let used = json!({"providerTurns": [{"id": "pt", "status": "completed", "tokenUsage":
            {"usedTokens": 150_000, "updatedAt": "2026-01-01T10:00:00Z"}}]});
        content(&mut desk, thread, used);
        desk.steps(2);
        let offer =
            |desk: &mut Desk, thread| of(desk, thread, |app| app.resume_compaction_tokens());
        assert_eq!(offer(&mut desk, thread), Some(150_000.0));
        assert_eq!(offer(&mut desk, other), None);
    }
}
