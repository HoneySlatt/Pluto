//! What every engine's recording tests share: converting Stage 1's recordings, checking each log
//! against its reference, accounting for every frame, checking the logs' validity and answers,
//! and their sizes. Each engine describes itself as an [`Engine`].
//!
//! Shared by the engines' tests: `pluto-engine-acp`'s include this file by its path, as they do
//! `scenarios.rs`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use pluto_base::time::UnixMillis;
use pluto_engine::convert::{ConvertError, Converted};
use pluto_engine::map::{Dropped, Fate, Frame, Mapper};
use pluto_engine::reference::{Shape, content_text, reference};
use pluto_log::content::Digest;
use pluto_log::entry::{Body, Entry, read_line};
use pluto_log::kinds::{Answerer, Origin, Side};
use pluto_log::view::Thread;
use pluto_session::{Options, Pending, ReadItem, Reader, Writer};
use serde_json::Value;

/// One engine, its recordings and how its tests convert them.
pub struct Engine {
    /// The agent as recordings name it: `claude`, `grok`.
    pub agent: &'static str,
    /// The engine's name in `session.start`.
    pub engine: &'static str,
    /// The crate's folder, `CARGO_MANIFEST_DIR`.
    pub root: &'static str,
    /// Where its real recordings are, from the crate's folder.
    pub recorded: &'static str,
    /// Where its synthetic recordings are, from the crate's folder.
    pub synthetic: &'static str,
    /// The synthetic scenarios recorded.
    pub scenarios: &'static [&'static str],
    /// Where the synthetic references are, in the crate's folder.
    pub references: &'static str,
    /// The crate's converter.
    pub convert: fn(&[u8]) -> Result<Converted, ConvertError>,
    /// How T3 showed the engine's tools.
    pub shape: &'static dyn Shape,
    /// Whether a frame dropped for `reason` may be: given its record's `json`, and whether a
    /// `session/load` waits for its response.
    pub may_drop: fn(&Value, Dropped, bool) -> bool,
}

/// The answers a recording holds: each approval's decision, then each question's answers by
/// question id, in order.
pub struct Answers {
    /// The decisions.
    pub approvals: &'static [&'static str],
    /// The answers, each a list of (question id, answer).
    pub questions: &'static [&'static [(&'static str, &'static str)]],
}

impl Engine {
    fn crate_path(&self, relative: &str) -> PathBuf {
        Path::new(self.root).join(relative)
    }

    /// The real recording of `scenario`.
    pub fn real(&self, scenario: &str) -> PathBuf {
        self.crate_path(&format!("{}/{scenario}.jsonl", self.recorded))
    }

    /// The synthetic recording of `scenario`.
    pub fn synthetic(&self, scenario: &str) -> PathBuf {
        self.crate_path(&format!("{}/{scenario}.jsonl", self.synthetic))
    }

    /// The hand-written reference of the synthetic recording of `scenario`.
    pub fn synthetic_reference(&self, scenario: &str) -> PathBuf {
        self.crate_path(&format!("{}/{scenario}.thread.json", self.references))
    }

    /// Every recording, with its scenario and its reference.
    pub fn recordings(&self) -> Vec<(String, PathBuf, PathBuf)> {
        let real = self.real("turn");
        let mut all = vec![(
            "turn".to_owned(),
            real.clone(),
            real.with_extension("thread.json"),
        )];
        for scenario in self.scenarios {
            all.push((
                (*scenario).to_owned(),
                self.synthetic(scenario),
                self.synthetic_reference(scenario),
            ));
        }
        all
    }

    /// The recording at `path`, converted.
    pub fn converted(&self, path: &Path) -> Converted {
        (self.convert)(&read(path)).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The reference of the log converted from the recording at `path`, its entries read back
    /// from their lines first.
    pub fn projected(&self, path: &Path) -> Value {
        let entries = round_trip(&self.converted(path).entries);
        reference(&Thread::of(&entries), self.shape)
    }

    /// The recording's projected reference equals the reference file, as JSON values.
    pub fn assert_matches(&self, recording: &Path, reference: &Path) {
        let projected = self.projected(recording);
        let expected: Value = serde_json::from_slice(&read(reference))
            .unwrap_or_else(|error| panic!("{}: {error}", reference.display()));
        assert_eq!(
            projected,
            expected,
            "{} against {}:\n{}",
            recording.display(),
            reference.display(),
            serde_json::to_string_pretty(&projected).unwrap_or_default()
        );
    }

    fn shown(&self, path: &Path) -> String {
        path.strip_prefix(self.crate_path(".."))
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// Every frame of every recording has its fate: a raw frame's exact text is in an
    /// `engine.raw`, and a dropped one is one the engine may drop. Prints the counts.
    pub fn assert_frames_accounted(&self) {
        for (_, path, _) in self.recordings() {
            let bytes = read(&path);
            let text = std::str::from_utf8(&bytes).expect("a recording is UTF-8");
            let frames: Vec<(usize, Value)> = text
                .lines()
                .enumerate()
                .skip(1)
                .filter_map(|(index, line)| {
                    let record: Value = serde_json::from_str(line).ok()?;
                    (record["kind"] == "frame").then_some((index + 1, record))
                })
                .collect();
            let converted = self.converted(&path);
            assert_eq!(
                converted.frames.len(),
                frames.len(),
                "{}: every frame has its fate",
                path.display()
            );
            let raws: Vec<&str> = converted
                .entries
                .iter()
                .filter_map(|entry| match &entry.body {
                    Body::EngineRaw(raw) => raw.event.inline(),
                    _ => None,
                })
                .collect();
            let (mut mapped, mut folded, mut raw, mut dropped) = (0, 0, 0, 0);
            // A history replay may only be dropped while a `session/load` waits for its response.
            let mut loading: Option<Value> = None;
            for (fate, (line, record)) in converted.frames.iter().zip(&frames) {
                assert_eq!(fate.line, *line);
                let json = &record["json"];
                if json["method"] == "session/load" {
                    loading = Some(json["id"].clone());
                } else if json.get("method").is_none() && Some(&json["id"]) == loading.as_ref() {
                    loading = None;
                }
                match fate.fate {
                    Fate::Mapped => mapped += 1,
                    Fate::Folded => folded += 1,
                    Fate::Raw => {
                        raw += 1;
                        let original = original_json(text, *line);
                        assert!(
                            raws.contains(&original.as_str()),
                            "{}:{line}: a raw frame is kept whole",
                            path.display()
                        );
                    }
                    Fate::Dropped(reason) => {
                        dropped += 1;
                        assert!(
                            (self.may_drop)(json, reason, loading.is_some()),
                            "{}:{line}: dropped as {reason:?}, which it is not: {json}",
                            path.display()
                        );
                    }
                }
            }
            println!(
                "{}: {} frames: {mapped} mapped, {folded} folded, {raw} raw, {dropped} dropped",
                self.shown(&path),
                frames.len()
            );
        }
    }

    /// Every converted log reads back whole, its seqs gapless from 1, its refs naming earlier
    /// entries, its origin `converted` from the recording, its effects reported, its answers the
    /// recording's; and a conversion gives the same log each time.
    pub fn assert_logs_valid(&self) {
        for (scenario, path, _) in self.recordings() {
            let bytes = read(&path);
            let entries = round_trip(&(self.convert)(&bytes).expect("it converts").entries);
            for (index, entry) in entries.iter().enumerate() {
                assert_eq!(entry.seq, index as u64 + 1, "seqs are gapless from 1");
                for (name, target) in &entry.refs {
                    assert!(
                        *target < entry.seq,
                        "{}: entry {}'s ref {name} names an earlier entry",
                        path.display(),
                        entry.seq
                    );
                }
            }
            let Body::SessionStart(start) = &entries[0].body else {
                panic!("the first entry is session.start");
            };
            assert_eq!(
                start.origin,
                Origin::Converted {
                    recording: Digest::of(&bytes),
                    name: format!("{}/{scenario}", self.agent),
                }
            );
            assert_eq!(start.engine.name, self.engine);
            assert_eq!(start.engine.cli, None);
            assert!(matches!(entries[1].body, Body::SessionExposed(_)));
            for entry in &entries {
                match &entry.body {
                    Body::ModelCall(_) | Body::ActionIntent(_) | Body::ActionOutcome(_) => {
                        panic!("an engine's effects are reported, never run by Pluto")
                    }
                    Body::ApprovalAnswer(answer) => assert_eq!(answer.by, Answerer::Recording),
                    Body::QuestionAnswered(answer) => assert_eq!(answer.by, Answerer::Recording),
                    _ => {}
                }
            }
            assert_eq!(
                (self.convert)(&bytes),
                (self.convert)(&bytes),
                "a conversion gives the same log each time"
            );
        }
    }

    /// Each recording's answers are those `expected` gives for its scenario: each decision and
    /// answers, by the recording, naming the request or question it answers.
    pub fn assert_answers(&self, expected: fn(&str) -> Answers) {
        for (scenario, path, _) in self.recordings() {
            let entries = round_trip(&self.converted(&path).entries);
            let expected = expected(&scenario);
            let at = |seq: u64| &entries[seq as usize - 1].body;
            let approvals: Vec<&str> = entries
                .iter()
                .filter_map(|entry| match &entry.body {
                    Body::ApprovalAnswer(answer) => {
                        assert_eq!(answer.by, Answerer::Recording);
                        let request = entry.refs["request"];
                        assert!(
                            matches!(at(request), Body::ApprovalRequest(_)),
                            "{}: the answer names its request",
                            path.display()
                        );
                        Some(answer.decision.as_str())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(approvals, expected.approvals, "{}", path.display());
            let questions: Vec<Vec<(String, String)>> = entries
                .iter()
                .filter_map(|entry| match &entry.body {
                    Body::QuestionAnswered(answered) => {
                        assert_eq!(answered.by, Answerer::Recording);
                        let Body::QuestionAsked(asked) = at(entry.refs["question"]) else {
                            panic!("{}: the answers name their question", path.display());
                        };
                        for id in answered.answers.keys() {
                            assert!(
                                asked.questions.iter().any(|question| &question.id == id),
                                "{}: {id} is a question asked",
                                path.display()
                            );
                        }
                        Some(
                            answered
                                .answers
                                .iter()
                                .map(|(id, answer)| (id.clone(), content_text(answer)))
                                .collect(),
                        )
                    }
                    _ => None,
                })
                .collect();
            let expected_questions: Vec<Vec<(String, String)>> = expected
                .questions
                .iter()
                .map(|answers| {
                    answers
                        .iter()
                        .map(|(id, answer)| ((*id).to_owned(), (*answer).to_owned()))
                        .collect()
                })
                .collect();
            assert_eq!(questions, expected_questions, "{}", path.display());
            let requests = entries
                .iter()
                .filter(|entry| matches!(entry.body, Body::ApprovalRequest(_)))
                .count();
            assert_eq!(
                requests,
                approvals.len(),
                "{}: one answer per request",
                path.display()
            );
        }
    }

    /// Each converted log, written through `pluto_session::Writer` in a data root of its own (a
    /// converted log may be created, never resumed) and read back with `pluto_session::Reader`,
    /// gives its reference exactly. Prints each log's size on disk, its segments' headers and its
    /// blobs included, beside its lines' total.
    pub fn assert_written_logs_give_their_references(&self) {
        for (scenario, path, reference_file) in self.recordings() {
            let converted = self.converted(&path);
            let lines: usize = converted
                .entries
                .iter()
                .map(|entry| entry.encode().expect("it encodes").bytes.len())
                .sum();
            let root = data_root(&format!("{}-{scenario}", self.agent));
            let mut entries = converted.entries.into_iter();
            let first = entries.next().expect("session.start");
            let Body::SessionStart(start) = first.body else {
                panic!("the first entry is session.start");
            };
            let session = start.session;
            let writer = Writer::create(&root, start, first.at, Options::default())
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            // The blobs go with the first entry after the start: the writer stores them first.
            let mut blobs = Some(converted.blobs);
            let mut last = first.at;
            for entry in entries {
                last = entry.at;
                let mut pending =
                    Pending::new(entry.body, entry.at).with_blobs(blobs.take().unwrap_or_default());
                pending.refs = entry.refs;
                pending.branch = entry.branch;
                pending.cause = entry.cause;
                let durable = writer.append(pending).wait().expect("written");
                assert_eq!(durable.seq, entry.seq, "{}", path.display());
            }
            writer.close(last).expect("closed");

            let mut reader = Reader::open(&root, session).expect("readable");
            let back: Vec<Entry> = reader
                .read(1, None)
                .expect("readable")
                .map(|item| match item.expect("read") {
                    ReadItem::Entry { entry, .. } => *entry,
                    ReadItem::Damaged(range) => panic!("{}: damaged {range:?}", path.display()),
                })
                .collect();
            let expected: Value = serde_json::from_slice(&read(&reference_file))
                .unwrap_or_else(|error| panic!("{}: {error}", reference_file.display()));
            assert_eq!(
                reference(&Thread::of(&back), self.shape),
                expected,
                "{} written and read back",
                path.display()
            );
            let folder = pluto_session::session_folder(&root, session);
            let on_disk = folder_bytes(&folder.join("log")) + folder_bytes(&folder.join("blobs"));
            println!(
                "{}: {lines} bytes of lines, {on_disk} bytes on disk (segments with their headers, and blobs)",
                self.shown(&path)
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    /// Prints each converted log's size: its entries, its bytes, per turn, and how much of it is
    /// `engine.raw`.
    pub fn print_sizes(&self) {
        for (_, path, _) in self.recordings() {
            let entries = self.converted(&path).entries;
            let size = |entry: &Entry| entry.encode().expect("it encodes").bytes.len();
            let bytes: usize = entries.iter().map(size).sum();
            let turns = entries
                .iter()
                .filter(|entry| matches!(entry.body, Body::TurnStart(_)))
                .count();
            let raw: usize = entries
                .iter()
                .filter(|entry| matches!(entry.body, Body::EngineRaw(_)))
                .map(size)
                .sum();
            println!(
                "{}: {} entries, {bytes} bytes, {turns} turns, {} bytes per turn, of which engine.raw {raw} bytes ({}%)",
                self.shown(&path),
                entries.len(),
                bytes / turns.max(1),
                raw * 100 / bytes.max(1)
            );
            assert!(turns > 0);
        }
    }
}

/// A new data root, its layout written as the holder of its lock sets it up, under cargo's
/// temporary folder for tests.
fn data_root(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("engine-written-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a scratch folder");
    let lock = pluto_platform::lock::Lock::acquire(
        &root.join(pluto_platform::layout::LOCK_NAME),
        Duration::from_secs(2),
    )
    .expect("the data root's lock");
    pluto_platform::layout::open(&root).expect("the data root's layout");
    drop(lock);
    root
}

/// The bytes of the files in `folder`, none when it is missing.
fn folder_bytes(folder: &Path) -> u64 {
    std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| entry.metadata().ok())
                .filter(std::fs::Metadata::is_file)
                .map(|metadata| metadata.len())
                .sum()
        })
        .unwrap_or(0)
}

/// The file at `path`.
pub fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Each entry written as its line and read back: the same entry.
pub fn round_trip(entries: &[Entry]) -> Vec<Entry> {
    entries
        .iter()
        .map(|entry| {
            let line = entry.encode().unwrap_or_else(|fault| {
                panic!(
                    "entry {} ({}) does not encode: {fault:?}",
                    entry.seq,
                    entry.kind()
                )
            });
            let (back, crc) = read_line(&line.bytes).unwrap_or_else(|fault| {
                panic!("entry {} does not read back: {fault:?}", entry.seq)
            });
            assert_eq!(&back, entry, "entry {} reads back the same", entry.seq);
            assert_eq!(crc, line.crc);
            back
        })
        .collect()
}

/// A frame record's `json`, as its exact text in the file.
fn original_json(text: &str, line: usize) -> String {
    #[derive(serde::Deserialize)]
    struct Record<'a> {
        #[serde(borrow)]
        json: &'a serde_json::value::RawValue,
    }
    let line = text
        .lines()
        .nth(line - 1)
        .expect("the frame's line is in the file");
    let record: Record<'_> = serde_json::from_str(line).expect("a frame record");
    record.json.get().to_owned()
}

/// A recording of `header` then `records`, one per line.
pub fn recording(header: &str, records: &[&str]) -> Vec<u8> {
    let mut text = format!("{header}\n");
    for record in records {
        text.push_str(record);
        text.push('\n');
    }
    text.into_bytes()
}

/// The codes of the `error` entries.
pub fn errors(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match &entry.body {
            Body::Error(error) => Some(error.code.clone()),
            _ => None,
        })
        .collect()
}

/// The bodies `mapper` makes of `frames`, in order, each frame at its place as its time.
pub fn frames(mapper: &mut dyn Mapper, frames: &[(Side, &str)]) -> Vec<Body> {
    let mut bodies = Vec::new();
    for (index, (from, json)) in frames.iter().enumerate() {
        let mapped = mapper.frame(Frame {
            from: *from,
            json,
            at: UnixMillis(index as i64),
        });
        bodies.extend(mapped.entries.into_iter().map(|made| made.body));
    }
    bodies
}

/// The kinds of `bodies`, in order.
pub fn kinds(bodies: &[Body]) -> Vec<&str> {
    bodies.iter().map(Body::kind).collect()
}

/// Whether `bodies` hold an `engine.raw` of exactly `json`.
pub fn kept_raw(bodies: &[Body], json: &str) -> bool {
    bodies
        .iter()
        .any(|body| matches!(body, Body::EngineRaw(raw) if raw.event.inline() == Some(json)))
}
