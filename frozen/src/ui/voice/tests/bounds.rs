//! What a dictation keeps to: the message it was sent for, the place it was asked in, the server
//! that was chosen, the time it may take.

use super::*;
use crate::ui::voice::recorder::tests::{SHORT, pid};

const NOT_SENT: &str = "Transcript added to its draft, not sent";
/// An address on another computer, to which nothing goes: without TLS it is refused.
const FAR: &str = "http://203.0.113.7:3773";

fn question(initial: Option<&str>) -> Value {
    json!({"type": "user_input_request", "questions": [{"id": "db", "header": "Database",
        "question": "Drop the database?", "options": [], "initialAnswer": initial}]})
}

fn approval() -> Value {
    json!({"type": "approval_request", "requestKind": "command", "prompt": "make drop"})
}

/// A plan proposed by the thread's last run.
fn plan() -> Value {
    json!({"plans": [{"id": "plan", "runId": "r1", "nodeId": "n", "status": "active",
        "kind": "proposed_plan", "markdown": "# Drop the database"}]})
}

/// Messages waiting for their turn, by their run.
fn queue(runs: &[(&str, &str)]) -> Value {
    let at = "2026-12-24T10:00:00.000Z";
    let messages = runs.iter().map(|(run, text)| {
        json!({"id": format!("m-{run}"), "threadId": "a", "role": "user", "text": text,
            "attachments": [], "createdAt": at, "updatedAt": at})
    });
    let waiting = runs.iter().enumerate().map(|(place, (run, _))| {
        json!({"id": run, "threadId": "a", "ordinal": place + 1, "status": "queued",
            "userMessageId": format!("m-{run}"), "requestedAt": at, "queuePosition": place + 1})
    });
    json!({"messages": messages.collect::<Vec<_>>(), "runs": waiting.collect::<Vec<_>>()})
}

impl Desk {
    /// Says "fix the parser" after "Now", with Send pressed before the words are there.
    fn send_while_speaking(&mut self) {
        self.write("Now", 3);
        self.speak();
        self.press_send();
        self.transcribed();
    }

    fn focus_window(&mut self, focused: bool) {
        self.client.harness.input_mut().focused = focused;
        self.client.steps(2);
    }

    /// Edits the last message that waits for its turn.
    fn edit_queued(&mut self) {
        let ctx = self.client.harness.ctx.clone();
        assert!(self.app().edit_latest_queued(&ctx));
        self.client.steps(2);
    }

    /// The answer the open question would be given.
    fn half_typed(&mut self) -> String {
        let crate::ui::composer::Mode::Question(input) = self.app().composer_mode(false) else {
            panic!("no question: {:?}", self.client.texts());
        };
        self.app().question_draft(&input.questions[0]).custom
    }
}

#[test]
fn a_message_sent_while_it_is_spoken_answers_no_request() {
    for (kind, asked, shown) in [
        ("user_input", question(Some("Yes")), "Drop the database?"),
        ("user_input", question(None), "Drop the database?"),
        ("command", approval(), "Command approval"),
    ] {
        let mut desk = desk();
        desk.send_while_speaking();
        desk.ask(kind, asked);
        assert!(desk.client.shows(shown), "{:?}", desk.client.texts());
        desk.commands();
        desk.answer("fix the parser");
        desk.client.steps(3);
        assert_eq!(desk.commands(), Vec::<Value>::new());
        assert_eq!(desk.client.toasts(), [NOT_SENT]);
        // Nor once the request is over: the message waits for another press.
        desk.show(&json!({}));
        desk.client.steps(3);
        assert_eq!(desk.commands(), Vec::<Value>::new());
        assert_eq!(desk.app().composer, "Now fix the parser");
        desk.press_send();
        assert_eq!(desk.sent().len(), 1);
    }
}

#[test]
fn a_message_sent_while_it_is_spoken_carries_out_no_plan() {
    // The plan came while the message was transcribed, or was there when it was sent.
    let proposed = |desk: &mut Desk| {
        desk.set("planModeEnabled", json!(true));
        desk.list(&json!({"interactionMode": "plan", "status": "completed", "latestRunId": "r1"}));
        desk.show(&plan());
        assert!(
            desk.client.shows("Drop the database"),
            "{:?}",
            desk.client.texts()
        );
    };
    for before in [false, true] {
        let mut desk = desk();
        if before {
            proposed(&mut desk);
            assert!(desk.client.shows("Implement"));
        }
        desk.send_while_speaking();
        if !before {
            proposed(&mut desk);
        }
        // Its own buttons wait for the words: they would send without them.
        assert!(!desk.client.shows("Implement") && !desk.client.shows("Refine"));
        desk.commands();
        desk.answer("fix the parser");
        desk.client.steps(3);
        // The message, as it would be in a thread without a plan: still to plan with.
        let sent = desk.commands();
        assert_eq!(sent.len(), 1, "{before}: {sent:?}");
        assert_eq!(sent[0]["type"], "message.dispatch");
        assert_eq!(sent[0]["text"], "Now fix the parser");
        assert!(sent[0]["sourcePlanRef"].is_null(), "{}", sent[0]);
    }
    // Nothing is written yet, and Implement is what a plan does with an empty composer.
    let mut desk = desk();
    proposed(&mut desk);
    desk.speak();
    assert!(!desk.client.shows("Implement"));
}

#[test]
fn a_message_sent_while_it_is_spoken_is_no_other_queued_one() {
    // Send saves the queued message that is being edited; by the time the words are there,
    // another one is.
    let mut desk = desk();
    desk.show(&queue(&[("r1", "one")]));
    desk.edit_queued();
    desk.speak();
    desk.press_send();
    desk.transcribed();
    let ctx = desk.client.harness.ctx.clone();
    desk.app().end_queued_edit(&ctx);
    desk.show(&queue(&[("r1", "one"), ("r2", "two")]));
    desk.edit_queued();
    assert_eq!(desk.app().composer, "two");
    desk.commands();
    desk.answer("more");
    desk.client.steps(3);
    assert_eq!(desk.commands(), Vec::<Value>::new());
    assert_eq!(desk.app().composer, "two");
    assert_eq!(desk.client.toasts(), [NOT_SENT]);
}

#[test]
fn what_is_said_in_a_queued_message_is_not_put_in_another_text() {
    let mut desk = desk();
    desk.write("The thread’s own draft", 0);
    desk.show(&queue(&[("r1", "Check the tests")]));
    desk.edit_queued();
    desk.speak();
    desk.stop();
    // The edit ends before the words are there.
    let ctx = desk.client.harness.ctx.clone();
    desk.app().end_queued_edit(&ctx);
    desk.client.steps(2);
    desk.answer("and the docs");
    // After the draft, whole, and not where the cursor was in the other text.
    let draft = desk.app().composer.clone();
    assert!(draft.starts_with("The thread’s own draft"), "{draft}");
    assert!(draft.ends_with("and the docs"), "{draft}");

    // And in the queued message while it is still open.
    let mut desk = self::desk();
    desk.show(&queue(&[("r1", "Check the tests")]));
    desk.edit_queued();
    desk.speak();
    desk.press_send();
    desk.transcribed();
    desk.commands();
    desk.answer("and the docs");
    desk.client.steps(3);
    let saved = desk.commands();
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0]["type"], "queued-run.edit");
    assert_eq!(saved[0]["text"], "Check the tests and the docs");
}

#[test]
fn nothing_is_sent_out_of_sight() {
    // The settings are open when the words come: nobody sees them go.
    let mut desk = desk();
    desk.send_while_speaking();
    desk.app().open_settings_page(0);
    desk.client.steps(3);
    desk.answer("fix the parser");
    desk.client.steps(3);
    assert!(desk.sent().is_empty());
    assert_eq!(desk.client.toasts(), [NOT_SENT]);
    // Nor when the composer is back.
    desk.app().settings_page = None;
    desk.client.steps(5);
    assert!(desk.sent().is_empty());
    assert_eq!(desk.app().composer, "Now fix the parser");

    // Between the words and the composer, a click opened another thread, or another message.
    for (composer, queued, goes) in [
        ("a", None, true),
        ("b", None, false),
        ("a", Some("r1"), false),
    ] {
        let mut desk = self::desk();
        desk.app().voice.sending = Some(Pending {
            composer: composer.into(),
            queued: queued.map(str::to_owned),
            send: Send {
                intent: None,
                alternate: false,
            },
        });
        let taken = desk.app().dictated_send(false, &Mode::Normal);
        assert_eq!(taken.is_some(), goes, "{composer} {queued:?}");
        // Once refused it is not for a later frame.
        assert!(desk.app().voice.sending.is_none());
        desk.client.steps(2);
        let said = desk.client.toasts();
        assert_eq!(said.is_empty(), goes, "{said:?}");
    }
}

#[test]
fn a_message_steers_when_it_was_sent_to_steer() {
    // While the agent works, a message steers, and Ctrl queues it.
    for steers in [true, false] {
        let mut desk = desk();
        desk.list(&json!({"status": "running", "latestRunId": "r1", "activeRunId": "r1"}));
        desk.write("Now", 3);
        desk.speak();
        let ctrl = Modifiers {
            ctrl: !steers,
            command: !steers,
            ..Modifiers::NONE
        };
        desk.client.harness.event(Event::ModifiersChanged(ctrl));
        desk.press_send();
        desk.client
            .harness
            .event(Event::ModifiersChanged(Modifiers::NONE));
        desk.transcribed();
        desk.answer("fix the parser");
        desk.client.steps(3);
        let sent = desk.sent();
        assert_eq!(sent.len(), 1);
        let steered = sent[0].to_string().contains("steer");
        assert_eq!(steered, steers, "{}", sent[0]);
    }
}

#[test]
fn the_words_for_a_thread_deleted_meanwhile_make_a_draft_of_its_project() {
    let mut desk = desk();
    desk.speak();
    desk.stop();
    desk.delete("a");
    desk.answer("the words");
    let rows = desk.app().draft_rows(Some("p"));
    let row = rows.iter().find(|row| row.preview == "the words");
    assert!(
        row.is_some(),
        "{:?}",
        rows.iter().map(|r| &r.preview).collect::<Vec<_>>()
    );
}

#[test]
fn the_words_leave_the_cursor_in_an_answer_alone() {
    let mut desk = desk();
    desk.write("Now", 3);
    desk.speak();
    desk.stop();
    desk.ask("user_input", question(None));
    let field = desk.app().cite.editor_id.expect("the answer's field");
    let ctx = desk.client.harness.ctx.clone();
    ctx.memory_mut(|memory| memory.request_focus(field));
    desk.client.steps(2);
    // Longer than the prompt will be: there is a place in it for its cursor.
    desk.client.type_text("abcdefghijklmnopqrstuvwxyz");
    desk.answer("fix the parser");
    desk.client.type_text("XYZ");
    assert_eq!(desk.half_typed(), "abcdefghijklmnopqrstuvwxyzXYZ");
    assert_eq!(desk.app().composer, "Now fix the parser");
    // The field shows the answer: where the words went is said.
    assert_eq!(desk.client.toasts(), ["Added to your prompt"]);
}

#[test]
fn a_recording_starts_where_it_was_asked_for_or_not_at_all() {
    // The server takes its time, and the person goes: to another thread, to another window, to the
    // settings.
    for left in ["thread", "window", "settings"] {
        let (mut desk, recorded) = desk_with(SPEECH);
        desk.server.hold("status");
        desk.client.click_named("Start voice input");
        desk.asked("status");
        match left {
            "thread" => desk.open("b"),
            "window" => desk.focus_window(false),
            _ => {
                desk.app().open_settings_page(0);
                desk.client.steps(3);
            }
        }
        desk.models(PARAKEET, &[PARAKEET]);
        std::thread::sleep(Duration::from_millis(50));
        desk.client.steps(5);
        assert_eq!(recorded.load(Ordering::Relaxed), 0, "{left}");
        assert!(desk.app().voice.dictation.is_none(), "{left}");
        // Nor does what it lacks open over what is on screen now.
        assert!(desk.app().voice.setup.is_none(), "{left}");
        // Coming back does not start it either.
        desk.focus_window(true);
        desk.app().settings_page = None;
        desk.open("a");
        assert_eq!(recorded.load(Ordering::Relaxed), 0, "{left}");
    }
}

#[test]
fn a_recording_goes_on_in_another_window_unless_its_keys_are_held() {
    let mut desk = desk();
    desk.speak();
    desk.focus_window(false);
    desk.client.steps(10);
    // Whoever dictates may read elsewhere, as with T3.
    assert!(heard(desk.app()));
    desk.focus_window(true);
    desk.client.press(Key::Escape);

    // Held, the release is never heard of: leaving counts as one.
    desk.set("voiceShortcutMode", json!("hold"));
    desk.hold(true);
    desk.client.wait(heard);
    desk.focus_window(false);
    assert!(transcribing(desk.app()));
}

#[test]
fn escape_closes_only_what_is_here() {
    let refused = || {
        let mut desk = desk();
        desk.speak();
        desk.stop();
        desk.server.say("transcribe", 503, &json!({}));
        desk.client.wait(over);
        assert!(desk.note().is_some());
        desk
    };
    let escape = |desk: &mut Desk| {
        let [pressed, released] = [true, false].map(|pressed| Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        desk.client.harness.event(pressed);
        desk.client.steps(1);
        // Whether it was left for the others, in the frame of the press.
        let left = desk
            .client
            .harness
            .ctx
            .input(|i| i.key_pressed(Key::Escape));
        desk.client.harness.event(released);
        desk.client.steps(1);
        left
    };
    let mut desk = refused();
    desk.open("b");
    assert!(!desk.client.shows("Retry"));
    assert!(escape(&mut desk), "it was taken for nothing");
    desk.open("a");
    assert!(desk.client.shows("Retry"));
    assert!(!escape(&mut desk));
    assert!(desk.note().is_none());

    // The words on their way to another thread are not given up by it either.
    let mut desk = self::desk();
    desk.speak();
    desk.stop();
    desk.open("b");
    assert!(escape(&mut desk));
    assert!(transcribing(desk.app()));
    desk.open("a");
    desk.answer("the words");
    assert_eq!(desk.app().composer, "the words");

    // What covers the thread takes it first: a menu, or the thread's search.
    for search in [false, true] {
        let mut desk = refused();
        if search {
            desk.app().state.config["threadFind"] = json!(true);
            desk.app().open_thread_find();
            desk.client.steps(3);
        } else {
            desk.client.click("GPT");
        }
        desk.client.press(Key::Escape);
        assert!(desk.note().is_some(), "{search}");
        desk.client.press(Key::Escape);
        assert!(desk.note().is_none(), "{search}");
    }
}

#[test]
fn the_next_press_sends_what_was_kept() {
    let (mut desk, recorded) = desk_with(SPEECH);
    desk.write("Now", 3);
    desk.speak();
    let first = desk.stop();
    desk.server.say("transcribe", 503, &json!({}));
    desk.client.wait(over);
    desk.server.hold("transcribe");
    // As T3: the button sends it again, rather than losing it to a new recording.
    desk.client.click_named("Retry transcription");
    assert_eq!(desk.transcribed().body, first.body);
    desk.answer("fix it");
    assert_eq!(desk.app().composer, "Now fix it");
    assert_eq!(recorded.load(Ordering::Relaxed), 1);
}

#[test]
fn the_levels_and_the_clock_move_while_the_microphone_is_open() {
    // A sound of three quarters of real time or so, with nothing but the client's own requests to
    // draw it.
    let (mut desk, _) =
        desk_with("while :; do printf '\\377\\077%.0s' $(seq 800); sleep 0.05; done");
    desk.client.click_named("Start voice input");
    // The draft is saved in the first second, which draws too.
    desk.live(|client| client.shows("0:01"));
    let start = Instant::now();
    let frames = desk.live(|client| client.shows("0:03"));
    let seconds = start.elapsed().as_secs_f64();
    // A level lasts a twentieth of a second. A frame or two more come from what else changed.
    assert!(seconds > 1.9, "{seconds}");
    assert!(
        (frames as f64) < 21.0 * seconds + 10.0,
        "{frames} in {seconds}"
    );
    // And nothing more is drawn once it stops.
    desk.client.press(Key::Escape);
    assert!(desk.client.rest() > Duration::from_secs(1));
}

#[test]
fn the_server_is_asked_before_each_recording() {
    let (mut desk, recorded) = desk_with(SPEECH);
    assert!(desk.asked_nothing());
    desk.server.hold("status");
    desk.client.click_named("Start voice input");
    desk.asked("status");
    assert!(desk.client.shows("Starting…"));
    assert_eq!(recorded.load(Ordering::Relaxed), 0);
    desk.models(PARAKEET, &[PARAKEET]);
    desk.client.wait(heard);
    desk.stop();
    desk.answer("one");
    // Another client selected a model that knows English alone.
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.dictation.is_none());
    assert!(desk.app().voice.setup.is_some());
    assert_eq!(recorded.load(Ordering::Relaxed), 1);

    // A cloud service whose key was removed meanwhile.
    let (mut desk, recorded) = desk_with(SPEECH);
    let openai = json!({"kind": "cloud", "environmentId": "e", "provider": "openai"});
    desk.set("voiceDestination", openai);
    desk.speak();
    desk.stop();
    let text = json!({"text": "one"});
    desk.server.say("cloud/openai/transcribe", 200, &text);
    desk.client.wait(over);
    desk.server
        .say("cloud/keys", 200, &json!({"openai": false}));
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.note.is_some());
    assert!(desk.note().unwrap().1.contains("Add your OpenAI API key"));
    assert_eq!(recorded.load(Ordering::Relaxed), 1);
}

#[test]
fn the_first_press_chooses_this_computer_and_no_other() {
    let here = json!({"kind": "environment", "environmentId": "e"});
    let mut desk = desk();
    desk.speak();
    // On this computer the press is the choice, and it stays.
    assert_eq!(desk.app().client_settings["voiceDestination"], here);
    // Nothing leaves it: there is nothing to say.
    assert!(!desk.client.mentions("to Workshop"));

    // On another one, nothing is heard before it is chosen.
    let (mut desk, recorded) = desk_with(SPEECH);
    desk.app().connect.server = FAR.into();
    desk.client.click_named("Start voice input");
    desk.client.steps(3);
    assert_eq!(recorded.load(Ordering::Relaxed), 0);
    assert!(desk.app().voice.dictation.is_none());
    assert_eq!(desk.app().settings_page, Some(VOICE_PAGE));
    assert!(desk.client.shows("Not set"));
    assert!(
        desk.client
            .mentions("Workshop is another computer: your recordings would go there")
    );
    assert!(desk.app().client_settings["voiceDestination"].is_null());
    desk.client.click_named("Transcribe with");
    desk.client.click("Workshop");
    assert_eq!(desk.app().client_settings["voiceDestination"], here);
}

#[test]
fn a_recording_never_goes_to_another_server_than_the_one_chosen() {
    for setting in [
        json!({"kind": "environment", "environmentId": "other"}),
        json!({"kind": "cloud", "environmentId": "other", "provider": "openai"}),
    ] {
        let (mut desk, recorded) = desk_with(SPEECH);
        desk.set("voiceDestination", setting.clone());
        desk.client.click_named("Start voice input");
        desk.client.steps(3);
        let (title, detail) = desk.note().expect("a note");
        assert_eq!(title, "Voice input unavailable");
        assert!(detail.contains("another server"), "{detail}");
        assert_eq!(recorded.load(Ordering::Relaxed), 0);
        assert!(desk.asked_nothing());
        desk.client.click("Settings");
        // What was chosen stays, and is shown for what it is.
        assert!(desk.client.shows("Another server"));
        assert_eq!(desk.app().client_settings["voiceDestination"], setting);
        assert!(!desk.client.shows("Models"));
    }

    // Nor what was kept to be sent again.
    let mut desk = desk();
    desk.speak();
    desk.stop();
    desk.server.say("transcribe", 503, &json!({}));
    desk.client.wait(over);
    desk.server.paths();
    let other = json!({"kind": "environment", "environmentId": "other"});
    desk.set("voiceDestination", other);
    desk.client.click("Retry");
    desk.client.steps(3);
    assert!(desk.asked_nothing());
    // It is not lost for that.
    assert!(desk.client.shows("Retry") && desk.client.mentions("another server"));
}

#[test]
fn where_the_sound_goes_is_said_when_it_is_not_here() {
    let mut desk = desk();
    let here = json!({"kind": "environment", "environmentId": "e"});
    desk.set("voiceDestination", here);
    desk.speak();
    // The same server, reached from another computer.
    let near = std::mem::replace(&mut desk.app().connect.server, FAR.into());
    desk.client.steps(2);
    assert!(
        desk.client.shows("to Workshop"),
        "{:?}",
        desk.client.texts()
    );
    let room = |desk: &Desk, words: &str| {
        let texts = desk.client.texts();
        let found = texts.iter().find(|(text, _)| text == words);
        found.expect("the words").1.width()
    };
    let place = room(&desk, "to Workshop");
    desk.open("b");
    assert!(desk.client.shows("to Workshop, for “Fix the parser”"));
    // In a narrow window the levels make room for it: the text is cut after the server's name.
    desk.client.harness.set_size(Vec2::new(360.0, 740.0));
    desk.client.steps(3);
    let shown = room(&desk, "to Workshop, for “Fix the parser”");
    assert!(shown > 1.5 * place, "{shown} for {place}");
    desk.app().connect.server = near;

    let openai = json!({"kind": "cloud", "environmentId": "e", "provider": "openai"});
    let mut desk = self::desk();
    desk.set("voiceDestination", openai);
    desk.speak();
    assert!(desk.client.shows("to OpenAI"));
}

#[test]
fn what_is_kept_waits_for_a_model_that_knows_the_language() {
    let mut desk = desk();
    desk.speak();
    let first = desk.stop();
    desk.server.say("transcribe", 503, &json!({}));
    desk.client.wait(over);
    desk.server.hold("transcribe");
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
    desk.client.click("Retry");
    desk.client.wait(over);
    // Asked again too, and not lost to a dialog.
    let (_, detail) = desk.note().expect("a note");
    assert!(detail.contains("your language"), "{detail}");
    desk.models(PARAKEET, &[PARAKEET]);
    desk.client.click("Retry");
    assert_eq!(desk.transcribed().body, first.body);
}

#[test]
fn a_model_of_few_languages_says_which_before_the_first_recording() {
    // The system is in English, and the person speaks French too.
    let few = "SenseVoice tells apart only Chinese, Cantonese, English, Japanese and Korean.";
    let (mut desk, recorded) = desk_with(SPEECH);
    desk.speaks(&["en"]);
    desk.models(SENSEVOICE, &[SENSEVOICE]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    assert!(desk.client.shows(few), "{:?}", desk.client.texts());
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    assert_eq!(recorded.load(Ordering::Relaxed), 0);
    // Whoever speaks one of them keeps it, and is not asked again.
    desk.client.read();
    desk.client.click("Keep SenseVoice");
    assert!(desk.client.shows("Voice input is ready"));
    desk.client.read();
    desk.client.click("Start dictating");
    desk.client.wait(heard);
    desk.client.press(Key::Escape);
    desk.speak();
    assert!(desk.app().voice.setup.is_none());
}

#[test]
fn a_recorder_gone_silent_ends_and_keeps_what_it_gave() {
    let mut desk = desk();
    let recorders = desk.app().voice.recorders.as_mut();
    recorders.expect("the test's").limits.silence = SHORT;
    desk.client.click_named("Start voice input");
    let asked = desk.transcribed();
    assert_eq!(asked.recording().1.len(), SPOKEN);
    assert_eq!(desk.client.toasts(), ["Recording interrupted"]);

    // A muted microphone gave nothing to keep.
    let (mut desk, _) = desk_with("head -c 16000 /dev/zero");
    desk.client.click_named("Start voice input");
    desk.client.wait(over);
    let (_, detail) = desk.note().expect("a note");
    assert!(detail.contains("only silence"), "{detail}");
    assert_eq!(desk.client.toasts(), Vec::<String>::new());
}

#[test]
fn closing_the_client_closes_the_microphone() {
    let mut desk = desk();
    desk.speak();
    let pid = match desk.app().voice.dictation.as_ref().map(|it| &it.phase) {
        Some(Phase::Recording(recording)) => pid(recording).expect("the recorder"),
        _ => panic!("nothing is recorded"),
    };
    eframe::App::on_exit(desk.app());
    // The client may take its time to end after that, the recorder may not.
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::path::Path::new(&format!("/proc/{pid}")).exists() {
        assert!(Instant::now() < deadline, "it still records");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(desk.app().voice.dictation.is_none());
}
