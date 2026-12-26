//! Programs in place of those that decode and play: no test is heard on the machine it runs on.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::player::{Output, Players};
use crate::ui::voice::testing::Server;

/// The frames of these sounds are of 320 kbit/s at 32 kHz: 1440 bytes for 36 ms, and so 40,000 bytes
/// a second. Taken as samples of 16 bits at 20 kHz, they last as long: a program that copies them is
/// a decoder.
pub(super) const RATE: usize = 20_000;
pub(super) const PACE: f64 = 40_000.0;
pub(super) const FRAME: usize = 1440;

/// Takes what it is given at the pace of a sound card, and notes it: 40 ms at a time. Its piece is
/// in a file of its own: the one before it may not be gone yet.
const SPEAKER: &str = "while head -c 1600 > piece.$$ && [ -s piece.$$ ]; do cat piece.$$ >> heard; \
    sleep 0.04; done; echo over > over";

/// A sound of so many frames, each with its own number in it.
pub(super) fn frames(count: usize) -> Vec<u8> {
    let frame = |number: usize| {
        let mut frame = vec![(number % 200) as u8; FRAME];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0xe8, 0]);
        frame
    };
    (0..count).flat_map(frame).collect()
}

/// An empty folder where the programs of a test write.
pub(in crate::ui) struct Machine(PathBuf);

impl Machine {
    pub(in crate::ui) fn new(name: &str) -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let (client, rank) = (std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
        let name = format!("pluto-read-aloud-{name}-{client}-{rank}");
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// The same one, for another client.
    pub(super) fn at(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub(super) fn folder(&self) -> &Path {
        &self.0
    }

    /// A decoder that gives the sound as it is, and a loudspeaker that takes it at its pace.
    pub(super) fn players(&self) -> Players {
        let decoder = |skip| format!("head -c {skip} > skipped; exec cat");
        self.players_with(decoder, &[SPEAKER])
    }

    /// Scripts for the decoder, from the bytes it must pass over, and for each output.
    pub(super) fn players_with(
        &self,
        decoder: impl Fn(usize) -> String + Send + Sync + 'static,
        outputs: &[&str],
    ) -> Players {
        let (folder, other) = (self.0.clone(), self.0.clone());
        let outputs: Vec<String> = outputs.iter().map(|script| (*script).to_owned()).collect();
        Players {
            decoder: Arc::new(move |skipped, _| {
                let skip = (skipped * PACE).round() as usize;
                Some(script_in(&folder, &decoder(skip)))
            }),
            outputs: Arc::new(move || {
                let output = |script: &String| Output {
                    command: script_in(&other, script),
                    ahead: 0.1,
                };
                outputs.iter().map(output).collect()
            }),
            rate: RATE,
            // Longer than any test, however loaded its machine is.
            patience: Duration::from_secs(60),
        }
    }

    /// What was given to the loudspeaker so far.
    pub(in crate::ui) fn heard(&self) -> Vec<u8> {
        std::fs::read(self.0.join("heard")).unwrap_or_default()
    }

    pub(in crate::ui) fn has(&self, file: &str) -> bool {
        self.0.join(file).exists()
    }

    /// The programs started so far, and how many of them still run.
    pub(in crate::ui) fn programs(&self) -> (usize, usize) {
        let pids = std::fs::read_to_string(self.0.join("pids")).unwrap_or_default();
        // A process that was killed and waited for is gone from there.
        let runs = |pid: &&str| Path::new("/proc").join(pid).exists();
        (pids.lines().count(), pids.lines().filter(runs).count())
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A shell script that runs in `folder`, its pid in `pids`.
fn script_in(folder: &Path, script: &str) -> Command {
    let mut command = Command::new("sh");
    let script = format!("echo $$ >> pids; {script}");
    command.args(["-c", &script]).current_dir(folder);
    command
}

pub(in crate::ui) fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "{what} never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Has `server` read with ElevenLabs, the words of `text` said one after the other, `each` for so
/// long.
pub(in crate::ui) fn says(server: &Server, text: &str, each: f64) {
    let words = words(text);
    let seconds = words.len() as f64 * each;
    let timed = words.iter().enumerate().map(|(rank, (start, end))| {
        let from = rank as f64 * each;
        json!({"start": start, "end": end, "startSeconds": from, "endSeconds": from + each})
    });
    let timed = json!({"words": timed.collect::<Vec<_>>(), "done": true,
        "durationSeconds": seconds});
    server.say("synthesis/elevenlabs/models", 200, &catalog());
    server.say("synthesis/elevenlabs/stream", 200, &json!({"token": SOUND}));
    server.say("synthesis/timings", 200, &timed);
    let count = (seconds * PACE / FRAME as f64).ceil() as usize;
    server.sound("synthesis/audio", frames(count), false);
}

/// What a service of the server offers.
pub(in crate::ui) fn catalog() -> Value {
    json!({"defaultModel": "eleven_flash_v2_5", "supportsModelSelection": true,
        "supportsVoiceSelection": true, "speedAppliedByProvider": false, "models": [
            {"id": "eleven_flash_v2_5", "name": "Flash", "description": "Fast",
                "voices": ["rachel"], "voiceNames": {"rachel": "Rachel"},
                "languages": ["en", "fr"], "recommended": true}]})
}

/// What gives a sound, and must not be shown.
pub(super) const SOUND: &str = "sound-token-77";

/// Where each word of `text` is, in UTF-16 units.
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut at = 0;
    let mut words = Vec::new();
    for word in text.split_inclusive(char::is_whitespace) {
        let units = word.trim_end().encode_utf16().count();
        if units > 0 {
            words.push((at, at + units));
        }
        at += word.encode_utf16().count();
    }
    words
}
