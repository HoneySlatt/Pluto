//! Converts a Stage 1 recording of any engine's traffic into a session log, through that engine's
//! mapper (docs/adr/0025-agents-sessions-recorded-and-replayed.md,
//! docs/adr/0076-the-session-logs-format.md).
//!
//! A recording (`pluto-agent-recording` version 1, JSON Lines) holds a header naming its agent,
//! its protocol and its scenario, then each process spawned, each frame on its pipe, the lines
//! that were not JSON, the harness's actions and each process's end. The log it becomes starts
//! with `session.start`, its origin `converted`, named by the digest of the file's bytes and
//! `<agent>/<scenario>`, its engine as the engine's crate names it from the agent, without a CLI;
//! then `session.exposed`, since a vendor's engine reads by itself. Each later process is a
//! `session.resume`, each process's end a `session.stop`. The frames go through the engine's
//! [`Mapper`], made to record the client's answers as the recording's, never a person's.
//!
//! Times: a record's `t_ms` counts from its process's spawn; each process starts where the one
//! before had reached, so that `at` never goes back. `at` is that offset from [`EPOCH`]: a
//! recording keeps no wall-clock time.
//!
//! The session's id is made from time 0 and the first ten bytes of the recording's digest
//! (`SessionId::from_parts`), not from random bytes as an id made at its moment is
//! (docs/adr/0064-identifiers-uuid-v7.md): on purpose, so that converting a recording twice gives
//! the same log, byte for byte.
//!
//! Nothing in a recording crashes the conversion, and every entry it makes can be written:
//! - a file that is not a recording of the engine's protocol, or whose header names an agent or a
//!   scenario longer than [`NAME_BYTES`], is refused with [`RECORDING_REFUSED`];
//! - a line that is not a record, a truncated last line among them, becomes an `error` entry with
//!   [`RECORDING_LINE_MALFORMED`], its bytes kept beside it as `engine.raw` (text when they are
//!   UTF-8, a blob of [`BINARY_MEDIA`] otherwise), and the conversion goes on;
//! - a frame that is not JSON becomes an `error` entry, under the engine's own code, and
//!   `engine.raw`;
//! - an entry a mapper made that no line can hold, such as a tool's name of megabytes, becomes an
//!   `error` with [`crate::ENTRY_UNWRITABLE`] in its place, and its frame is kept raw.

use std::collections::BTreeMap;
use std::fmt;

use pluto_base::id::SessionId;
use pluto_base::time::UnixMillis;
use pluto_log::content::{Content, Digest, NewBlob};
use pluto_log::entry::{Body, EncodeFault, Entry};
use pluto_log::kinds::{
    Engine, EngineRaw, ErrorEntry, ErrorSource, Exposure, Origin, SessionExposed, SessionResume,
    SessionStart, SessionStop, Side, StopReason,
};
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::map::{Fate, Frame, Made, Mapper};
use crate::{ENTRY_INLINE_TOO_LONG, ENTRY_UNWRITABLE, RECORDING_LINE_MALFORMED, RECORDING_REFUSED};

/// The longest a header's agent or scenario may be, in bytes: they name the log
/// (`<agent>/<scenario>`) and its engine.
pub const NAME_BYTES: usize = 64;

/// The longest a model's name taken from the first process's arguments may be, in bytes: a longer
/// argument names no model, and the session names none.
const MODEL_BYTES: usize = 256;

/// The media type of a recording's line that is not UTF-8, kept as a blob.
pub const BINARY_MEDIA: &str = "application/octet-stream";

/// Where a converted log's times start: the Unix epoch, so that `at` reads as the milliseconds
/// since the recording's first process was spawned.
pub const EPOCH: UnixMillis = UnixMillis(0);

/// The recording format this converter reads, and its version.
const FORMAT: &str = "pluto-agent-recording";
const VERSION: u64 = 1;

/// What the converter knows of the engine whose recordings it reads.
#[derive(Clone, Copy, Debug)]
pub struct Protocol {
    /// Who speaks it, for a refusal's message: `Claude Code`, `an ACP agent`.
    pub speaker: &'static str,
    /// Its name in a recording's header: `claude-stream-json`, `acp-json-rpc`.
    pub name: &'static str,
    /// The engine's name in `session.start`, from the recording's agent: `claude`, `acp:grok`.
    pub engine: fn(&str) -> String,
}

/// A recording converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converted {
    /// The log's entries, their seqs from 1.
    pub entries: Vec<Entry>,
    /// The blobs the entries name, each once.
    pub blobs: Vec<NewBlob>,
    /// What became of each frame record, by its line in the file, from 1.
    pub frames: Vec<FrameFate>,
}

/// What became of one frame of the recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFate {
    /// Its line in the file, from 1.
    pub line: usize,
    /// What became of it.
    pub fate: Fate,
}

/// A file refused whole, with [`RECORDING_REFUSED`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertError {
    speaker: &'static str,
    reason: String,
}

impl ConvertError {
    fn new(protocol: &Protocol, reason: impl Into<String>) -> Self {
        Self {
            speaker: protocol.speaker,
            reason: reason.into(),
        }
    }

    /// Its code: [`RECORDING_REFUSED`].
    pub const fn code(&self) -> pluto_base::error::ErrorCode {
        RECORDING_REFUSED
    }
}

impl fmt::Display for ConvertError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let arguments: [(&str, &dyn fmt::Display); 2] =
            [("speaker", &self.speaker), ("reason", &self.reason)];
        formatter.write_str(&RECORDING_REFUSED.render(&arguments))
    }
}

impl std::error::Error for ConvertError {}

/// Converts the recording `bytes` hold, of `protocol`, through `mapper`.
pub fn convert<M: Mapper>(
    bytes: &[u8],
    protocol: &Protocol,
    mapper: M,
) -> Result<Converted, ConvertError> {
    let refused = |reason: String| ConvertError::new(protocol, reason);
    // Each line is read as UTF-8 by itself: a recording cut inside a character loses only the line
    // it cut.
    let lines: Vec<(usize, &[u8])> = bytes
        .split(|&byte| byte == b'\n')
        .enumerate()
        .map(|(index, line)| (index + 1, line))
        .filter(
            |(_, line)| !matches!(std::str::from_utf8(line), Ok(text) if text.trim().is_empty()),
        )
        .collect();
    let (_, first) = lines
        .first()
        .ok_or_else(|| refused("it is empty".to_owned()))?;
    let first = std::str::from_utf8(first)
        .map_err(|error| refused(format!("its header is not UTF-8 text ({error})")))?;
    let (agent, scenario) = read_header(first, protocol.name).map_err(refused)?;
    let mut converter = Converter {
        entries: Vec::new(),
        blobs: BTreeMap::new(),
        marks: Vec::new(),
        mapper,
        recording: Digest::of(bytes),
        name: format!("{agent}/{scenario}"),
        engine: (protocol.engine)(&agent),
        argv: first_spawn(&lines[1..]),
        line: 1,
        started: false,
        spawned: false,
        running: None,
        base: 0,
        latest: 0,
        frames: Vec::new(),
    };
    for &(line, bytes) in &lines[1..] {
        converter.line = line;
        match std::str::from_utf8(bytes) {
            Ok(text) => converter.record(line, text),
            Err(error) => {
                converter.malformed(line, &format!("it is not UTF-8 text ({error})"), bytes);
            }
        }
    }
    if converter.running.is_some() {
        converter.end_process(EPOCH.plus(converter.latest), None);
    }
    converter.start();
    Ok(Converted {
        entries: converter.entries,
        blobs: converter.blobs.into_values().collect(),
        frames: converter.frames,
    })
}

/// The arguments of the recording's first process, which name the session's model: read first, so
/// that records before the spawn do not hide them.
fn first_spawn(lines: &[(usize, &[u8])]) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct Spawn {
        kind: String,
        #[serde(default)]
        argv: Option<Vec<String>>,
    }
    lines
        .iter()
        .find_map(|(_, line)| {
            let record: Spawn = serde_json::from_slice(line).ok()?;
            (record.kind == "spawn").then_some(record.argv)
        })
        .flatten()
}

/// Checks the header and returns the agent's and the scenario's names, or why it is refused.
fn read_header(line: &str, expected: &str) -> Result<(String, String), String> {
    #[derive(Deserialize)]
    struct Header {
        #[serde(default)]
        format: Option<String>,
        #[serde(default)]
        version: Option<u64>,
        #[serde(default)]
        agent: Option<String>,
        #[serde(default)]
        protocol: Option<String>,
        #[serde(default)]
        scenario: Option<String>,
    }
    let header: Header =
        serde_json::from_str(line).map_err(|error| format!("its header is not JSON ({error})"))?;
    if header.format.as_deref() != Some(FORMAT) {
        return Err(format!(
            "its header's format is {:?}, not {FORMAT:?}",
            header.format.unwrap_or_default()
        ));
    }
    if header.version != Some(VERSION) {
        return Err(format!(
            "it is of version {}, and this converter reads version {VERSION}",
            header.version.map_or("none".to_owned(), |v| v.to_string())
        ));
    }
    if header.protocol.as_deref() != Some(expected) {
        return Err(format!(
            "its protocol is {:?}, not {expected:?}",
            header.protocol.unwrap_or_default()
        ));
    }
    let name = |field: Option<String>, what: &str| {
        let name = field
            .filter(|name| !name.is_empty() && !name.contains('/'))
            .ok_or_else(|| format!("its header names no {what}"))?;
        if name.len() > NAME_BYTES {
            return Err(format!(
                "its header's {what} is longer than {NAME_BYTES} bytes"
            ));
        }
        Ok(name)
    };
    let agent = name(header.agent, "agent")?;
    let scenario = name(header.scenario, "scenario")?;
    Ok((agent, scenario))
}

/// One record, as far as the converter reads it; the format's `crate::format::Record` in
/// `pluto-recording`, whose frames this keeps as their exact text.
#[derive(Deserialize)]
struct Record<'a> {
    kind: String,
    #[serde(default)]
    process: Option<u32>,
    #[serde(default)]
    t_ms: Option<u64>,
    #[serde(default)]
    from: Option<String>,
    #[serde(borrow, default)]
    json: Option<&'a RawValue>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    code: Option<i32>,
    #[serde(default)]
    signal: Option<i32>,
}

struct Converter<M> {
    entries: Vec<Entry>,
    blobs: BTreeMap<Digest, NewBlob>,
    /// The seq the writer gave each entry the mapper made, by its mark.
    marks: Vec<u64>,
    mapper: M,
    recording: Digest,
    name: String,
    engine: String,
    /// The first process's arguments.
    argv: Option<Vec<String>>,
    /// The line being converted, from 1.
    line: usize,
    /// `session.start` is written.
    started: bool,
    /// A process was spawned: a later spawn resumes the session.
    spawned: bool,
    running: Option<u32>,
    /// Where the running process's times start, in milliseconds after [`EPOCH`].
    base: i64,
    /// The latest time reached, in milliseconds after [`EPOCH`].
    latest: i64,
    frames: Vec<FrameFate>,
}

impl<M: Mapper> Converter<M> {
    fn record(&mut self, line: usize, source: &str) {
        let record: Record<'_> = match serde_json::from_str(source) {
            Ok(record) => record,
            Err(error) => return self.malformed(line, &error.to_string(), source.as_bytes()),
        };
        if record.kind == "spawn" && self.spawned {
            if self.running.is_some() {
                self.end_process(EPOCH.plus(self.latest), None);
            }
            // A later process's times count from its own spawn: it starts where the last ended.
            self.base = self.latest;
        }
        let at = self.time(record.process, record.t_ms);
        match record.kind.as_str() {
            "spawn" => {
                if self.spawned {
                    self.push(at, Body::SessionResume(SessionResume {}), Vec::new());
                } else {
                    self.start();
                }
                self.spawned = true;
                self.running = record.process.or(Some(0));
            }
            "frame" => {
                let side = match record.from.as_deref() {
                    Some("client") => Side::Pluto,
                    Some("agent") => Side::Engine,
                    _ => {
                        let reason = "a frame from neither client nor agent";
                        return self.malformed(line, reason, source.as_bytes());
                    }
                };
                let Some(json) = record.json else {
                    return self.malformed(line, "a frame without its json", source.as_bytes());
                };
                self.start();
                let frame = Frame {
                    from: side,
                    json: json.get(),
                    at,
                };
                let mapped = self.mapper.frame(frame);
                self.frames.push(FrameFate {
                    line,
                    fate: mapped.fate,
                });
                self.append(mapped.entries, Some(frame));
            }
            "line" => {
                let Some(text) = record.text else {
                    return self.malformed(line, "a line without its text", source.as_bytes());
                };
                self.start();
                match record.from.as_deref() {
                    // What the engine wrote on its stderr is no frame: kept as it came.
                    Some("stderr") => {
                        let mut blobs = Vec::new();
                        let event = Content::text(text, &mut blobs);
                        let body = Body::EngineRaw(EngineRaw {
                            from: Side::Engine,
                            event,
                        });
                        self.push(at, body, blobs);
                    }
                    // A line on the pipe that is not JSON: a frame the mapper refuses.
                    Some("agent") | Some("client") => {
                        let from = if record.from.as_deref() == Some("agent") {
                            Side::Engine
                        } else {
                            Side::Pluto
                        };
                        let frame = Frame {
                            from,
                            json: &text,
                            at,
                        };
                        let mapped = self.mapper.frame(frame);
                        self.append(mapped.entries, Some(frame));
                    }
                    _ => self.malformed(line, "a line from no known stream", source.as_bytes()),
                }
            }
            // The harness's own notes, such as approving or interrupting: the frames they caused
            // are in the recording, and are mapped.
            "action" => {}
            // The process's end follows, as `exit`.
            "stdin_closed" => {}
            "exit" => {
                let reason = match (record.code, record.signal) {
                    (Some(0), _) | (None, None) => StopReason::Finished,
                    (Some(_), _) => StopReason::Failed,
                    (None, Some(_)) => StopReason::Cancelled,
                };
                self.start();
                self.end_process(at, Some(reason));
            }
            other => {
                let reason = format!("a record of unknown kind {other:?}");
                self.malformed(line, &reason, source.as_bytes());
            }
        }
    }

    /// The time of a record of `process` at `t_ms` after its spawn; `None` for a record without
    /// one, which takes the latest.
    fn time(&mut self, process: Option<u32>, t_ms: Option<u64>) -> UnixMillis {
        let offset = match (process, t_ms) {
            (Some(_), Some(t_ms)) => {
                let t_ms = i64::try_from(t_ms).unwrap_or(i64::MAX);
                self.base.saturating_add(t_ms).max(self.latest)
            }
            _ => self.latest,
        };
        self.latest = offset;
        EPOCH.plus(offset)
    }

    /// Writes `session.start` and `session.exposed`, once, before anything else.
    fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let model = self.argv.as_deref().and_then(|argv| {
            argv.iter()
                .position(|argument| argument == "--model")
                .and_then(|position| argv.get(position + 1))
                .filter(|model| model.len() <= MODEL_BYTES)
                .cloned()
        });
        let mut random = [0u8; 10];
        random.copy_from_slice(&self.recording.bytes()[..10]);
        let start = SessionStart {
            // An id made from the recording, so that a conversion gives the same log each time.
            session: SessionId::from_parts(EPOCH.0.unsigned_abs(), random),
            origin: Origin::Converted {
                recording: self.recording,
                name: self.name.clone(),
            },
            parent: None,
            engine: Engine {
                name: self.engine.clone(),
                cli: None,
            },
            workspace: None,
            model,
            profile: None,
        };
        let at = EPOCH.plus(self.latest);
        self.push(at, Body::SessionStart(start), Vec::new());
        // The agent reads files and the web by itself, out of Pluto's sight
        // (docs/adr/0073-permissions-approvals-and-provenance.md).
        let exposed = SessionExposed {
            by: Exposure::EngineReadsItself,
        };
        self.push(at, Body::SessionExposed(exposed), Vec::new());
    }

    fn end_process(&mut self, at: UnixMillis, reason: Option<StopReason>) {
        let made = self.mapper.process_ended(at);
        self.append(made, None);
        if let Some(reason) = reason {
            self.push(at, Body::SessionStop(SessionStop { reason }), Vec::new());
        }
        self.running = None;
    }

    /// A line that is not a record: its `error`, then its bytes, which no entry holds otherwise:
    /// text when they are UTF-8, a blob otherwise. The recording is Pluto's own, as its recorder
    /// wrote it, so the line comes from Pluto's side.
    fn malformed(&mut self, line: usize, reason: &str, bytes: &[u8]) {
        self.start();
        let message = RECORDING_LINE_MALFORMED.render(&[("line", &line), ("reason", &reason)]);
        let mut blobs = Vec::new();
        let body = Body::Error(ErrorEntry {
            code: RECORDING_LINE_MALFORMED.name().to_owned(),
            from: ErrorSource::Pluto,
            message: Some(Content::text(message, &mut blobs)),
        });
        let at = EPOCH.plus(self.latest);
        self.push(at, body, blobs);
        let mut blobs = Vec::new();
        let event = match std::str::from_utf8(bytes) {
            Ok(text) => Content::text(text.to_owned(), &mut blobs),
            Err(_) => Content::binary(bytes.to_vec(), BINARY_MEDIA, &mut blobs),
        };
        let raw = Body::EngineRaw(EngineRaw {
            from: Side::Pluto,
            event,
        });
        self.push(at, raw, blobs);
    }

    fn push(&mut self, at: UnixMillis, body: Body, blobs: Vec<NewBlob>) -> u64 {
        let seq = self.entries.len() as u64 + 1;
        self.entries.push(Entry::new(seq, at, body));
        for blob in blobs {
            self.blobs.entry(blob.reference.blob).or_insert(blob);
        }
        seq
    }

    /// Appends the mapper's entries, made of `frame` when one was mapped, their marks turned into
    /// seqs. An entry no line can hold is written as an `error` in its place, without its links,
    /// and its frame is kept raw if the mapper did not keep it.
    fn append(&mut self, made: Vec<Made>, frame: Option<Frame<'_>>) {
        let mut unwritable = false;
        let mut frame_kept = false;
        for made in made {
            frame_kept |= matches!(made.body, Body::EngineRaw(_)) && frame.is_some();
            let failed = Entry::new(1, made.at, made.body.clone()).encode().err();
            let (body, blobs, linked) = match failed {
                None => (made.body, made.blobs, true),
                Some(fault) => {
                    unwritable = true;
                    let (code, reason) = match fault {
                        EncodeFault::InlineTooLong => {
                            debug_assert!(
                                false,
                                "the mapper held long content inline in a {} entry",
                                made.body.kind()
                            );
                            (ENTRY_INLINE_TOO_LONG, "long content held inline")
                        }
                        EncodeFault::TooLong => (ENTRY_UNWRITABLE, "longer than a line"),
                        EncodeFault::NotAnObject => (ENTRY_UNWRITABLE, "its body is not an object"),
                    };
                    let message = code.render(&[
                        ("kind", &made.body.kind()),
                        ("line", &self.line),
                        ("reason", &reason),
                    ]);
                    let mut blobs = Vec::new();
                    let body = Body::Error(ErrorEntry {
                        code: code.name().to_owned(),
                        from: ErrorSource::Pluto,
                        message: Some(Content::text(message, &mut blobs)),
                    });
                    (body, blobs, false)
                }
            };
            let seq = self.push(made.at, body, blobs);
            let entry = &mut self.entries[seq as usize - 1];
            if linked {
                for (name, mark) in made.refs {
                    let target = self.marks.get(mark.0 as usize).copied();
                    debug_assert!(
                        target.is_some(),
                        "the mapper named {mark:?}, which it never made"
                    );
                    if let Some(target) = target {
                        entry.refs.insert(name.to_owned(), target);
                    }
                }
            }
            entry.branch = made.branch.and_then(|mark| {
                let target = self.marks.get(mark.0 as usize).copied();
                debug_assert!(
                    target.is_some(),
                    "the mapper named {mark:?}, which it never made"
                );
                target
            });
            self.marks.push(seq);
        }
        // The frame is copied raw only when an entry failed and the mapper kept no raw copy.
        if unwritable
            && !frame_kept
            && let Some(raw) = frame.map(Made::raw)
        {
            self.push(raw.at, raw.body, raw.blobs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Mapped, Mark};
    use pluto_log::kinds::SessionResume;

    /// A mapper that names an entry it never made: a defect the converter catches in debug.
    struct NamesAStranger;

    impl Mapper for NamesAStranger {
        fn frame(&mut self, frame: Frame<'_>) -> Mapped {
            let made = Made::new(frame.at, Body::SessionResume(SessionResume {}))
                .with_ref("stranger", Some(Mark(99)));
            Mapped {
                entries: vec![made],
                fate: Fate::Mapped,
            }
        }

        fn process_ended(&mut self, _at: UnixMillis) -> Vec<Made> {
            Vec::new()
        }
    }

    const PROTOCOL: Protocol = Protocol {
        speaker: "a test agent",
        name: "test",
        engine: str::to_owned,
    };

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "which it never made")]
    fn a_ref_to_an_entry_the_mapper_never_made_is_a_defect() {
        let recording = concat!(
            r#"{"format":"pluto-agent-recording","version":1,"agent":"a","protocol":"test","scenario":"s"}"#,
            "\n",
            r#"{"kind":"frame","process":0,"t_ms":0,"from":"agent","json":{}}"#,
            "\n",
        );
        let _ = convert(recording.as_bytes(), &PROTOCOL, NamesAStranger);
    }

    /// A mapper that keeps every frame raw.
    struct KeepsRaw;

    impl Mapper for KeepsRaw {
        fn frame(&mut self, frame: Frame<'_>) -> Mapped {
            Mapped {
                entries: vec![Made::raw(frame)],
                fate: Fate::Raw,
            }
        }

        fn process_ended(&mut self, _at: UnixMillis) -> Vec<Made> {
            Vec::new()
        }
    }

    const HEADER: &str = r#"{"format":"pluto-agent-recording","version":1,"agent":"a","protocol":"test","scenario":"s"}"#;

    fn raw_events(entries: &[Entry]) -> Vec<&Content> {
        entries
            .iter()
            .filter_map(|entry| match &entry.body {
                Body::EngineRaw(raw) => Some(&raw.event),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_line_that_is_not_a_record_keeps_its_bytes_beside_its_error() {
        let not_utf8: &[u8] = b"\xff\xfe half a character \xe2\x82";
        let mut bytes = format!("{HEADER}\nnot a record\n").into_bytes();
        bytes.extend_from_slice(not_utf8);
        bytes.push(b'\n');
        let converted = convert(&bytes, &PROTOCOL, KeepsRaw).unwrap();
        let errors = converted
            .entries
            .iter()
            .filter(|entry| matches!(entry.body, Body::Error(_)))
            .count();
        assert_eq!(errors, 2);
        let raws = raw_events(&converted.entries);
        assert_eq!(raws.len(), 2);
        assert_eq!(raws[0], &Content::Inline("not a record".into()));
        let Content::Blob(blob) = raws[1] else {
            panic!("bytes that are not UTF-8 are a blob");
        };
        assert_eq!(blob.media, BINARY_MEDIA);
        let kept = converted
            .blobs
            .iter()
            .find(|kept| kept.reference.blob == blob.blob)
            .expect("the blob goes with the log");
        assert_eq!(kept.bytes, not_utf8);
    }

    /// A mapper whose block names its tool with two megabytes.
    struct MakesAGiant;

    impl Mapper for MakesAGiant {
        fn frame(&mut self, frame: Frame<'_>) -> Mapped {
            let block = Body::ModelBlock(pluto_log::kinds::ModelBlock {
                index: 0,
                block: pluto_log::kinds::Block::ToolUse {
                    id: None,
                    name: "n".repeat(2 << 20),
                    input: Content::Inline("{}".into()),
                },
                partial: false,
            });
            Mapped {
                entries: vec![Made::new(frame.at, block)],
                fate: Fate::Mapped,
            }
        }

        fn process_ended(&mut self, _at: UnixMillis) -> Vec<Made> {
            Vec::new()
        }
    }

    #[test]
    fn an_entry_no_line_can_hold_becomes_an_error_beside_its_frame_kept_raw() {
        let frame = r#"{"kind":"frame","process":0,"t_ms":0,"from":"agent","json":{"x":1}}"#;
        let bytes = format!("{HEADER}\n{frame}\n").into_bytes();
        let converted = convert(&bytes, &PROTOCOL, MakesAGiant).unwrap();
        for entry in &converted.entries {
            assert!(entry.encode().is_ok(), "{} is written", entry.kind());
        }
        let codes: Vec<&str> = converted
            .entries
            .iter()
            .filter_map(|entry| match &entry.body {
                Body::Error(error) => Some(error.code.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(codes, [crate::ENTRY_UNWRITABLE.name()]);
        assert_eq!(
            raw_events(&converted.entries),
            [&Content::Inline(r#"{"x":1}"#.into())]
        );
    }

    #[test]
    fn a_refusal_names_who_speaks_the_protocol() {
        let error = convert(b"", &PROTOCOL, NamesAStranger).unwrap_err();
        assert_eq!(
            error.to_string(),
            "the file is not a recording of a test agent that this Pluto reads: it is empty"
        );
    }
}
