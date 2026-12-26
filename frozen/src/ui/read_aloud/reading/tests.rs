use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use pluto_core::read_aloud::{Part, Piece};
use serde_json::{Value, json};

use super::super::testing::{Machine, SOUND, catalog, frames, says, until};
use super::*;
use crate::ui::voice::testing::{Server as Fake, TOKEN};

/// How long each word is said, in seconds: long enough for a busy machine to miss none.
const EACH: f64 = 0.6;
const TEXT: &str = "One two three four five six.";

/// A server, the programs, and the frames asked for.
struct Room {
    server: Fake,
    machine: Machine,
    players: Players,
    frames: Arc<AtomicUsize>,
}

impl Room {
    fn new(name: &str) -> Self {
        let server = Fake::start();
        says(&server, TEXT, EACH);
        let machine = Machine::new(name);
        let players = machine.players();
        let frames = Arc::default();
        Self {
            server,
            machine,
            players,
            frames,
        }
    }

    fn read(&self, blocks: Vec<Block>, setting: &Value) -> Reading {
        self.read_from(blocks, setting, None)
    }

    fn read_from(
        &self,
        blocks: Vec<Block>,
        setting: &Value,
        from: Option<(u64, usize, usize)>,
    ) -> Reading {
        let mut whole = json!({"provider": "elevenlabs"});
        for (key, value) in setting.as_object().unwrap() {
            whole[key] = value.clone();
        }
        let plan = Plan {
            server: Server {
                address: self.server.address.clone(),
                token: Zeroizing::new(TOKEN.into()),
            },
            settings: Settings::read(&whole),
            blocks,
            from,
            language: "fr".into(),
        };
        let asked = self.frames.clone();
        let repaint = Repaint::new(move |_| {
            asked.fetch_add(1, Relaxed);
        });
        Reading::start(plan, self.players.clone(), repaint).unwrap()
    }

    /// The next request, which must be for `path`.
    fn asked(&self, path: &str) -> Value {
        let asked = self.server.next();
        assert_eq!(asked.path, path);
        asked.json()
    }

    /// The sound and the time of its words, in the order their threads ask for them.
    fn asked_for_the_sound(&self) {
        let mut paths = [self.server.next(), self.server.next()].map(|asked| asked.path);
        paths.sort();
        let sound = format!("synthesis/audio?token={SOUND}");
        assert_eq!(paths, [sound, "synthesis/timings".into()]);
    }
}

fn paragraph(id: u64, text: &str) -> Block {
    let parts = vec![Part::Text(text.into())];
    Block {
        pieces: vec![Piece { id, parts }],
        silent: false,
    }
}

fn word(reading: &Reading) -> Option<String> {
    let (speech, word) = reading.word()?;
    Some(speech.text(word))
}

fn says_now(reading: &Reading, wished: &str) -> bool {
    word(reading).as_deref() == Some(wished)
}

fn ended(reading: &Reading) -> Result<(), String> {
    until("the end", || reading.ended().is_some());
    let ended = reading.ended().unwrap();
    ended.map_err(|failure| failure.message)
}

#[test]
fn an_answer_is_said_word_after_word() {
    let room = Room::new("reads");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({"voice": "rachel"}));
    assert_eq!((reading.stage(), word(&reading)), (Stage::Making, None));
    assert_eq!(room.asked("synthesis/elevenlabs/models"), Value::Null);
    assert_eq!(
        room.asked("synthesis/elevenlabs/stream"),
        json!({"text": TEXT, "model": "eleven_flash_v2_5", "voice": "rachel", "speed": 1.0,
            "language": "auto"})
    );
    room.asked_for_the_sound();
    let mut said = Vec::new();
    until("the end", || {
        let now = word(&reading);
        if now.is_some() && said.last() != Some(&now) {
            assert_eq!(reading.stage(), Stage::Reading);
            said.push(now);
        }
        reading.ended().is_some()
    });
    let said: Vec<String> = said.into_iter().flatten().collect();
    assert_eq!(said.join(" "), TEXT);
    assert_eq!(ended(&reading), Ok(()));
    // One frame at each word and one at the end: whoever shows it has nothing to look out for.
    assert_eq!(room.frames.load(Relaxed), said.len() + 1);
    assert!(room.server.paths().is_empty());
    assert_eq!(room.machine.programs(), (2, 0));
}

#[test]
fn nothing_runs_while_it_is_paused() {
    let room = Room::new("paused");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    until("a word", || says_now(&reading, "three"));
    reading.pause();
    until("the end of the programs", || room.machine.programs().1 == 0);
    assert_eq!(reading.stage(), Stage::Paused);
    // The word stays shown, and no frame is asked for.
    assert_eq!(word(&reading).as_deref(), Some("three"));
    let (frames, heard) = (room.frames.load(Relaxed), room.machine.heard().len());
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(room.frames.load(Relaxed), frames);
    let before = room.server.paths().len();
    reading.resume();
    until("the same word", || room.machine.heard().len() > heard);
    assert!(says_now(&reading, "three") || says_now(&reading, "four"));
    assert_eq!(ended(&reading), Ok(()));
    // Its sound was kept.
    assert_eq!((before, room.server.paths().len()), (4, 0));
    assert_eq!(room.machine.programs(), (4, 0));
}

#[test]
fn a_pause_before_the_first_sound_holds_it() {
    let room = Room::new("held");
    room.server.hold("synthesis/audio");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    reading.pause();
    room.asked("synthesis/elevenlabs/models");
    room.asked("synthesis/elevenlabs/stream");
    room.asked_for_the_sound();
    says(&room.server, TEXT, EACH);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((reading.stage(), word(&reading)), (Stage::Paused, None));
    assert_eq!(room.machine.programs(), (0, 0));
    reading.resume();
    until("the first word", || says_now(&reading, "One"));
}

#[test]
fn a_word_of_the_sound_is_reached_without_the_server() {
    let room = Room::new("moves");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    until("a word", || says_now(&reading, "two"));
    let speech = reading.speech().unwrap();
    assert_eq!(room.server.paths().len(), 4);
    let five = TEXT.find("five").unwrap();
    reading.jump(five + 2);
    until("that word", || says_now(&reading, "five"));
    // Back, and while it is paused: the word shows, and nothing plays.
    reading.pause();
    until("the pause", || room.machine.programs().1 == 0);
    reading.jump(0);
    until("the first word", || says_now(&reading, "One"));
    assert_eq!(reading.stage(), Stage::Paused);
    assert_eq!(room.machine.programs().1, 0);
    reading.resume();
    until("the next word", || says_now(&reading, "two"));
    assert_eq!(ended(&reading), Ok(()));
    assert!(room.server.paths().is_empty());
    assert_eq!(speech.text(0..speech.len()), TEXT);
}

#[test]
fn a_word_before_the_sound_has_it_made_again() {
    let room = Room::new("again");
    let blocks = vec![paragraph(1, "Before it."), paragraph(2, TEXT)];
    let from = Some((2, 0, TEXT.find("three").unwrap()));
    let reading = room.read_from(blocks, &json!({}), from);
    room.asked("synthesis/elevenlabs/models");
    let asked = room.asked("synthesis/elevenlabs/stream");
    // The whole sentence, for the voice, and where it is heard from.
    assert_eq!(
        (&asked["text"], &asked["from"]),
        (&json!(TEXT), &json!(TEXT.find("three")))
    );
    room.asked_for_the_sound();
    until("a word", || reading.stage() == Stage::Reading);
    reading.jump("Before ".len());
    let asked = room.asked("synthesis/elevenlabs/stream");
    assert_eq!(asked["text"], format!("Before it.\n{TEXT}"));
    assert_eq!(asked["from"], 7);
    room.asked_for_the_sound();
}

#[test]
fn a_word_picked_while_it_is_paused_is_shown_and_waits() {
    let room = Room::new("waits");
    let blocks = vec![paragraph(1, "Before it."), paragraph(2, TEXT)];
    let from = Some((2, 0, TEXT.find("three").unwrap()));
    let reading = room.read_from(blocks, &json!({}), from);
    until("a word", || reading.stage() == Stage::Reading);
    assert_eq!(room.server.paths().len(), 4);
    reading.pause();
    until("the pause", || room.machine.programs().1 == 0);
    let programs = room.machine.programs();
    // One after the other: none of them is in the sound.
    for (at, picked) in [(0, "Before"), ("Before ".len(), "it.")] {
        reading.jump(at);
        until("that word", || says_now(&reading, picked));
        assert_eq!(reading.stage(), Stage::Paused);
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(room.machine.programs(), programs);
    // Nothing is made, nor billed, before Play.
    assert_eq!(room.server.paths(), [""; 0]);
    reading.resume();
    let asked = room.asked("synthesis/elevenlabs/stream");
    assert_eq!(asked["text"], format!("Before it.\n{TEXT}"));
    assert_eq!(asked["from"], 7);
    room.asked_for_the_sound();
    // Left there, it ends.
    reading.pause();
    reading.jump(0);
    let shared = Arc::downgrade(&reading.shared);
    drop(reading);
    until("the end of its thread", || shared.strong_count() == 0);
}

#[test]
fn a_word_wished_while_the_sound_is_made_gives_that_up() {
    let room = Room::new("impatient");
    room.server.hold("synthesis/elevenlabs/stream");
    let blocks = vec![paragraph(1, "First. Then this.")];
    let reading = room.read(blocks, &json!({}));
    room.asked("synthesis/elevenlabs/models");
    assert_eq!(room.asked("synthesis/elevenlabs/stream").get("from"), None);
    reading.jump(7);
    let again = room.asked("synthesis/elevenlabs/stream");
    assert_eq!(again["text"], "Then this.");
}

#[test]
fn another_speed_is_heard_at_once() {
    let room = Room::new("speed");
    let speeds = Arc::new(Mutex::new(Vec::new()));
    let (mut players, asked) = (room.players.clone(), speeds.clone());
    let decoder = players.decoder.clone();
    players.decoder = Arc::new(move |skipped, speed| {
        asked.lock().unwrap().push(speed);
        decoder(skipped, speed)
    });
    let room = Room { players, ..room };
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({"speed": 0.75}));
    until("a word", || says_now(&reading, "two"));
    reading.set_speed(1.5);
    // It goes on from where it was.
    until("the next word", || says_now(&reading, "three"));
    assert_eq!(ended(&reading), Ok(()));
    // The first is the question whether there is a decoder.
    assert_eq!(*speeds.lock().unwrap(), [1.0, 0.75, 1.5]);
    let asked = |path: &String| path.ends_with("/stream");
    assert_eq!(
        room.server
            .paths()
            .iter()
            .filter(|path| asked(path))
            .count(),
        1
    );

    // A sound that came at the speed asked for is only brought to the new one.
    speeds.lock().unwrap().clear();
    let mut fast = catalog();
    fast["speedAppliedByProvider"] = json!(true);
    room.server.say("synthesis/elevenlabs/models", 200, &fast);
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({"speed": 0.75}));
    until("a word", || says_now(&reading, "two"));
    reading.set_speed(1.5);
    until("the next word", || says_now(&reading, "three"));
    assert_eq!(*speeds.lock().unwrap(), [1.0, 1.0, 2.0]);
}

#[test]
fn a_refusal_is_told_in_the_servers_words() {
    let room = Room::new("refused");
    let refusal = json!({"_tag": "SpeechSynthesisError", "provider": "elevenlabs",
        "reason": "missing-key"});
    room.server
        .say("synthesis/elevenlabs/stream", 401, &refusal);
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    let words = "Add your ElevenLabs API key in Settings → Voice.";
    assert_eq!(ended(&reading), Err(words.into()));
    // What the service says of itself before it is asked for anything.
    let mut asleep = catalog();
    asleep["error"] = json!("ElevenLabs is asleep.");
    room.server.say("synthesis/elevenlabs/models", 200, &asleep);
    room.server.paths();
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    assert_eq!(ended(&reading), Err("ElevenLabs is asleep.".into()));
    assert_eq!(room.server.paths(), ["synthesis/elevenlabs/models"]);
    assert_eq!(room.machine.programs(), (0, 0));
}

#[test]
fn a_sound_cut_in_the_middle_is_heard_as_far_as_it_came() {
    let room = Room::new("cut");
    let half = frames(20);
    room.server.sound("synthesis/audio", half.clone(), true);
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    assert_eq!(ended(&reading), Err(UNPLAYED.into()));
    assert_eq!(room.machine.heard(), half);
    // The server is gone altogether.
    room.server.sound("synthesis/audio", Vec::new(), true);
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    assert_eq!(ended(&reading), Err(UNPLAYED.into()));
}

#[test]
fn the_words_are_spread_over_a_sound_that_nobody_timed() {
    let room = Room::new("untimed");
    let untimed = json!({"words": [], "done": true, "durationSeconds": 6.0 * EACH});
    room.server.say("synthesis/timings", 200, &untimed);
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    until("a word", || says_now(&reading, "three"));
    // An estimate is no place to start from.
    room.server.paths();
    reading.jump(TEXT.find("five").unwrap());
    let asked = room.asked("synthesis/elevenlabs/stream");
    assert_eq!(asked["from"], TEXT.find("five").unwrap());
    drop(reading);
    // Without any time, the sound is heard all the same.
    room.server.say("synthesis/timings", 500, &json!({}));
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    until("the sound", || reading.stage() == Stage::Reading);
    assert_eq!((word(&reading), ended(&reading)), (None, Ok(())));
}

#[test]
fn it_stops_at_once_when_nobody_wants_it() {
    let room = Room::new("dropped");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    until("a word", || says_now(&reading, "two"));
    drop(reading);
    until("the end of the programs", || room.machine.programs().1 == 0);
    // Its thread holds the state no longer than that.
    room.server.hold("synthesis/elevenlabs/models");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    let shared = Arc::downgrade(&reading.shared);
    drop(reading);
    until("the end of its thread", || shared.strong_count() == 0);
}

/// What is being made is billed, until the server knows that nobody waits for it.
#[test]
fn a_reading_that_is_dropped_gives_up_all_it_asked() {
    let room = Room::new("given-up");
    let is_given_up = |path: &str| until(path, || room.server.was_given_up(path));
    room.server.hold("synthesis/elevenlabs/stream");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    room.asked("synthesis/elevenlabs/models");
    room.asked("synthesis/elevenlabs/stream");
    drop(reading);
    is_given_up("synthesis/elevenlabs/stream");

    says(&room.server, TEXT, EACH);
    room.server.hold("synthesis/audio");
    room.server.hold("synthesis/timings");
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    room.asked("synthesis/elevenlabs/models");
    room.asked("synthesis/elevenlabs/stream");
    room.asked_for_the_sound();
    drop(reading);
    is_given_up("synthesis/audio");
    is_given_up("synthesis/timings");
}

#[test]
fn nothing_is_asked_for_an_answer_that_cannot_be_heard() {
    let room = Room::new("unheard");
    let code = Block {
        silent: true,
        ..paragraph(1, "let a = 1;")
    };
    let reading = room.read(vec![code], &json!({}));
    let words = "This answer holds nothing to say: its code is skipped, as Settings → Voice asks.";
    assert_eq!(ended(&reading), Err(words.into()));
    let reading = room.read(vec![paragraph(1, "  ")], &json!({"skipCodeBlocks": false}));
    let words = "This answer holds nothing to say.";
    assert_eq!(ended(&reading), Err(words.into()));
    let end = Some((1, 0, 99));
    let reading = room.read_from(vec![paragraph(1, "One.")], &json!({}), end);
    let words = "Nothing is read after this place.";
    assert_eq!(ended(&reading), Err(words.into()));
    // Without its programs, before anything is sent to a service that is paid.
    let mut players = room.players.clone();
    players.outputs = Arc::new(Vec::new);
    let room = Room { players, ..room };
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    let words = "Install pw-play (PipeWire) or ffmpeg on this computer to hear answers.";
    assert_eq!(ended(&reading), Err(words.into()));
    assert!(room.server.paths().is_empty());
}

#[test]
fn an_answer_longer_than_a_request_is_read_in_several() {
    let room = Room::new("long");
    // Two units each: the server's limit is not one of characters.
    let long = format!("{}. ", "🎉 fête".repeat(300));
    let text = long.repeat(20);
    says(&room.server, "a b", 0.05);
    let reading = room.read(vec![paragraph(1, &text)], &json!({}));
    room.asked("synthesis/elevenlabs/models");
    let mut parts = Vec::new();
    for _ in 0..2 {
        let part = room.asked("synthesis/elevenlabs/stream")["text"].clone();
        let part = part.as_str().unwrap().to_owned();
        assert!(part.encode_utf16().count() <= 32_000);
        parts.push(part);
        room.asked_for_the_sound();
    }
    assert_eq!(ended(&reading), Ok(()));
    assert!(parts.join(" ") == text.trim());
}

#[test]
fn formulas_are_said_in_the_words_of_the_server() {
    let room = Room::new("formulas");
    let formula = |tex: &str| Part::Formula {
        tex: tex.into(),
        display: false,
    };
    let parts = vec![Part::Text("So".into()), formula("x^2"), formula("\\bad")];
    let block = || Block {
        pieces: vec![Piece {
            id: 1,
            parts: parts.clone(),
        }],
        silent: false,
    };
    let words = json!({"words": ["x au carré", null]});
    room.server.say("synthesis/math", 200, &words);
    let reading = room.read(vec![block()], &json!({}));
    assert_eq!(
        room.asked("synthesis/math"),
        json!({"language": "fr", "formulas": [{"tex": "x^2", "display": false},
            {"tex": "\\bad", "display": false}]})
    );
    until("the speech", || reading.speech().is_some());
    let said = |reading: &Reading| {
        let speech = reading.speech().unwrap();
        speech.text(0..speech.len())
    };
    // One that nobody can read is read as it is written.
    assert_eq!(said(&reading), "So x au carré \\bad.");
    room.server.say("synthesis/math", 500, &json!({}));
    let reading = room.read(vec![block()], &json!({}));
    until("the speech", || reading.speech().is_some());
    assert_eq!(said(&reading), "So x^2 \\bad.");
}

#[test]
fn a_reading_shows_nothing_of_what_it_holds() {
    let room = Room::new("secret");
    let mut players = room.players.clone();
    let broken = room
        .machine
        .players_with(|_| "echo Invalid data >&2; exit 1".into(), &["cat"]);
    players.decoder = broken.decoder;
    let room = Room { players, ..room };
    let reading = room.read(vec![paragraph(1, TEXT)], &json!({}));
    let words = ended(&reading).unwrap_err();
    assert_eq!(words, format!("{UNPLAYED} Invalid data"));
    assert!(!words.contains(SOUND) && !words.contains(TOKEN));
}
