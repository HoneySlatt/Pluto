//! Answers read aloud in the client's window, with scripts in place of the loudspeaker and a server
//! that says what the tests wish.

use eframe::egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Shape, Vec2};
use serde_json::Value;

use super::testing::{Machine, says, until};
use super::*;
use crate::theme;
use crate::ui::markdown::read_aloud::tests::tinted as marks;
use crate::ui::settings_parts::testing::Client;
use crate::ui::voice::testing::{ALL, Desk, PARAKEET, recorded};

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);
const TEXT: &str = "Read these seven words one after another.";
/// How long each word lasts, in seconds, for the tests that wait for the next ones.
const EACH: f64 = 0.4;
/// The same for the others: the sound does not end under them, however busy the machine is.
const SLOW: f64 = 5.0;
const CATALOG: &str = "synthesis/elevenlabs/models";
const STREAM: &str = "synthesis/elevenlabs/stream";

/// The client on a thread with answers, and the programs that play them.
struct Reader {
    desk: Desk,
    machine: Machine,
}

fn answer(id: &str, ordinal: usize, text: &str, streaming: bool) -> Value {
    let at = "2026-12-25T10:00:00.000Z";
    let status = if streaming { "running" } else { "completed" };
    let item = json!({"id": id, "threadId": "a", "runId": format!("run-{id}"), "ordinal": ordinal,
        "status": status, "startedAt": at, "updatedAt": at, "type": "assistant_message",
        "messageId": id, "text": text, "streaming": streaming});
    json!({"position": ordinal, "visibility": "local", "sourceThreadId": "a", "sourceItemId": id,
        "item": item})
}

fn chosen(service: &str) -> Value {
    json!({"provider": service, "environmentId": "e"})
}

impl Reader {
    /// Before the answer `m`, which ElevenLabs reads slowly.
    fn new(name: &str, text: &str) -> Self {
        Self::saying(name, text, SLOW)
    }

    /// The same, each word said for so long.
    fn saying(name: &str, text: &str, each: f64) -> Self {
        let mut reader = Self {
            desk: Desk::new(SIZE, ALL),
            machine: Machine::new(name),
        };
        reader.desk.app().read_aloud.play_with(&reader.machine);
        reader.app().client_settings[SETTING] = chosen("elevenlabs");
        says(&reader.desk.server, text, each);
        reader.show(vec![answer("m", 1, text, false)]);
        reader
    }

    fn show(&mut self, answers: Vec<Value>) {
        self.desk.show(&json!({"visibleTurnItems": answers}));
    }

    fn app(&mut self) -> &mut App {
        self.desk.app()
    }

    fn client(&mut self) -> &mut Client {
        &mut self.desk.client
    }

    fn wait(&mut self, done: impl Fn(&App) -> bool) {
        self.client().wait(done);
    }

    /// Starts to read the last answer drawn, and waits for its first word.
    fn read(&mut self) {
        self.client().click_named("Read aloud");
        self.wait(|app| word(app).is_some());
    }

    /// The text under the tint of the word being said.
    fn marked(&self) -> String {
        tinted(&self.desk.client, 0.55)
    }

    /// No program is left of what was read.
    fn silent(&self) {
        until("the end of the programs", || self.machine.programs().1 == 0);
    }

    fn pause(&mut self) {
        self.client().click_named("Pause reading");
        assert!(self.client().shows("Paused"));
        self.silent();
    }
}

/// Turns the wheel over the thread.
fn wheel(reader: &mut Reader, by: f32) {
    let window = reader.client().harness.ctx.content_rect();
    reader
        .client()
        .harness
        .event(Event::PointerMoved(window.center()));
    reader.client().harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: Vec2::new(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    reader.client().steps(30);
}

/// The word being said.
fn word(app: &App) -> Option<String> {
    let (speech, word) = app.read_aloud.current.as_ref()?.reading.word()?;
    Some(speech.text(word))
}

fn reads(app: &App) -> bool {
    app.read_aloud.current.is_some()
}

/// The text that is under a tint of this strength.
fn tinted(client: &Client, alpha: f32) -> String {
    marks(&client.harness.output().shapes, alpha)
}

#[test]
fn an_answer_is_read_to_its_end_its_words_marked() {
    let mut reader = Reader::saying("whole", TEXT, EACH);
    reader.desk.server.hold("synthesis/audio");
    reader.client().click_named("Read aloud");
    assert!(reader.client().shows("Preparing to read"));
    assert!(reader.client().has_named("Cancel speech generation"));
    assert_eq!(reader.marked(), "");
    says(&reader.desk.server, TEXT, EACH);
    reader.wait(|app| word(app).is_some_and(|word| word != "Read"));
    assert!(reader.client().shows("Reading aloud"));
    // The frame may come a word later than the look.
    let now = word(reader.app());
    reader.client().steps(1);
    let marked = reader.marked();
    let next = !marked.is_empty() && marked != "Read" && TEXT.contains(&marked);
    assert!(next, "{marked} at {now:?}");
    assert_eq!(tinted(&reader.desk.client, 0.22), TEXT);
    reader.wait(|app| !reads(app));
    assert!(!reader.client().shows("Reading aloud"));
    assert!(reader.client().has_named("Read aloud"));
    assert_eq!(reader.client().toasts(), [""; 0]);
    assert!(reader.machine.has("over"));
    reader.silent();
}

#[test]
fn a_second_press_gives_up_what_the_first_asked() {
    let mut reader = Reader::new("double", TEXT);
    reader.desk.server.hold(CATALOG);
    reader.client().click_named("Read aloud");
    assert!(reads(reader.app()));
    reader.client().click_named("Cancel speech generation");
    assert!(!reads(reader.app()));
    // Read again, it is heard, and once.
    says(&reader.desk.server, TEXT, SLOW);
    reader.read();
    assert_eq!(reader.machine.programs(), (2, 2));
    assert_eq!(reader.client().toasts(), [""; 0]);
    let streams = reader.desk.server.paths();
    let streams = streams.iter().filter(|path| *path == STREAM);
    assert_eq!(streams.count(), 1);
}

#[test]
fn another_answer_takes_the_place_of_the_one_read() {
    let mut reader = Reader::new("other", TEXT);
    let second = "Another answer says other words here.";
    reader.show(vec![
        answer("m", 1, TEXT, false),
        answer("n", 2, second, false),
    ]);
    reader.read();
    assert_eq!(
        reader.app().read_aloud.current.as_ref().unwrap().message,
        "n"
    );
    says(&reader.desk.server, TEXT, SLOW);
    // The first one's button is the only one left with this name.
    reader.read();
    assert_eq!(
        reader.app().read_aloud.current.as_ref().unwrap().message,
        "m"
    );
    until("the end of the first programs", || {
        reader.machine.programs().1 == 2
    });
    assert_eq!(tinted(&reader.desk.client, 0.22), TEXT);
}

#[test]
fn a_reading_ends_with_what_it_reads() {
    let mut reader = Reader::new("ends", TEXT);
    let answers = || vec![answer("m", 1, TEXT, false)];
    type End<'a> = (&'a str, &'a dyn Fn(&mut Reader));
    let ends: [End; 5] = [
        ("its thread left", &|reader| {
            reader.desk.open("b");
            reader.desk.open("a");
        }),
        ("the answer taken back", &|reader| reader.show(vec![])),
        ("another voice", &|reader| {
            reader.app().client_settings[SETTING]["voice"] = json!("rachel");
        }),
        ("another server", &|reader| {
            let address = reader.app().connect.server.clone();
            reader.app().forget_server();
            reader.app().connect.server = address;
        }),
        ("its thread deleted", &|reader| reader.desk.delete("a")),
    ];
    for (what, end) in ends {
        if what == "its thread deleted" {
            // The server left took the threads with it.
            reader = Reader::new("deleted", TEXT);
        }
        reader.show(answers());
        reader.read();
        end(&mut reader);
        reader.client().steps(2);
        assert!(!reads(reader.app()), "{what}");
        reader.silent();
        assert!(
            !reader.client().toasts().contains(&UNREAD.to_owned()),
            "{what}"
        );
    }
}

#[test]
fn nothing_plays_once_the_window_is_closed() {
    let mut reader = Reader::new("closed", TEXT);
    reader.read();
    let Reader { desk, machine } = reader;
    drop(desk);
    until("the end of the programs", || machine.programs().1 == 0);
    assert!(!machine.has("over"));
}

#[test]
fn a_lost_connection_leaves_the_sound_that_came() {
    let mut reader = Reader::saying("lost", TEXT, EACH);
    reader.read();
    reader.desk.lose_connection();
    assert!(reads(reader.app()));
    reader.wait(|app| !reads(app));
    assert!(reader.machine.has("over"));
    assert!(!reader.client().toasts().contains(&UNREAD.to_owned()));
    // Another is not asked for.
    reader.desk.server.paths();
    reader.client().click_named("Read aloud");
    assert!(reader.client().mentions("Environment disconnected."));
    assert_eq!(reader.desk.server.paths(), [""; 0]);
}

#[test]
fn a_refusal_is_told_and_kept_on_the_button() {
    let mut reader = Reader::new("refused", TEXT);
    let why = "Add your ElevenLabs API key in Settings → Voice.";
    let refusal = json!({"_tag": "SpeechSynthesisError", "provider": "elevenlabs",
        "reason": "missing-key"});
    reader.desk.server.say(STREAM, 401, &refusal);
    reader.client().click_named("Read aloud");
    reader.wait(|app| !reads(app));
    assert_eq!(reader.client().toasts(), [UNREAD]);
    assert!(reader.client().mentions(why));
    let unread = reader.app().read_aloud.unread.clone();
    assert_eq!(unread, Some(("m".into(), why.into())));
    // The next press asks again.
    says(&reader.desk.server, TEXT, SLOW);
    reader.read();
    assert_eq!(reader.app().read_aloud.unread, None);
}

#[test]
fn the_reading_stops_before_the_microphone_opens() {
    let mut reader = Reader::new("dictated", TEXT);
    reader.read();
    reader.desk.microphone("exec sleep 60");
    reader.client().click_named("Start voice input");
    assert!(!reads(reader.app()));
    reader.silent();
}

/// It would be heard as if it was spoken.
#[test]
fn nothing_is_read_while_a_dictation_is_open() {
    let mut reader = Reader::new("dictating", TEXT);
    reader
        .desk
        .microphone("printf '\\377\\077%.0s' $(seq 3200); exec sleep 60");
    reader.app().client_settings["speechCleanup"] = json!(true);
    let server = &reader.desk.server;
    let status = json!({"supported": true, "state": "ready", "modelId": PARAKEET,
        "model": "Parakeet", "languages": ["en", "fr"], "supportsLanguageDetection": true});
    server.hold("status");
    server.hold("transcribe");
    server.hold("post-process");
    server.paths();
    reader.client().click_named("Start voice input");
    // Each step, and what leads to the next one.
    type Next<'a> = &'a dyn Fn(&mut Reader);
    let steps: [(&str, Next); 4] = [
        ("Starting…", &|reader| {
            reader.desk.server.say("status", 200, &status);
        }),
        ("Stop voice input", &|reader| {
            // Until there is something to transcribe.
            reader.wait(|app| recorded(app) >= Duration::from_millis(200));
            reader.client().click_named("Stop voice input");
        }),
        ("Transcribing…", &|reader| {
            let text = json!({"text": "as spoken"});
            reader.desk.server.say("transcribe", 200, &text);
        }),
        ("Cleaning up…", &|reader| {
            reader.client().click("Skip");
        }),
    ];
    let why = "A dictation is open. Finish or discard it first.";
    for (step, next) in steps {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !reader.client().has_named(step) {
            assert!(Instant::now() < deadline, "{step} never came");
            reader.client().steps(1);
        }
        reader.app().toasts = Default::default();
        reader.client().click_named("Read aloud");
        assert!(!reads(reader.app()), "{step}");
        assert_eq!(reader.client().toasts(), [UNREAD], "{step}");
        assert!(reader.client().mentions(why), "{step}");
        let ctx = reader.client().harness.ctx.clone();
        reader.app().read_from(&ctx, "m", (0, 0, 0));
        assert!(!reads(reader.app()), "{step}");
        reader.app().read_sample(&ctx);
        assert!(!reads(reader.app()), "{step}");
        assert_eq!(reader.app().read_aloud.unread_sample.as_deref(), Some(why));
        next(&mut reader);
    }
    reader.wait(|app| !app.voice.dictating());
    assert_eq!(reader.app().composer, "as spoken");
    let asked = reader.desk.server.paths();
    assert!(
        !asked.iter().any(|path| path.starts_with("synthesis")),
        "{asked:?}"
    );
    // It is over, and so is what it forbade.
    assert_eq!(reader.app().read_aloud.unread, None);
    reader.read();
}

#[test]
fn a_press_on_a_word_reads_from_there() {
    let mut reader = Reader::new("pressed", TEXT);
    reader.read();
    reader.pause();
    let place = |reader: &Reader, wanted: &str| {
        let shapes = &reader.desk.client.harness.output().shapes;
        let found = shapes.iter().find_map(|clipped| match &clipped.shape {
            Shape::Text(text) if text.galley.text() == TEXT => Some(text.clone()),
            _ => None,
        });
        let text = found.expect("the answer");
        let at = TEXT.find(wanted).unwrap() + 2;
        let cursor = egui::text::CCursor::new(at);
        text.pos + text.galley.pos_from_cursor(cursor).center().to_vec2()
    };
    let another = place(&reader, "another");
    let programs = reader.machine.programs();
    reader.client().click_at(another);
    let moved = |app: &App| word(app).is_some_and(|word| word.starts_with("another"));
    reader.wait(moved);
    // The word under the pointer has a line of the same tint.
    reader.client().harness.event(Event::PointerGone);
    reader.client().steps(2);
    // It moved there, and is still paused.
    assert_eq!(reader.marked(), "another.");
    assert!(reader.client().shows("Paused"));
    assert_eq!(reader.machine.programs(), programs);
    reader.client().click_named("Resume reading");
    until("the sound from there", || {
        !reader.machine.heard().is_empty()
    });
    reader.client().steps(1);
    assert!(moved(reader.app()) && reader.client().shows("Reading aloud"));
    // While it reads, it goes on from the word pressed.
    let words = place(&reader, "words");
    reader.client().click_at(words);
    reader.wait(|app| word(app).as_deref() == Some("words"));
    assert!(reader.client().shows("Reading aloud"));
    assert_eq!(reader.client().toasts(), [""; 0]);
    // The sound was there: the server was not asked for another.
    let streams = reader.desk.server.paths();
    assert_eq!(streams.iter().filter(|path| *path == STREAM).count(), 1);
    // With a key held, a press is for something else.
    reader.pause();
    let these = place(&reader, "these");
    let held = Modifiers::SHIFT;
    reader.client().harness.event(Event::PointerMoved(these));
    reader.client().steps(1);
    for pressed in [true, false] {
        reader.client().harness.event_modifiers(
            Event::PointerButton {
                pos: these,
                button: PointerButton::Primary,
                pressed,
                modifiers: held,
            },
            held,
        );
    }
    reader.client().steps(3);
    assert!(reader.client().shows("Paused"));
}

#[test]
fn a_selection_is_read_from_its_start() {
    let text = "First comes this.\n\n- An item with **bold** words\n- `code` too, then the rest";
    let mut reader = Reader::new("selected", text);
    let texts = reader.client().texts();
    let find = |wanted: &str| {
        let found = texts.iter().find(|(text, _)| text.contains(wanted));
        found.unwrap_or_else(|| panic!("no {wanted}: {texts:?}")).1
    };
    let last = find("then the rest");
    let from = Pos2::new(last.right() - 30.0, last.center().y);
    let to = Pos2::new(last.right() - 1.0, last.center().y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for event in [
        Event::PointerMoved(from),
        button(from, true),
        Event::PointerMoved(to),
        button(to, false),
    ] {
        reader.client().harness.event(event);
        reader.client().steps(1);
    }
    reader.client().steps(4);
    reader.client().click("Read from here");
    let asked = loop {
        let asked = reader.desk.server.next();
        if asked.path == STREAM {
            break asked.json();
        }
    };
    // The sentence is said again for its tone, and heard from the word wished.
    let (text, from) = (&asked["text"], &asked["from"]);
    let text = text.as_str().expect("the text").encode_utf16();
    let heard: Vec<u16> = text.skip(from.as_u64().unwrap_or(0) as usize).collect();
    assert_eq!(String::from_utf16_lossy(&heard), "rest.", "{asked}");
}

#[test]
fn nothing_runs_nor_is_drawn_while_it_is_paused() {
    let mut reader = Reader::saying("paused", TEXT, EACH);
    reader.read();
    reader.pause();
    let rest = reader.client().rest();
    assert!(rest > Duration::from_secs(1), "{rest:?}");
    let marked = reader.marked();
    assert_ne!(marked, "");
    reader.client().click_named("Resume reading");
    reader.wait(|app| !reads(app));
    assert!(reader.machine.has("over"));
}

/// One frame for each word and a few for the bar's own changes, whatever the display's rate.
#[test]
fn a_word_costs_a_frame() {
    let text = "One two three four five six seven eight nine ten.";
    let mut reader = Reader::saying("frames", text, EACH);
    reader.read();
    // The toolbars and the pointer's own frames are over.
    reader.client().harness.event(Event::PointerGone);
    reader.client().steps(60);
    let start = Instant::now();
    let frames = reader.desk.live(|client| !reads(client.harness.state()));
    let words = (start.elapsed().as_secs_f64() / EACH).ceil() as usize;
    assert!(frames <= words + 12, "{frames} frames for {words} words");
}

#[test]
fn the_bar_changes_the_speed_and_stops() {
    let mut reader = Reader::new("bar", TEXT);
    reader.app().client_settings[SETTING]["later"] = json!({"kept": [1]});
    reader.read();
    reader.client().click_named("Read-aloud speed");
    reader.client().click("1.5×");
    let saved = reader.app().client_settings[SETTING].clone();
    let whole = json!({"provider": "elevenlabs", "environmentId": "e", "model": "", "voice": "",
        "speed": 1.5, "language": "auto", "skipCodeBlocks": true, "backgroundPlayback": true,
        "later": {"kept": [1]}});
    assert_eq!(saved, whole);
    // It goes on, without another sound.
    reader.client().steps(3);
    assert!(reads(reader.app()));
    assert!(reader.client().shows("1.5×"));
    let streams = reader.desk.server.paths();
    assert_eq!(streams.iter().filter(|path| *path == STREAM).count(), 1);
    reader.client().click_named("Pause reading");
    // The bar's comes after the answer's, which resumes.
    reader.client().click_named("Stop reading");
    assert!(!reads(reader.app()));
    assert_eq!(reader.app().reading_bar_height(), 0.0);
    reader.silent();
}

#[test]
fn a_long_answer_is_followed_until_the_reader_scrolls() {
    let paragraph = "Some words to fill a line of this answer, and then a few more of them.";
    let text = vec![paragraph; 80].join("\n\n");
    let mut reader = Reader::saying("followed", &text, EACH);
    let view = reader.app().timeline_view.viewport;
    assert!(view > 300.0);
    // The thread is at its end, and the first word far above it.
    reader.read();
    reader.client().steps(60);
    let tint = |reader: &Reader| {
        let color = theme::alpha(theme::BLUE_500, 0.55);
        let shapes = &reader.desk.client.harness.output().shapes;
        shapes.iter().find_map(|clipped| match &clipped.shape {
            Shape::Rect(shape) if shape.fill == color => {
                Some(clipped.clip_rect.contains_rect(shape.rect))
            }
            _ => None,
        })
    };
    assert_eq!(tint(&reader), Some(true));
    assert!(!reader.client().shows("Jump to current"));
    reader.pause();
    // Scrolled away, it stays where the reader went.
    wheel(&mut reader, -2_000.0);
    assert_ne!(tint(&reader), Some(true));
    reader.client().click_named("Resume reading");
    let was = word(reader.app());
    reader.wait(|app| word(app).is_some_and(|word| Some(word) != was));
    reader.client().steps(30);
    assert_ne!(tint(&reader), Some(true));
    reader.client().click("Jump to current");
    reader.client().steps(60);
    assert_eq!(tint(&reader), Some(true));
    assert!(!reader.client().shows("Jump to current"));
}

/// The next word does not take the reader back from where they went without the wheel.
#[test]
fn a_reader_who_goes_elsewhere_is_left_there() {
    let paragraph = "Some words to fill a line of this answer, and then a few more of them.";
    let mut text = vec![paragraph; 120];
    text[60] = "Crêpes in Osaka.";
    let text = text.join("\n\n");
    let prompt = |id: &str, ordinal: usize| {
        let mut prompt = answer(id, ordinal, "And then?", false);
        prompt["item"]["type"] = json!("user_message");
        prompt
    };
    type Go = fn(&mut Reader);
    let ways: [(&str, Go); 4] = [
        ("a message found", |reader| {
            reader.app().open_found("a", "m", "osaka");
        }),
        ("words found in the thread", |reader| {
            reader.app().state.config["threadFind"] = json!(true);
            reader.app().open_thread_find();
            reader.app().find.query = "osaka".into();
            reader.client().steps(30);
            let found = json!({"entryId": "m", "runId": null, "occurrence": 0});
            let found = json!({"snapshotSequence": 1, "totalMatches": 1, "activeIndex": 0,
                "match": found, "navigation": []});
            let key = format!("thread-find:{}", reader.app().find_keys);
            assert!(reader.app().thread_find_result(&key, &Ok(found)));
        }),
        ("the end", |reader| {
            reader.client().click("Scroll to end");
        }),
        ("the next turn", |reader| {
            reader.app().timeline_view.turn = Some(true);
        }),
    ];
    let mut taken_back = Vec::new();
    for (way, go) in ways {
        let mut reader = Reader::saying("elsewhere", &text, EACH);
        let read = answer("m", 2, &text, false);
        reader.show(vec![prompt("t", 1), read, prompt("u", 3)]);
        reader.read();
        reader.client().steps(60);
        let read_at = reader.app().timeline_view.offset;
        go(&mut reader);
        reader.client().steps(30);
        let there = reader.app().timeline_view.offset;
        assert!(there - read_at > 500.0, "{way}: from {read_at} to {there}");
        for _ in 0..2 {
            let was = word(reader.app());
            reader.wait(|app| word(app).is_some_and(|word| Some(word) != was));
            reader.client().steps(30);
        }
        let stayed = reader.app().timeline_view.offset == there;
        if !stayed || !reader.client().shows("Jump to current") {
            taken_back.push(way);
        }
    }
    assert!(taken_back.is_empty(), "{taken_back:?}");
}

#[test]
fn a_server_that_does_not_read_aloud_is_asked_nothing() {
    let mut reader = Reader::new("older", TEXT);
    let older = json!({"voiceTranscription": true, "cloudVoiceTranscription": true});
    for service in ["elevenlabs", "local"] {
        reader.app().client_settings[SETTING] = chosen(service);
        reader.desk.announce(older.clone());
        reader.show(vec![answer("m", 1, TEXT, false)]);
        reader.client().steps(5);
        assert!(!reader.client().has_named("Read aloud"));
    }
    std::thread::sleep(Duration::from_millis(50));
    let asked = reader.desk.server.paths();
    assert!(
        !asked.iter().any(|path| path.starts_with("synthesis")),
        "{asked:?}"
    );
}

#[test]
fn only_a_finished_answer_has_the_button_once_a_voice_is_chosen() {
    let mut reader = Reader::new("button", TEXT);
    assert!(reader.client().has_named("Read aloud"));
    for unfinished in [answer("m", 1, TEXT, true), answer("m", 1, "  \n", false)] {
        reader.show(vec![unfinished]);
        assert!(!reader.client().has_named("Read aloud"));
    }
    reader.show(vec![answer("m", 1, TEXT, false)]);
    for off in [json!({}), chosen("off"), json!("elevenlabs"), Value::Null] {
        reader.app().client_settings[SETTING] = off.clone();
        reader.client().steps(2);
        assert!(!reader.client().has_named("Read aloud"), "{off}");
    }
}

#[test]
fn the_keyboard_reaches_the_button_out_of_sight() {
    let mut reader = Reader::new("keys", TEXT);
    reader.client().harness.event(Event::PointerGone);
    reader.client().steps(2);
    for _ in 0..60 {
        reader.client().press(Key::Tab);
        if reader.client().focused().as_deref() == Some("Read aloud") {
            break;
        }
    }
    assert_eq!(reader.client().focused().as_deref(), Some("Read aloud"));
    reader.client().steps(2);
    reader.client().ring();
    reader.client().press(Key::Space);
    assert!(reads(reader.app()));
}

#[test]
fn what_cannot_read_here_says_so_and_asks_nothing() {
    let mut reader = Reader::new("blocked", TEXT);
    let elsewhere = json!({"provider": "openrouter", "environmentId": "another"});
    let cases = [
        (
            chosen("system"),
            "Pluto does not read with the system's voices.",
        ),
        (
            chosen("murmur-9"),
            "does not know how to read with “murmur-9”",
        ),
        (
            elsewhere,
            "Another server reads your answers: nothing was sent to Workshop.",
        ),
    ];
    for (setting, why) in cases {
        reader.app().client_settings[SETTING] = setting;
        reader.client().steps(2);
        reader.client().click_named("Read aloud");
        assert!(!reads(reader.app()));
        assert!(
            reader.client().mentions(why),
            "{why}: {:?}",
            reader.client().texts()
        );
    }
    let asked = reader.desk.server.paths();
    assert!(
        !asked.iter().any(|path| path.starts_with("synthesis")),
        "{asked:?}"
    );
}

/// Every way to have something read, or made ready, for a choice that names no server or another
/// one.
#[test]
fn only_the_server_that_was_chosen_reads() {
    let mut reader = Reader::new("elsewhere", TEXT);
    let nobody = "No server was chosen to read your answers: nothing was sent to Workshop.";
    let another = "Another server reads your answers: nothing was sent to Workshop.";
    let choices = [
        (Value::Null, nobody),
        (json!(""), nobody),
        (json!("another"), another),
    ];
    for service in ["elevenlabs", "local"] {
        for (environment, why) in &choices {
            let case = format!("{service} on {environment}");
            let setting = json!({"provider": service, "environmentId": environment});
            reader.app().client_settings[SETTING] = setting;
            reader.app().toasts = Default::default();
            // The answer is on screen for a while.
            reader.client().steps(10);
            reader.client().click_named("Read aloud");
            assert!(!reads(reader.app()), "{case}");
            assert!(reader.client().mentions(why), "{case}");
            let ctx = reader.client().harness.ctx.clone();
            reader.app().read_from(&ctx, "m", (0, 0, 0));
            assert!(!reads(reader.app()), "{case}");
            reader.app().read_sample(&ctx);
            assert!(!reads(reader.app()), "{case}");
            let unread = reader.app().read_aloud.unread_sample.take();
            assert!(
                unread.is_some_and(|unread| unread.starts_with(why)),
                "{case}"
            );
        }
    }
    std::thread::sleep(Duration::from_millis(100));
    let asked = reader.desk.server.paths();
    assert!(
        !asked.iter().any(|path| path.starts_with("synthesis")),
        "{asked:?}"
    );
}

#[test]
fn a_missing_program_is_named() {
    let mut reader = Reader::new("missing", TEXT);
    let mut players = reader.machine.players();
    players.decoder = Arc::new(|_, _| None);
    reader.app().read_aloud.players = Some(players);
    // Before the press, over the button.
    reader.app().read_aloud.lacks = None;
    reader.client().steps(1);
    reader.wait(|app| app.read_aloud.lacks().is_some());
    reader.client().click_named("Read aloud");
    reader.wait(|app| !reads(app));
    assert!(
        reader
            .client()
            .mentions("Install ffmpeg on this computer to hear answers.")
    );
    let asked = reader.desk.server.paths();
    assert!(
        !asked.iter().any(|path| path.starts_with("synthesis")),
        "{asked:?}"
    );
}

#[test]
fn the_servers_own_model_is_made_ready_once() {
    let mut reader = Reader::new("warm", TEXT);
    let model = "onnx-community/Kokoro-82M-v1.0-ONNX";
    reader
        .desk
        .server
        .say("synthesis/local/prepare", 200, &json!({}));
    let mut local = chosen("local");
    local["model"] = json!(model);
    reader.app().client_settings[SETTING] = local;
    reader.desk.server.paths();
    reader.client().steps(10);
    let asked = reader.desk.server.next();
    assert_eq!(asked.json(), json!({"model": model}), "{}", asked.path);
    reader.client().steps(10);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(reader.desk.server.paths(), [""; 0]);
}

/// Pictures of an answer being read, for whoever wants to look at them (`Client::picture`).
#[test]
fn pictures() {
    let paragraph = "It reads the **whole** answer, a `word` after the other, and the thread \
        goes along with it until somebody scrolls away.";
    let table = "| Step | Time |\n| --- | --- |\n| Parse | 2 ms |\n| Draw | 3 ms |";
    let text = format!(
        "The parser is fixed.\n\n- One step\n- Another step\n\n{table}\n\n{}",
        vec![paragraph; 20].join("\n\n")
    );
    for (width, height) in [(1440.0, 900.0), (720.0, 900.0), (360.0, 800.0)] {
        let mut reader = Reader::new("pictures", "The parser is fixed.");
        reader.client().harness.set_size(Vec2::new(width, height));
        reader.show(vec![answer("m", 1, &text, false)]);
        reader.client().click_named("Read aloud");
        reader.client().picture("reading-made");
        reader.wait(|app| word(app).is_some());
        reader.client().steps(60);
        reader.client().click_named("Pause reading");
        reader.client().picture("reading-paused");
        reader.client().click_named("Read-aloud speed");
        reader.client().picture("reading-speeds");
        reader.client().press(Key::Escape);
        wheel(&mut reader, -2_000.0);
        reader.client().picture("reading-away");
    }
}
