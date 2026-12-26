//! A dictation from the press to the text, with a script in place of the microphone and a server
//! that answers what the tests say.

mod bounds;
mod two_composers;

use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui::{Event, Key, Modifiers, Vec2};
use serde_json::json;

use super::recorder::tests::{PATIENT, script};
use super::testing::{ALL, Asked, Desk, ENGLISH_ONLY, PARAKEET, SENSEVOICE, TURBO};
use super::*;

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);
/// A fifth of a second of a loud sound, then the microphone stays open.
const SPEECH: &str = "printf '\\377\\077%.0s' $(seq 3200); exec sleep 60";
const SPOKEN: usize = 6400;
const KEYS: Modifiers = Modifiers {
    alt: false,
    ctrl: true,
    shift: true,
    mac_cmd: false,
    command: true,
};

/// A client that records what `sound` writes, and how many times it did.
fn desk_with(sound: &'static str) -> (Desk, Arc<AtomicUsize>) {
    let mut desk = Desk::new(SIZE, ALL);
    let recorded = Arc::new(AtomicUsize::new(0));
    let count = recorded.clone();
    desk.app().voice.recorders = Some(Recorders {
        programs: Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
            vec![script(sound)]
        }),
        limits: PATIENT,
    });
    (desk, recorded)
}

fn desk() -> Desk {
    desk_with(SPEECH).0
}

fn heard(app: &App) -> bool {
    match app.voice.dictation.as_ref().map(|it| &it.phase) {
        Some(Phase::Recording(recording)) => {
            recording.length() >= Duration::from_millis(SPOKEN as u64 / 32)
        }
        _ => false,
    }
}

fn over(app: &App) -> bool {
    app.voice.dictation.is_none() && app.voice.jobs.is_empty()
}

fn transcribing(app: &App) -> bool {
    let phase = app.voice.dictation.as_ref().map(|it| &it.phase);
    matches!(phase, Some(Phase::Transcribing(_)))
}

impl Desk {
    /// Presses the microphone and waits until the sound was heard.
    fn speak(&mut self) {
        self.client.click_named("Start voice input");
        self.client.wait(heard);
    }

    /// Stops, and returns what the server is given to transcribe.
    fn stop(&mut self) -> Asked {
        self.client.click("Stop");
        self.transcribed()
    }

    /// The recording the server got, past the questions before it.
    fn transcribed(&mut self) -> Asked {
        self.client.wait(|app| transcribing(app) || over(app));
        loop {
            let asked = self.next();
            if asked.path.ends_with("transcribe") {
                return asked;
            }
        }
    }

    fn next(&mut self) -> Asked {
        let asked = self.server.next();
        self.client.steps(1);
        asked
    }

    fn answer(&mut self, text: &str) {
        self.server.say("transcribe", 200, &json!({"text": text}));
        self.client.wait(over);
    }

    fn press_send(&mut self) {
        let composer = self.app().composer_rect.expect("the composer is drawn");
        self.client.click_at(composer.max - Vec2::new(33.0, 33.0));
    }

    fn write(&mut self, text: &str, caret: usize) {
        self.app().composer = text.into();
        self.client.steps(2);
        self.app().set_composer_caret(caret);
        self.client.steps(2);
    }

    fn hold(&mut self, pressed: bool) {
        self.client.harness.event(Event::Key {
            key: Key::D,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: KEYS,
        });
        self.client
            .harness
            .event(Event::ModifiersChanged(if pressed {
                KEYS
            } else {
                Modifiers::NONE
            }));
        self.client.steps(2);
        // Short until `held_long`, however slow the machine.
        self.pressed_at(Instant::now() + Duration::from_secs(3_600));
    }

    /// The shortcut has been down long enough for a press that is held.
    fn held_long(&mut self) {
        self.pressed_at(Instant::now() - controls::HELD);
    }

    fn pressed_at(&mut self, since: Instant) {
        if let Some(hold) = &mut self.app().voice.hold {
            hold.since = since;
        }
    }

    fn set(&mut self, key: &str, value: Value) {
        self.app().client_settings[key] = value;
        self.client.steps(2);
    }

    fn note(&self) -> Option<(&'static str, String)> {
        let note = self.client.harness.state().voice.note.as_ref();
        note.map(|note| (note.title, note.detail.clone()))
    }
}

#[test]
fn what_is_said_goes_where_the_cursor_is() {
    let mut desk = desk();
    desk.write("Fix  now, please", 4);
    desk.speak();
    assert!(desk.client.shows("0:00") && desk.client.shows("Stop"));
    let asked = desk.stop();
    assert_eq!(asked.path, "transcribe");
    let (options, sound) = asked.recording();
    assert_eq!(sound.len(), SPOKEN);
    assert!(sound.chunks(2).all(|sample| sample == [0xff, 0x3f]));
    // Under Automatic no language is named: the model hears which one is spoken.
    let expected = json!({"speechLanguage": "auto", "speechTranslateToEnglish": false,
        "speechCustomWords": [], "speechRemoveFillerWords": true,
        "speechSilenceFiltering": true, "speechHints": ["Parser"]});
    assert_eq!(options, expected);
    assert!(desk.client.shows("Transcribing…"));
    desk.answer(" le parser");
    assert_eq!(desk.app().composer, "Fix le parser now, please");
    assert_eq!(desk.app().caret_place().selection, 13..13);
    assert!(desk.sent().is_empty() && desk.note().is_none());
}

#[test]
fn the_draft_can_be_written_meanwhile() {
    // In the same place as before, and the cursor where it was left: before the words, or after.
    for (meanwhile, caret, written, left) in [
        (
            "First check the tests",
            6,
            "First check the parser and tests",
            6,
        ),
        (
            "check the tests today",
            21,
            "check the parser and tests today",
            32,
        ),
    ] {
        let mut desk = desk();
        desk.write("check the tests", 9);
        desk.speak();
        desk.stop();
        desk.write(meanwhile, caret);
        desk.answer("parser and");
        assert_eq!(desk.app().composer, written);
        assert_eq!(desk.app().caret_place().selection, left..left);
    }
}

#[test]
fn the_text_returns_to_the_composer_it_was_for() {
    let mut desk = desk();
    desk.write("In a:", 5);
    desk.speak();
    desk.press_send();
    desk.transcribed();
    desk.open("b");
    desk.write("In b", 4);
    assert!(desk.client.shows("for “Fix the parser”"));
    desk.answer("the words");
    assert_eq!(desk.app().composer, "In b");
    // Nothing goes to an agent out of sight, even if Send was pressed.
    assert!(desk.sent().is_empty());
    let toasts = desk.client.toasts();
    assert_eq!(toasts, ["Transcript added to its draft, not sent"]);
    desk.open("a");
    assert_eq!(desk.app().composer, "In a: the words");
}

#[test]
fn a_new_threads_draft_left_empty_is_listed_once_it_has_words() {
    let mut desk = desk();
    desk.app().select_thread(None);
    desk.client.steps(3);
    let draft = desk.app().composer_key(true);
    desk.speak();
    desk.stop();
    desk.open("b");
    desk.answer("a new idea");
    let rows = desk.app().draft_rows(Some("p"));
    let row = rows.iter().find(|row| row.key == draft).expect("the row");
    assert_eq!(row.preview, "a new idea");
    assert_eq!(row.session.project_id.as_deref(), Some("p"));
}

#[test]
fn send_ends_the_recording_and_the_message_waits_for_its_words() {
    for keyboard in [false, true] {
        let mut desk = desk();
        desk.write("Now", 3);
        desk.speak();
        if keyboard {
            let field = desk.app().cite.editor_id.expect("the composer's field");
            desk.client
                .harness
                .ctx
                .memory_mut(|m| m.request_focus(field));
            desk.client.steps(2);
            desk.client.press(Key::Enter);
        } else {
            desk.press_send();
        }
        desk.transcribed();
        assert!(desk.client.shows("Transcribing… Then sends"));
        assert!(desk.sent().is_empty());
        desk.answer("fix the parser");
        desk.client.steps(3);
        let sent = desk.sent();
        assert_eq!(sent.len(), 1, "{keyboard}");
        assert!(
            sent[0].to_string().contains("Now fix the parser"),
            "{sent:?}"
        );
        assert_eq!(desk.app().composer, "");
    }
}

#[test]
fn a_message_without_words_sends_nothing() {
    // The transcription failed: what was written stays, unsent, and can be retried.
    let mut desk = desk();
    desk.write("Now", 3);
    desk.speak();
    desk.press_send();
    let first = desk.transcribed();
    let refusal = json!({"_tag": "EnvironmentRequestInvalidError", "reason": "speech_busy"});
    desk.server.say("transcribe", 409, &refusal);
    desk.client.wait(over);
    assert!(desk.sent().is_empty());
    assert_eq!(desk.app().composer, "Now");
    let (title, detail) = desk.note().expect("a note");
    assert_eq!(title, "Still transcribing");
    assert!(desk.client.shows(title) && detail.contains("Try again shortly"));
    desk.server.hold("transcribe");
    desk.client.click("Retry");
    let again = desk.transcribed();
    assert_eq!(again.body, first.body);
    desk.answer("fix it");
    assert_eq!(desk.app().composer, "Now fix it");
    assert!(desk.sent().is_empty());
}

#[test]
fn escape_and_the_cross_drop_the_recording() {
    for escape in [true, false] {
        let mut desk = desk();
        desk.write("Now", 3);
        desk.speak();
        desk.server.paths();
        if escape {
            desk.client.press(Key::Escape);
        } else {
            desk.client.click_named("Discard the recording");
        }
        assert!(over(desk.app()));
        assert!(desk.asked_nothing());
        assert_eq!(desk.app().composer, "Now");
        assert!(desk.note().is_none());
    }
    // While it is transcribed, its answer is no longer waited for: it is not the next one's.
    let mut desk = desk();
    desk.speak();
    desk.stop();
    desk.client.press(Key::Escape);
    assert!(over(desk.app()));
    desk.speak();
    desk.server
        .say("transcribe", 200, &json!({"text": "too late"}));
    std::thread::sleep(Duration::from_millis(50));
    desk.client.steps(3);
    assert!(heard(desk.app()) && desk.app().composer.is_empty());
}

#[test]
fn the_shortcut_is_pressed_or_held() {
    // Held: the release ends it.
    let mut desk = desk();
    desk.hold(true);
    desk.client.wait(heard);
    desk.held_long();
    desk.client.steps(2);
    assert!(heard(desk.app()));
    desk.hold(false);
    desk.transcribed();
    desk.answer("held");
    assert_eq!(desk.app().composer, "held");

    // Pressed: the next press ends it.
    desk.hold(true);
    desk.hold(false);
    desk.client.wait(heard);
    desk.server.hold("transcribe");
    desk.hold(true);
    desk.hold(false);
    desk.transcribed();
    desk.answer("pressed");
    assert_eq!(desk.app().composer, "held pressed");
}

#[test]
fn the_shortcut_follows_its_setting() {
    let mut desk = desk();
    desk.set("voiceShortcutMode", json!("toggle"));
    desk.hold(true);
    desk.client.wait(heard);
    desk.held_long();
    desk.hold(false);
    desk.client.steps(3);
    assert!(heard(desk.app()), "a release ends nothing");
    desk.client.press(Key::Escape);

    desk.set("voiceShortcutMode", json!("hold"));
    desk.hold(true);
    desk.client.wait(heard);
    desk.hold(false);
    // However short.
    desk.transcribed();
}

#[test]
fn keys_that_come_up_before_the_microphone_opens_record_nothing() {
    let (mut desk, recorded) = desk_with(SPEECH);
    desk.set("voiceShortcutMode", json!("hold"));
    desk.server.hold("status");
    desk.hold(true);
    desk.asked("status");
    desk.hold(false);
    assert!(desk.app().voice.dictation.is_none());
    desk.models(PARAKEET, &[PARAKEET]);
    std::thread::sleep(Duration::from_millis(50));
    desk.client.steps(3);
    assert_eq!(recorded.load(Ordering::Relaxed), 0);
}

#[test]
fn the_language_chosen_is_named_and_automatic_never() {
    let mut desk = desk();
    for (setting, sent) in [
        (json!("fr"), "fr"),
        (json!("auto"), "auto"),
        (json!(null), "auto"),
    ] {
        desk.set("speechLanguage", setting);
        desk.server.hold("transcribe");
        desk.speak();
        let asked = desk.stop();
        assert_eq!(asked.recording().0["speechLanguage"], sent);
        desk.answer("x");
    }
    // Nor to a cloud service.
    let cloud = json!({"kind": "cloud", "environmentId": "e", "provider": "openai"});
    desk.set("voiceDestination", cloud);
    desk.speak();
    let asked = desk.stop();
    assert_eq!(asked.path, "cloud/openai/transcribe");
    assert_eq!(asked.recording().0["speechLanguage"], "auto");
}

#[test]
fn changing_language_asks_for_no_other_model() {
    let mut desk = desk();
    for language in ["fr", "en", "auto", "fr"] {
        desk.set("speechLanguage", json!(language));
        desk.server.hold("transcribe");
        desk.speak();
        desk.stop();
        desk.answer("x");
        assert!(desk.app().voice.setup.is_none());
    }
}

#[test]
fn the_dictionary_and_the_projects_words_go_with_it() {
    let mut desk = desk();
    let word = |term: &str| json!({"term": term, "aliases": []});
    desk.set("speechCustomWords", json!([word("commit"), word("Pluto")]));
    desk.app().state.config["settings"] = json!({"speechProjectCustomWords": [word("shared")],
        "projectSettingsOverrides": {"p": {"speechProjectCustomWords": [word("pluto")]}}});
    desk.speak();
    let (options, _) = {
        let asked = desk.stop();
        (asked.recording().0, ())
    };
    // The project's own spelling, and not the words of all projects, which it replaces.
    let words = json!([word("pluto"), word("commit")]);
    assert_eq!(options["speechCustomWords"], words);
}

#[test]
fn nothing_is_downloaded_before_a_button_that_says_how_much() {
    let (mut desk, recorded) = desk_with(SPEECH);
    // T3's default, which knows English alone, is not even there.
    desk.models(ENGLISH_ONLY, &[]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    assert!(desk.client.shows("Set up voice input"));
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    assert!(desk.client.mentions("Parakeet V3"));
    assert!(desk.client.mentions("to Workshop"));
    desk.client.steps(10);
    assert_eq!(desk.server.paths(), ["status", "models"]);
    // The shortcut waits for the dialog to close.
    desk.hold(true);
    desk.hold(false);
    assert!(desk.app().voice.dictation.is_none());
    assert_eq!(recorded.load(Ordering::Relaxed), 0);

    desk.catalogue(ENGLISH_ONLY, &[], &[(PARAKEET, "downloading", 369_754_288)]);
    // The progress is looked at each second of the clock, from another thread: on a loaded machine
    // that look would reach the server before the press does.
    desk.app().voice.asked_models = Some(Instant::now() + Duration::from_secs(3_600));
    desk.client.read();
    desk.client.click("Download 705 MB from Hugging Face");
    let asked = desk.asked("models/download");
    assert_eq!(asked.json(), json!({"modelId": PARAKEET}));
    desk.app().voice.asked_models = None;
    desk.client
        .wait(|app| app.voice.models.iter().flatten().any(Model::arriving));
    assert!(desk.client.shows("50% downloaded") && desk.client.shows("Cancel download"));

    // It is there, and is selected before it is used.
    let models = |active| json!({"models": super::testing::catalogue(active, &[PARAKEET], &[])});
    desk.server
        .say("models/download", 200, &models(ENGLISH_ONLY));
    desk.server.say("models/select", 200, &models(PARAKEET));
    desk.client
        .wait(|app| app.voice.jobs.is_empty() && app.voice.models.is_some());
    assert!(desk.server.paths().contains(&"models/select".to_owned()));
    assert!(desk.client.shows("Voice input is ready"));
    desk.models(PARAKEET, &[PARAKEET]);
    desk.client.read();
    desk.client.click("Start dictating");
    desk.client.wait(heard);
    assert!(desk.app().voice.setup.is_none());
}

#[test]
fn an_english_model_that_is_there_is_not_enough_for_two_languages() {
    let mut desk = desk();
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    assert!(
        desk.client
            .shows("Parakeet Unified understands only English.")
    );
    // Whoever speaks English alone says so, and downloads nothing.
    desk.client.read();
    desk.client.click("I dictate only in English");
    assert_eq!(desk.app().client_settings["speechLanguage"], "en");
    assert!(desk.client.shows("Voice input is ready"));
    desk.client.read();
    desk.client.click("Start dictating");
    desk.client.wait(heard);
    assert!(
        !desk
            .server
            .paths()
            .iter()
            .any(|path| path.starts_with("models/"))
    );
}

/// The dialog comes by itself, and changes what it offers as the models come and go.
#[test]
fn a_model_that_was_just_offered_is_not_taken_unread() {
    let mut desk = desk();
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY, TURBO]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    desk.server.paths();
    desk.client.click("Use Whisper Turbo");
    desk.client.click("I dictate only in English");
    assert!(desk.asked_nothing());
    assert_ne!(desk.app().client_settings["speechLanguage"], "en");
    desk.client.read();
    desk.client.click("Use Whisper Turbo");
    assert_eq!(desk.server.next().path, "models/select");
}

#[test]
fn a_model_that_is_there_is_used_rather_than_another_downloaded() {
    let mut desk = desk();
    desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY, TURBO]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    assert!(desk.client.shows("Whisper Turbo is already on Workshop."));
    desk.server.paths();
    desk.client.read();
    desk.client.click("Use Whisper Turbo");
    let asked = desk.server.next();
    assert_eq!(asked.path, "models/select");
    assert_eq!(asked.json(), json!({"modelId": TURBO}));
}

#[test]
fn a_download_that_fails_or_is_given_up_says_so() {
    let mut desk = desk();
    desk.models(ENGLISH_ONLY, &[]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    desk.server.say(
        "models/download",
        500,
        &json!({"message": "The disk is full."}),
    );
    desk.client.read();
    desk.client.click("Download 705 MB from Hugging Face");
    desk.settle();
    assert!(desk.client.mentions("Could not download the model."));
    assert!(desk.client.mentions("The disk is full."));

    // Given up: no error, and the button is there again.
    desk.server.hold("models/download");
    desk.catalogue(ENGLISH_ONLY, &[], &[(PARAKEET, "downloading", 1000)]);
    desk.client.read();
    desk.client.click("Download 705 MB from Hugging Face");
    desk.client
        .wait(|app| app.voice.models.iter().flatten().any(Model::arriving));
    let none = json!({"models": super::testing::catalogue(ENGLISH_ONLY, &[], &[])});
    desk.server.say("models/cancel", 200, &none);
    desk.server.say("models", 200, &none);
    desk.client.read();
    desk.client.click("Cancel download");
    desk.server.say("models/download", 200, &none);
    desk.settle();
    assert!(desk.client.shows("Download 705 MB from Hugging Face"));
    assert!(
        desk.app().voice.trouble.is_none(),
        "{:?}",
        desk.app().voice.trouble
    );
}

#[test]
fn a_client_without_the_right_downloads_nothing() {
    let mut desk = Desk::new(SIZE, &["orchestration:operate"]);
    desk.models(ENGLISH_ONLY, &[]);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.setup.is_some());
    assert!(desk.client.shows("Needs an admin to download."));
    desk.client.click("Download 705 MB from Hugging Face");
    desk.settle();
    assert_eq!(desk.server.paths(), ["status", "models"]);

    let mut desk = Desk::new(SIZE, &["orchestration:read"]);
    desk.client.click_named("Start voice input");
    desk.client.steps(2);
    let (title, detail) = desk.note().expect("a note");
    assert_eq!(title, "Voice input unavailable");
    assert!(detail.contains("orchestration:operate") && desk.asked_nothing());
}

#[test]
fn what_is_missing_to_record_is_said() {
    // No program: the system's are never looked for in a test.
    let mut desk = Desk::new(SIZE, ALL);
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.note.is_some());
    let (title, detail) = desk.note().unwrap();
    assert_eq!(title, "No recorder found");
    assert!(detail.contains("pw-record") && detail.contains("ffmpeg"));
    assert!(desk.client.shows("Record again"));

    let (mut desk, recorded) = desk_with("echo 'no target node available' >&2; exit 1");
    desk.client.click_named("Start voice input");
    desk.client.wait(|app| app.voice.note.is_some());
    let (title, detail) = desk.note().unwrap();
    assert_eq!(title, "Couldn’t start");
    assert!(detail.ends_with("no target node available"));
    desk.client.click("Record again");
    desk.client.wait(|app| app.voice.note.is_some());
    assert_eq!(recorded.load(Ordering::Relaxed), 2);
    desk.client.click_named("Dismiss");
    assert!(desk.note().is_none());
}

#[test]
fn a_silent_microphone_is_not_transcribed() {
    let (mut desk, _) = desk_with("head -c 6400 /dev/zero; exec sleep 60");
    desk.speak();
    desk.client.click("Stop");
    desk.client.steps(2);
    let (title, detail) = desk.note().unwrap();
    assert_eq!(title, "No speech heard");
    assert!(detail.contains("muted"));

    // The server heard noise, but no word.
    let (mut desk, _) = desk_with(SPEECH);
    desk.speak();
    desk.stop();
    desk.answer(" ");
    assert_eq!(desk.note().unwrap().0, "No speech heard");
    assert_eq!(desk.app().composer, "");
    // It goes away by itself, and wakes the client for that.
    assert!(desk.client.frame(0.0) <= QUIET_NOTE);
    desk.app().voice.note.as_mut().unwrap().since -= QUIET_NOTE;
    desk.client.steps(1);
    assert!(desk.note().is_none());
}

#[test]
fn a_recording_ends_after_five_minutes_and_is_kept() {
    let (mut desk, _) = desk_with("yes; exec sleep 60");
    desk.client.click_named("Start voice input");
    let asked = desk.transcribed();
    assert_eq!(asked.recording().1.len(), pluto_core::voice::LONGEST);
    assert_eq!(desk.client.toasts(), ["Recording stopped"]);
    desk.answer("all of it");
    assert_eq!(desk.app().composer, "all of it");
}

#[test]
fn a_microphone_unplugged_keeps_what_was_said() {
    let (mut desk, _) = desk_with("printf '\\377\\077%.0s' $(seq 800)");
    desk.client.click_named("Start voice input");
    let asked = desk.transcribed();
    assert_eq!(asked.recording().1.len(), 1600);
    assert_eq!(desk.client.toasts(), ["Recording interrupted"]);
}

#[test]
fn nothing_is_recorded_out_of_sight() {
    let mut desk = desk();
    desk.write("Now", 3);
    desk.speak();
    desk.app().open_settings_page(0);
    desk.client.steps(3);
    // It ended, and what was said is not lost.
    desk.transcribed();
    desk.answer("fix it");
    assert_eq!(desk.app().composer, "Now fix it");

    // Another thread has a composer too, which shows it.
    let mut desk = self::desk();
    desk.speak();
    desk.open("b");
    assert!(heard(desk.app()));
    assert!(desk.client.shows("for “Fix the parser”"));
}

#[test]
fn another_server_gets_none_of_it() {
    let mut desk = desk();
    desk.write("Now", 3);
    desk.speak();
    desk.stop();
    desk.app().forget_server();
    assert!(over(desk.app()) && desk.app().voice.models.is_none());
    desk.server
        .say("transcribe", 200, &json!({"text": "from the other"}));
    std::thread::sleep(Duration::from_millis(50));
    desk.client.steps(3);
    assert_eq!(desk.app().composer, "Now");
    // The recorder of the test stays.
    assert!(desk.app().voice.recorders.is_some());
}

#[test]
fn a_lost_connection_keeps_the_recording_to_send_again() {
    let mut desk = desk();
    desk.speak();
    let first = desk.stop();
    desk.server.say("transcribe", 503, &json!({}));
    desk.client.wait(over);
    let (title, detail) = desk.note().unwrap();
    assert_eq!(
        (title, detail.as_str()),
        ("Transcription failed", "The server answered 503.")
    );
    desk.server.hold("transcribe");
    desk.client.click("Retry");
    assert_eq!(desk.transcribed().body, first.body);
}

#[test]
fn a_server_without_speech_shows_no_microphone_and_is_asked_nothing() {
    let mut desk = desk();
    for capabilities in [json!({}), json!({"threadSettlement": true})] {
        desk.announce(capabilities);
        desk.open("a");
        assert!(!desk.client.has_named("Start voice input"));
        desk.hold(true);
        desk.hold(false);
        assert!(desk.app().voice.dictation.is_none());
        assert!(desk.asked_nothing());
    }
    // Turned off, there is none either.
    desk.announce(json!({"voiceTranscription": true}));
    desk.set("voiceDestination", json!("off"));
    assert!(!desk.client.has_named("Start voice input"));
}

#[test]
fn a_destination_that_cannot_be_used_leads_to_the_settings() {
    let cloud =
        |provider: &str| json!({"kind": "cloud", "environmentId": "e", "provider": provider});
    for (destination, said) in [
        (cloud("xai"), "Add your xAI API key in Settings → Voice."),
        (
            cloud("newcomer"),
            "does not know how to transcribe with “newcomer”",
        ),
    ] {
        let (mut desk, recorded) = desk_with(SPEECH);
        desk.set("voiceDestination", destination);
        desk.client.click_named("Start voice input");
        desk.client.wait(|app| app.voice.note.is_some());
        let (_, detail) = desk.note().unwrap();
        assert!(detail.contains(said), "{detail}");
        assert_eq!(recorded.load(Ordering::Relaxed), 0);
        desk.client.click("Settings");
        assert_eq!(desk.app().settings_page, Some(VOICE_PAGE));
    }
    // A cloud service that has its key records at once.
    let (mut desk, _) = desk_with(SPEECH);
    desk.set("voiceDestination", cloud("openai"));
    desk.speak();
    let path = desk.stop().path;
    assert_eq!(path, "cloud/openai/transcribe");
    let refusal = json!({"_tag": "CloudSpeechError", "provider": "openai",
        "reason": "rejected-key"});
    desk.server.say("cloud/openai/transcribe", 502, &refusal);
    desk.client.wait(over);
    let (_, detail) = desk.note().unwrap();
    assert!(detail.contains("OpenAI rejected this API key."), "{detail}");
    assert!(desk.client.shows("Retry") && desk.client.shows("Settings"));
}

#[test]
fn a_transcript_is_cleaned_only_when_asked() {
    let mut desk = desk();
    desk.set("speechCleanup", json!(true));
    desk.write("Dear team,  thanks", 11);
    desk.speak();
    desk.stop();
    desk.server
        .say("transcribe", 200, &json!({"text": "um the build is green"}));
    let asked = desk.asked("post-process");
    let body = asked.json();
    assert_eq!(body["transcript"], "um the build is green");
    let draft = json!({"text": "Dear team,  thanks", "selection": {"start": 11, "end": 11}});
    assert_eq!(body["draft"], draft);
    let prompt = json!({"mode": "default", "customInstructions": ""});
    assert_eq!(body["options"]["speechPostProcessingPrompt"], prompt);
    assert!(desk.client.shows("Cleaning up…"));
    desk.server
        .say("post-process", 200, &json!({"text": "The build is green."}));
    desk.client.wait(over);
    assert_eq!(desk.app().composer, "Dear team, The build is green. thanks");
}

#[test]
fn a_cleanup_that_fails_or_is_skipped_leaves_the_words() {
    for skipped in [false, true] {
        let mut desk = desk();
        desk.set("speechCleanup", json!(true));
        desk.speak();
        desk.stop();
        desk.server
            .say("transcribe", 200, &json!({"text": "as spoken"}));
        desk.asked("post-process");
        if skipped {
            desk.client.click("Skip");
        } else {
            desk.server
                .say("post-process", 500, &json!({"message": "No quota left."}));
        }
        desk.client.wait(over);
        assert_eq!(desk.app().composer, "as spoken");
        let toasts = desk.client.toasts();
        if skipped {
            assert!(toasts.is_empty());
        } else {
            assert_eq!(toasts, ["Transcript cleanup failed"]);
        }
    }
}

#[test]
fn nothing_runs_once_the_words_are_there() {
    let mut desk = desk();
    desk.speak();
    desk.stop();
    desk.answer("done");
    desk.server.paths();
    assert!(desk.client.rest() > Duration::from_secs(1));
    assert!(desk.asked_nothing());
    // Nor while a recording is prepared for or a refusal is shown.
    desk.server.say("transcribe", 503, &json!({}));
    desk.speak();
    desk.client.click("Stop");
    desk.client.wait(over);
    assert!(desk.note().is_some());
    assert!(desk.client.rest() > Duration::from_secs(1));
}

#[test]
fn nothing_said_is_written_in_a_debug_text() {
    let sound = Sound(Arc::new(vec![1, 2, 3, 4]));
    assert!(!format!("{sound:?}").contains('['));
}

/// Pictures of the composer and of the dialog, for whoever wants to look at them.
#[test]
fn pictures() {
    for (width, height) in [(1440.0, 900.0), (720.0, 900.0), (360.0, 740.0)] {
        // Forty-two chunks, louder and softer.
        let (mut desk, _) = desk_with(
            "for i in 1 2 3 4 5 6; do for v in 010 040 020 005 060 030 015; do \
             printf \"\\\\377\\\\$v%.0s\" $(seq 800); done; done; exec sleep 60",
        );
        desk.client.harness.set_size(Vec2::new(width, height));
        desk.write("Relis la fonction et ajoute un test.", 36);
        desk.client.picture("composer-rest");
        desk.client.click_named("Start voice input");
        desk.client.wait(
            |app| match app.voice.dictation.as_ref().map(|it| &it.phase) {
                Some(Phase::Recording(recording)) => recording.length().as_millis() >= 2000,
                _ => false,
            },
        );
        desk.client.picture("composer-recording");
        // The same, heard by another computer, for another thread.
        desk.open("b");
        let near = std::mem::replace(&mut desk.app().connect.server, "http://203.0.113.7".into());
        desk.client.picture("composer-recording-far");
        desk.app().connect.server = near;
        desk.open("a");
        assert_eq!(desk.app().composer, "Relis la fonction et ajoute un test.");
        desk.client.click("Stop");
        desk.client.wait(transcribing);
        desk.client.picture("composer-transcribing");
        desk.server.say("transcribe", 503, &json!({}));
        desk.client.wait(over);
        desk.client.picture("composer-refused");
        desk.client.click_named("Dismiss");
        desk.models(ENGLISH_ONLY, &[ENGLISH_ONLY]);
        desk.client.click_named("Start voice input");
        desk.client.wait(|app| app.voice.setup.is_some());
        desk.client.picture("composer-setup");
        desk.client.press(Key::Escape);
        desk.models(SENSEVOICE, &[SENSEVOICE]);
        desk.client.click_named("Start voice input");
        desk.client.wait(|app| app.voice.setup.is_some());
        desk.client.picture("composer-setup-few");
    }
}

/// A composer that listens, or whose words are still to come, does not fold under a scroll.
#[test]
fn what_is_dictated_stays_in_sight() {
    let mut desk = desk();
    let scroll = |desk: &mut Desk| {
        let now = desk.client.harness.ctx.input(|i| i.time);
        desk.app().timeline_view.fold.scrolled(100.0, false, now);
        // Past the pause that ends a scroll.
        desk.client.steps(10);
        desk.app().timeline_view.fold.shown
    };
    assert_eq!(scroll(&mut desk), 1.0);
    desk.app().timeline_view.fold.open(0.0);
    desk.client.steps(3);
    desk.speak();
    assert_eq!(scroll(&mut desk), 0.0);
    desk.stop();
    assert_eq!(scroll(&mut desk), 0.0);
    desk.answer("words");
    assert_eq!(scroll(&mut desk), 0.0);
    desk.app().composer.clear();
    assert_eq!(scroll(&mut desk), 1.0);
}
