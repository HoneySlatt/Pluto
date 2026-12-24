//! A thread and its side chat are on screen, each with its composer: one dictation at a time, for the
//! composer it was started in, whichever of the two is pressed, typed in or closed meanwhile.

use eframe::egui::{Pos2, Rect};
use egui_kittest::kittest::Queryable as _;

use super::*;

/// Each of the two in turn, with its title, and the other.
const TURNS: [(&str, &str, &str); 2] = [("a", "Fix the parser", "s"), ("s", "Aside", "a")];

/// The thread `a`, and its side chat `s` in the panel.
fn two() -> Desk {
    let mut desk = desk();
    desk.open_aside();
    desk.commands();
    desk
}

impl Desk {
    fn of<R>(&mut self, thread: &str, act: impl FnOnce(&mut App) -> R) -> R {
        let done = self.app().in_composer(thread, act);
        done.expect("its composer is on screen")
    }

    fn text(&mut self, thread: &str) -> String {
        self.of(thread, |app| app.composer.clone())
    }

    fn caret(&mut self, thread: &str) -> usize {
        self.of(thread, |app| app.caret_place().selection.end)
    }

    fn box_of(&mut self, thread: &str) -> Rect {
        self.of(thread, |app| app.composer_rect)
            .expect("its composer is drawn")
    }

    /// Writes `text` in the composer of `thread`, the cursor after its letter `caret`.
    fn write_in(&mut self, thread: &str, text: &str, caret: usize) {
        self.of(thread, |app| app.composer = text.into());
        self.client.steps(2);
        self.of(thread, |app| app.set_composer_caret(caret));
        self.client.steps(2);
    }

    /// Makes `thread` the active one. The press is on its composer's edge, where there is no text.
    fn press_in(&mut self, thread: &str) {
        let field = self.of(thread, |app| app.cite.editor_id);
        let ctx = self.client.harness.ctx.clone();
        let place = self.box_of(thread);
        self.client
            .click_at(place.left_center() + Vec2::new(5.0, 0.0));
        ctx.memory_mut(|memory| memory.request_focus(field.expect("its field")));
        self.client.steps(2);
    }

    /// Where, in the composer of `thread`, what a screen reader calls `name` is.
    fn named_in(&mut self, thread: &str, name: &str) -> Option<Pos2> {
        let place = self.box_of(thread);
        let found = self.client.harness.query_all_by_label(name);
        let mut centers = found.map(|node| node.rect().center());
        centers.find(|at| place.x_range().contains(at.x))
    }

    fn speak_in(&mut self, thread: &str) {
        let mic = self.named_in(thread, "Start voice input");
        self.client.click_at(mic.expect("its microphone"));
        self.client.wait(heard);
        assert_eq!(self.spoken_in().as_deref(), Some(thread));
    }

    /// The composer that is dictated to.
    fn spoken_in(&mut self) -> Option<String> {
        let dictation = self.app().voice.dictation.as_ref();
        dictation.map(|it| it.composer.clone())
    }

    fn press_send_of(&mut self, thread: &str) {
        let place = self.box_of(thread);
        self.client.click_at(place.max - Vec2::new(33.0, 33.0));
    }

    fn type_in(&mut self, text: &str) {
        self.client.type_text(text);
    }

    fn close_panel(&mut self) {
        self.app().close_panel_tab(0, true);
        self.client.steps(3);
        assert!(!self.app().composer_on_screen("s"));
    }
}

/// The words go where they were spoken, at its cursor, and the cursor goes after them. The other
/// composer, which became the active one meanwhile, keeps its words, its cursor and the keyboard.
#[test]
fn the_words_go_to_the_composer_spoken_in() {
    for (thread, _, other) in TURNS {
        let mut desk = two();
        desk.write_in(thread, "Fix  now, please", 0);
        desk.write_in(other, "left alone", 4);
        desk.speak_in(thread);
        // The cursor counts where it is once the speech is over.
        desk.of(thread, |app| app.set_composer_caret(4));
        desk.client.steps(1);
        desk.press_in(other);
        desk.of(other, |app| app.set_composer_caret(4));
        desk.type_in("!");
        assert!(heard(desk.app()), "{thread}: it goes on");
        // Stop is over the composer spoken in, which it makes the active one.
        desk.stop();
        desk.press_in(other);
        desk.of(other, |app| app.set_composer_caret(5));
        desk.type_in("?");
        desk.answer(" le parser");
        assert_eq!(desk.text(thread), "Fix le parser now, please");
        assert_eq!(desk.caret(thread), 13, "{thread}");
        assert_eq!(desk.text(other), "left!? alone");
        assert_eq!(desk.caret(other), 6, "{thread}");
        desk.type_in(".");
        assert_eq!(desk.text(other), "left!?. alone");
        assert!(desk.sent().is_empty() && desk.client.toasts().is_empty());
    }
}

/// Send, pressed while speaking, sends the message it was pressed for, once and to its own thread,
/// whichever of the two is drawn first and whichever is active by then.
#[test]
fn the_message_leaves_from_the_composer_spoken_in() {
    for (thread, _, other) in TURNS {
        for active in [thread, other] {
            let mut desk = two();
            desk.write_in(thread, "Now", 3);
            desk.write_in(other, "not this", 8);
            desk.speak_in(thread);
            desk.press_send_of(thread);
            desk.transcribed();
            desk.press_in(active);
            assert!(desk.sent().is_empty());
            desk.answer("fix the parser");
            desk.client.steps(3);
            let sent = desk.sent();
            assert_eq!(sent.len(), 1, "{thread}, {active}: {sent:?}");
            assert_eq!(sent[0]["threadId"], thread, "{active}");
            assert_eq!(sent[0]["text"], "Now fix the parser", "{active}");
            assert_eq!(desk.text(thread), "");
            assert_eq!(desk.text(other), "not this");
            assert!(desk.client.toasts().is_empty());
        }
    }
}

/// What the other composer sends meanwhile is its own message, and the dictation goes on.
#[test]
fn the_other_composer_sends_at_once() {
    for (thread, _, other) in TURNS {
        let mut desk = two();
        desk.write_in(thread, "Now", 3);
        desk.write_in(other, "at once", 7);
        desk.speak_in(thread);
        desk.press_send_of(other);
        let sent = desk.sent();
        assert_eq!(sent.len(), 1, "{thread}");
        assert_eq!(
            (&sent[0]["threadId"], &sent[0]["text"]),
            (&json!(other), &json!("at once"))
        );
        assert!(heard(desk.app()), "{thread}");
        assert_eq!(desk.text(thread), "Now");
    }
}

/// The pill, with its levels and its Stop, is over the composer spoken in alone. The other's button
/// says who is dictated to, and pressed it neither stops the recording nor starts another.
#[test]
fn the_other_button_says_that_one_is_running() {
    for (thread, title, other) in TURNS {
        let (mut desk, recorded) = desk_with(SPEECH);
        desk.open_aside();
        desk.speak_in(thread);
        let running = format!("Voice input is running for “{title}”");
        for active in [other, thread] {
            desk.press_in(active);
            let texts = desk.client.texts();
            let stops: Vec<Rect> = texts
                .iter()
                .filter(|(text, _)| text == "Stop")
                .map(|(_, rect)| *rect)
                .collect();
            assert_eq!(stops.len(), 1, "{thread}, {active}: {texts:?}");
            let place = desk.box_of(thread);
            assert!(place.x_range().contains(stops[0].center().x), "{thread}");
            assert!(desk.named_in(thread, "Stop voice input").is_some());
            assert_eq!(desk.named_in(thread, &running), None);
            assert_eq!(desk.named_in(other, "Stop voice input"), None);
            assert_eq!(desk.named_in(other, "Start voice input"), None);
            let button = desk.named_in(other, &running).expect("its button says so");
            desk.client.click_at(button);
            assert!(heard(desk.app()), "{thread}, {active}");
            assert_eq!(recorded.load(Ordering::Relaxed), 1);
        }
        // Over, both can be spoken in again.
        desk.stop();
        assert!(
            desk.named_in(other, &running).is_some(),
            "until its words are there"
        );
        desk.answer("x");
        for each in [thread, other] {
            assert!(desk.named_in(each, "Start voice input").is_some(), "{each}");
        }
    }
}

/// The shortcut starts a dictation for the active thread, and ends that thread's alone.
#[test]
fn the_shortcut_is_the_active_threads() {
    for (thread, _, other) in TURNS {
        let mut desk = two();
        desk.press_in(thread);
        desk.hold(true);
        desk.hold(false);
        desk.client.wait(heard);
        assert_eq!(desk.spoken_in().as_deref(), Some(thread));
        // Pressed or held in the other one, it does nothing.
        desk.press_in(other);
        desk.hold(true);
        std::thread::sleep(Duration::from_millis(310));
        desk.client.steps(2);
        desk.hold(false);
        assert!(heard(desk.app()), "{thread}");
        assert_eq!(desk.spoken_in().as_deref(), Some(thread));
        desk.press_in(thread);
        desk.hold(true);
        desk.hold(false);
        desk.transcribed();
        desk.answer("words");
        assert_eq!(
            (desk.text(thread), desk.text(other)),
            ("words".into(), String::new())
        );
    }
}

/// Held, its release ends what it started, even with the other thread pressed meanwhile: the words
/// are for the first.
#[test]
fn a_held_shortcut_ends_what_it_started() {
    for (thread, _, other) in TURNS {
        let mut desk = two();
        desk.press_in(thread);
        desk.hold(true);
        desk.client.wait(heard);
        std::thread::sleep(Duration::from_millis(310));
        desk.press_in(other);
        assert!(heard(desk.app()), "{thread}");
        desk.hold(false);
        desk.transcribed();
        desk.answer("held");
        assert_eq!(
            (desk.text(thread), desk.text(other)),
            ("held".into(), String::new())
        );
    }
}

/// Escape drops the active thread's recording, and no other's. So for what went wrong.
#[test]
fn escape_is_the_active_threads() {
    for (thread, _, other) in TURNS {
        let mut desk = two();
        desk.speak_in(thread);
        desk.press_in(other);
        desk.client.press(Key::Escape);
        assert!(heard(desk.app()), "{thread}");
        desk.press_in(thread);
        desk.client.press(Key::Escape);
        assert!(over(desk.app()), "{thread}");

        desk.server.say("transcribe", 503, &json!({}));
        desk.speak_in(thread);
        desk.client.click("Stop");
        desk.client.wait(over);
        assert!(desk.note().is_some(), "{thread}");
        // It is told over its own composer.
        let texts = desk.client.texts();
        let told = texts
            .iter()
            .find(|(text, _)| text == "Transcription failed");
        let place = desk.box_of(thread);
        assert!(place.x_range().contains(told.expect("why").1.center().x));
        assert!(desk.client.toasts().is_empty(), "and nowhere else");
        assert!(desk.named_in(thread, "Retry transcription").is_some());
        assert!(desk.named_in(other, "Start voice input").is_some());
        desk.press_in(other);
        desk.client.press(Key::Escape);
        assert!(desk.note().is_some(), "{thread}");
        desk.press_in(thread);
        desk.client.press(Key::Escape);
        assert!(desk.note().is_none(), "{thread}");
    }
}

/// The side chat's tab closes while its recording goes on: the pill is over the composer that is
/// left, and says whose words these are. They go in the side chat's draft, unsent, and it is not
/// deleted as one that nobody used.
#[test]
fn a_tab_closed_keeps_what_is_said_for_it() {
    for sends in [false, true] {
        let mut desk = two();
        desk.write_in("a", "of a", 4);
        desk.speak_in("s");
        if sends {
            desk.press_send_of("s");
            desk.transcribed();
        }
        desk.close_panel();
        assert!(
            desk.client.shows("for “Aside”"),
            "{:?}",
            desk.client.texts()
        );
        if !sends {
            assert!(heard(desk.app()));
            desk.stop();
        }
        desk.answer("why this parser");
        assert_eq!(desk.commands(), Vec::<Value>::new(), "{sends}");
        assert_eq!(desk.app().composer, "of a");
        let said = if sends {
            NOT_SENT
        } else {
            "Transcript added to its draft"
        };
        assert_eq!(desk.client.toasts(), [said]);
        desk.app().open_related_thread("s", None);
        desk.client.steps(3);
        assert_eq!(desk.text("s"), "why this parser");
        assert_eq!(desk.text("a"), "of a");
    }
}

/// A recording that can be sent again keeps its side chat too.
#[test]
fn a_tab_closed_keeps_a_recording_to_send_again() {
    let mut desk = two();
    desk.server.say("transcribe", 503, &json!({}));
    desk.speak_in("s");
    desk.client.click("Stop");
    desk.client.wait(over);
    desk.close_panel();
    assert_eq!(desk.commands(), Vec::<Value>::new());
    desk.app().open_related_thread("s", None);
    desk.client.steps(3);
    desk.server.hold("transcribe");
    desk.client.click("Retry");
    desk.transcribed();
    desk.answer("kept");
    assert_eq!(
        (desk.text("s"), desk.text("a")),
        ("kept".into(), String::new())
    );
}

/// The main thread changes while its words are awaited, the panel with it: they are in its draft.
#[test]
fn the_main_thread_left_keeps_what_is_said_for_it() {
    let mut desk = two();
    desk.write_in("a", "In a:", 5);
    desk.speak_in("a");
    desk.press_send_of("a");
    desk.transcribed();
    desk.open("b");
    desk.write("In b", 4);
    desk.answer("the words");
    assert_eq!(desk.app().composer, "In b");
    assert!(desk.sent().is_empty());
    desk.open("a");
    assert_eq!(
        (desk.text("a"), desk.text("s")),
        ("In a: the words".into(), String::new())
    );
}

/// The thread spoken in is deleted before its words come: they make a draft of its project. The
/// other composer has none of them, nor does the one that stays where nobody can see it.
#[test]
fn the_words_for_a_deleted_thread_make_a_draft() {
    for (thread, _, other) in TURNS {
        for sends in [false, true] {
            let mut desk = two();
            desk.write_in(other, "of the other", 12);
            desk.speak_in(thread);
            if sends {
                desk.write_in(thread, "Now", 3);
                desk.press_send_of(thread);
                desk.transcribed();
            } else {
                desk.stop();
            }
            desk.delete(thread);
            desk.answer("the words");
            let rows = desk.app().draft_rows(Some("p"));
            let previews: Vec<&str> = rows.iter().map(|row| row.preview.as_str()).collect();
            let found = previews.iter().filter(|it| it.contains("the words"));
            assert_eq!(found.count(), 1, "{thread}, {sends}: {previews:?}");
            assert!(desk.sent().is_empty(), "{thread}, {sends}");
            if desk.app().composer_on_screen(other) {
                assert_eq!(desk.text(other), "of the other", "{thread}");
            } else {
                desk.open("b");
                desk.app().select_thread(Some(other.into()));
                desk.client.steps(3);
                assert_eq!(desk.app().composer, "of the other", "{thread}");
            }
        }
    }
}

/// The thread spoken in is left for another whose own panel shows one: the pill is over the active
/// one alone, and goes with it.
#[test]
fn a_recording_left_behind_is_shown_once() {
    let mut desk = two();
    desk.speak_in("a");
    desk.open("b");
    desk.app().open_related_thread("s", None);
    desk.client.steps(3);
    assert!(heard(desk.app()));
    for active in ["s", "b", "s"] {
        desk.press_in(active);
        let texts = desk.client.texts();
        let said = texts
            .iter()
            .filter(|(text, _)| text.contains("for “Fix the parser”"));
        let said: Vec<Rect> = said.map(|(_, rect)| *rect).collect();
        assert_eq!(said.len(), 1, "{active}: {texts:?}");
        assert!(
            desk.box_of(active).x_range().contains(said[0].center().x),
            "{active}"
        );
        assert!(
            desk.named_in(active, "Stop voice input").is_some(),
            "{active}"
        );
    }
    desk.stop();
    desk.answer("for a");
    assert_eq!(
        (desk.text("b"), desk.text("s")),
        (String::new(), String::new())
    );
    desk.open("a");
    assert_eq!(desk.text("a"), "for a");
}

/// The side chat is deleted while it is spoken in: the active side has no composer any more, and the
/// main one shows the recording, with what ends it.
#[test]
fn a_recording_for_a_deleted_side_chat_can_be_stopped() {
    let mut desk = two();
    desk.speak_in("s");
    desk.delete("s");
    assert!(heard(desk.app()));
    assert!(
        desk.client.shows("for another draft"),
        "{:?}",
        desk.client.texts()
    );
    desk.stop();
    desk.answer("the words");
    assert_eq!(desk.app().composer, "");
    let rows = desk.app().draft_rows(Some("p"));
    let previews: Vec<&str> = rows.iter().map(|row| row.preview.as_str()).collect();
    assert_eq!(previews, ["the words"]);
}

/// An approval takes the place of the side chat's composer before its message leaves: it stays
/// there, and why is about that one, not about the thread beside it.
#[test]
fn an_approval_in_the_side_chat_keeps_its_message() {
    let mut desk = two();
    desk.write_in("s", "Now", 3);
    desk.speak_in("s");
    desk.press_send_of("s");
    desk.transcribed();
    let approval = json!({"type": "approval_request", "requestKind": "command", "prompt": "make"});
    desk.ask_in("s", "command", approval);
    desk.answer("fix it");
    assert!(desk.sent().is_empty());
    assert_eq!(desk.client.toasts(), [NOT_SENT]);
    let why = "The composer shows it once the agent's request is answered.";
    assert!(desk.client.shows(why), "{:?}", desk.client.texts());
    assert_eq!(
        (desk.text("s"), desk.text("a")),
        ("Now fix it".into(), String::new())
    );
}

/// The panel covers the main thread, whose recording has no controls in sight any more: it ends as
/// when a page takes the thread's place, and its words are kept. The one of the panel's goes on.
#[test]
fn a_recording_under_the_panel_ends() {
    // Another tab than a thread's hides it as much, and has no composer to show it in.
    let mut desk = desk();
    desk.write("Now", 3);
    desk.speak();
    desk.app().open_subagents();
    desk.client.steps(2);
    assert!(heard(desk.app()), "beside it, the controls are in sight");
    desk.client.harness.set_size(Vec2::new(640.0, 900.0));
    desk.client.steps(3);
    desk.transcribed();
    desk.answer("fix it");
    assert_eq!(desk.app().composer, "Now fix it");

    for thread in ["a", "s"] {
        let mut desk = two();
        desk.speak_in(thread);
        desk.app().panel_mut().expect("a panel").maximized = true;
        desk.client.steps(3);
        // One composer is in sight, which shows it, and says whose it is.
        assert!(heard(desk.app()), "{thread}");
        assert_eq!(desk.client.shows("for “Fix the parser”"), thread == "a");
        desk.stop();
        desk.answer("kept");
        assert_eq!(desk.text(thread), "kept");
    }
}

/// A recording asked for starts when the server is ready, though the other thread is active by then;
/// not once its own composer is gone.
#[test]
fn a_recording_asked_for_starts_while_its_composer_is_there() {
    for closes in [false, true] {
        let (mut desk, recorded) = desk_with(SPEECH);
        desk.open_aside();
        desk.server.hold("status");
        let mic = desk
            .named_in("s", "Start voice input")
            .expect("its microphone");
        desk.client.click_at(mic);
        desk.asked("status");
        desk.press_in("a");
        if closes {
            desk.close_panel();
        }
        desk.models(PARAKEET, &[PARAKEET]);
        if closes {
            std::thread::sleep(Duration::from_millis(50));
            desk.client.steps(5);
            assert_eq!(recorded.load(Ordering::Relaxed), 0);
            assert!(desk.app().voice.dictation.is_none());
        } else {
            desk.client.wait(heard);
            assert_eq!(desk.spoken_in().as_deref(), Some("s"));
        }
    }
}

/// The dialog that finds a model gives the dictation back to the composer it was asked in.
#[test]
fn the_setup_starts_it_where_it_was_asked() {
    for (thread, _, _) in TURNS {
        let mut desk = two();
        desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
        let mic = desk.named_in(thread, "Start voice input").expect("a mic");
        desk.client.click_at(mic);
        desk.client.wait(|app| app.voice.setup.is_some());
        desk.models(PARAKEET, &[PARAKEET]);
        desk.app().setup_selected();
        desk.client.steps(2);
        desk.client.click("Start dictating");
        desk.client.wait(heard);
        assert_eq!(desk.spoken_in().as_deref(), Some(thread));
    }
}
