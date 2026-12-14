//! Opening a log to write it again: the repair of what an unclean stop left, done by the lock's
//! holder alone (docs/adr/0076-the-session-logs-format.md, "A torn tail"); see
//! [`crate::Writer::open`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pluto_base::id::SessionId;
use pluto_base::time::UnixMillis;
use pluto_log::entry::{Body, Entry};
use pluto_log::header::{Previous, RecentCommand, VERSION};
use pluto_log::kinds::{DamageAcknowledged, Interrupted, Origin};
use pluto_log::scan::Tail;
use pluto_platform::append::{AppendFile, sync_file};
use pluto_platform::lock::Lock;

use crate::error::SessionError;
use crate::folder::{Folder, Segment};
use crate::log::{Log, Position, SegmentStart, segment_header};
use crate::read::{DamageRange, Entries, ReadItem};
use crate::resume::Tracker;
use crate::writer::{Options, Recovered};

/// What reading the log from the resume point found.
struct Found {
    damage: Vec<DamageRange>,
    acknowledged: Vec<DamageRange>,
    unknown: Option<(u64, String)>,
    /// The highest seq read whole.
    last_seq: u64,
    /// The entries that open an intent, a call, a request or a question, which may still be open.
    openers: BTreeMap<u64, Entry>,
}

pub(crate) fn open(
    data_root: &Path,
    session: SessionId,
    at: UnixMillis,
    options: &Options,
) -> Result<(Log, Recovered), SessionError> {
    let folder = Folder::new(data_root, session);
    let missing = || SessionError::Missing {
        path: folder.root().to_owned(),
    };
    if !folder.log().is_dir() {
        return Err(missing());
    }
    for range in &options.acknowledge {
        if range.from == 0 || range.from > range.to {
            return Err(SessionError::Invalid {
                session,
                reason: format!(
                    "the damage from {} to {} is not a range of seqs",
                    range.from, range.to
                ),
            });
        }
    }
    let lock = Lock::acquire(&folder.lock(), options.lock_wait)?;
    folder.remove_stale_temporaries()?;

    // 1. The segments and the last one's versions: an older Pluto never appends to a newer log.
    // The last segment's header was written by a durable write: only damage from outside breaks
    // it, and then nothing tells how to go on.
    let segments = folder.segments()?;
    let last = segments.last().ok_or_else(missing)?.clone();
    let last_path = folder.segment(last.number);
    let Some(last_header) = last.header.clone() else {
        return Err(SessionError::HeaderMalformed { path: last_path });
    };
    let current = current_version(options);
    if last_header.version > current {
        return Err(SessionError::ReadOnly {
            path: last_path,
            version: last_header.version,
        });
    }

    // 2. A killed writer's cached bytes made durable, before they are judged.
    sync_file(&last_path)?;

    // 3. and 4. What the resume needs: the last header's resume point, then every entry from the
    // context's start, across segments, the last one read as its writer stopped.
    let mut tracker = Tracker::from_point(&last_header.resume);
    if last_header.resume.commands_cut {
        tracker.restore_commands(commands_before(&folder, &segments)?);
    }
    let mut reading = Entries::new(&folder, &segments, tracker.context_from(), None);
    let found = read_from_resume_point(
        &mut reading,
        &mut tracker,
        last_header.first_seq,
        &last_header.resume.open.iter().copied().collect(),
    )?;
    let end = reading.last_segment().ok_or_else(missing)?;

    if let Some((seq, kind)) = found.unknown {
        return Err(SessionError::UnknownKind { session, seq, kind });
    }
    let unacknowledged: Vec<DamageRange> = found
        .damage
        .iter()
        .copied()
        .filter(|range| {
            !found
                .acknowledged
                .iter()
                .chain(&options.acknowledge)
                .any(|acknowledged| acknowledged.covers(range))
        })
        .collect();
    if !unacknowledged.is_empty() {
        return Err(SessionError::Damaged {
            session,
            ranges: unacknowledged,
        });
    }
    // 5. Converted and imported logs are never resumed: the first segment's `session.start` says
    // which, read whatever the context's start.
    let origin = match folder.first_entry().map(|entry| entry.body) {
        Some(Body::SessionStart(start)) => Some(start.origin),
        _ => None,
    };
    let origin = match origin {
        Some(Origin::Native) => None,
        Some(Origin::Converted { name, .. }) => {
            Some(format!("converted from the recording {name}"))
        }
        Some(Origin::Imported { from }) => Some(format!("imported from {from}")),
        None => Some("of an unknown origin: its first entry is lost".to_owned()),
    };
    if let Some(origin) = origin {
        return Err(SessionError::NotNative { session, origin });
    }

    // 3. Continue the last segment only after a clean stop, at this version, with room, and
    // without damage; otherwise start the next one after the last whole entry.
    let next_seq = found.last_seq.max(last_header.first_seq - 1) + 1;
    let mut log_segments: Vec<SegmentStart> = segments
        .iter()
        .filter_map(|segment| {
            let header = segment.header.as_ref()?;
            Some(SegmentStart {
                number: segment.number,
                first_seq: header.first_seq,
                previous: header.previous.clone(),
            })
        })
        .collect();
    let continued = end.tail == Tail::Clean { closed: true }
        && last_header.version == current
        && end.len < options.roll_bytes
        && !end.damaged;
    let (file, position) = if continued {
        let position = Position {
            segment: last.number,
            first_seq: last_header.first_seq,
            bytes: end.len,
            next_seq,
        };
        (AppendFile::open(&last_path)?, position)
    } else {
        let number = last.number + 1;
        let previous = match end.tail {
            Tail::Torn { valid_bytes } => Some(Previous {
                segment: last.number,
                valid_bytes,
            }),
            Tail::Clean { .. } => None,
        };
        let header = segment_header(
            session,
            number,
            next_seq,
            previous.clone(),
            tracker.point(at),
        )?;
        let file = AppendFile::create(&folder.segment(number), &header)?;
        log_segments.push(SegmentStart {
            number,
            first_seq: next_seq,
            previous,
        });
        let position = Position {
            segment: number,
            first_seq: next_seq,
            bytes: header.len() as u64,
            next_seq,
        };
        (file, position)
    };
    let context_from = tracker.context_from();
    let engine_session = tracker.engine_session().map(str::to_owned);
    let open: Vec<u64> = tracker.open().iter().copied().collect();
    let mut log = Log::new(folder, lock, file, position, tracker, log_segments, options);

    // 4. and 6. The owner's acknowledgements, then an `interrupted` for each call and intent left
    // open; approval requests and questions stay open.
    let mut entries: Vec<Entry> = options
        .acknowledge
        .iter()
        .map(|range| {
            Entry::new(
                0,
                at,
                Body::DamageAcknowledged(DamageAcknowledged {
                    from: range.from,
                    to: range.to,
                }),
            )
        })
        .collect();
    let mut recovered = Recovered {
        head: 0,
        context_from,
        interrupted: Vec::new(),
        approvals: Vec::new(),
        questions: Vec::new(),
        commands: Vec::new(),
        engine_session,
    };
    let mut openers = found.openers;
    for seq in open {
        // An opener lost to acknowledged damage has nothing left to close or to show.
        let Some(opener) = openers.remove(&seq) else {
            continue;
        };
        match opener.body {
            Body::ModelCall(_) | Body::ActionIntent(_) => {
                let mut interrupted =
                    Entry::new(0, at, Body::Interrupted(Interrupted {})).with_ref("intent", seq);
                interrupted.branch = opener.branch;
                entries.push(interrupted);
                recovered.interrupted.push(seq);
            }
            Body::ApprovalRequest(_) => recovered.approvals.push(opener),
            Body::QuestionAsked(_) => recovered.questions.push(opener),
            _ => {}
        }
    }
    log.write_now(entries)?;
    recovered.head = log.position().next_seq - 1;
    recovered.commands = log.recent_commands(at);
    Ok((log, recovered))
}

/// Reads every entry `reading` yields: the damage, the acknowledgements, the start's origin, the
/// first unknown kind, the last seq, and the openers that may still be open, those of the last
/// segment (from `last_first_seq`) taken into `tracker`.
fn read_from_resume_point(
    reading: &mut Entries<'_>,
    tracker: &mut Tracker,
    last_first_seq: u64,
    open_before: &BTreeSet<u64>,
) -> Result<Found, SessionError> {
    let mut found = Found {
        damage: Vec::new(),
        acknowledged: Vec::new(),
        unknown: None,
        last_seq: 0,
        openers: BTreeMap::new(),
    };
    for item in reading {
        let entry = match item? {
            ReadItem::Damaged(range) => {
                found.damage.push(range);
                continue;
            }
            ReadItem::Entry { entry, .. } => entry,
        };
        found.last_seq = found.last_seq.max(entry.seq);
        match &entry.body {
            Body::DamageAcknowledged(acknowledged) => found.acknowledged.push(DamageRange {
                from: acknowledged.from,
                to: acknowledged.to,
            }),
            Body::Unknown(unknown) if found.unknown.is_none() => {
                found.unknown = Some((entry.seq, unknown.kind.clone()));
            }
            _ => {}
        }
        let in_last_segment = entry.seq >= last_first_seq;
        if in_last_segment {
            tracker.apply(&entry);
        }
        let opens = matches!(
            entry.body,
            Body::ModelCall(_)
                | Body::ActionIntent(_)
                | Body::ApprovalRequest(_)
                | Body::QuestionAsked(_)
        );
        if opens && (in_last_segment || open_before.contains(&entry.seq)) {
            found.openers.insert(entry.seq, *entry);
        }
    }
    Ok(found)
}

/// The commands of the segments before the last, for a last header whose resume point was cut:
/// from the nearest header before it that holds all of its own, then every `command` entry from
/// that segment to the last one. The tracker keeps those of the last 24 hours.
fn commands_before(
    folder: &Folder,
    segments: &[Segment],
) -> Result<Vec<RecentCommand>, SessionError> {
    let Some((last, before)) = segments.split_last() else {
        return Ok(Vec::new());
    };
    let Some(until) = last.header.as_ref().map(|header| header.first_seq - 1) else {
        return Ok(Vec::new());
    };
    let whole = before.iter().rev().find_map(|segment| {
        segment
            .header
            .as_ref()
            .filter(|header| !header.resume.commands_cut)
    });
    let (mut commands, from) = match whole {
        Some(header) => (header.resume.commands.clone(), header.first_seq),
        None => (Vec::new(), 1),
    };
    for item in Entries::new(folder, segments, from, Some(until)) {
        if let ReadItem::Entry { entry, .. } = item?
            && let Body::Command(command) = &entry.body
        {
            commands.push(RecentCommand {
                id: command.id,
                digest: command.digest,
                seq: entry.seq,
                at: entry.at.0,
            });
        }
    }
    Ok(commands)
}

/// The version of the kinds this Pluto writes: pluto-log's, or, with the `fault-hooks` feature,
/// the one a test pretends, to resume a log as after an upgrade.
fn current_version(options: &Options) -> u32 {
    #[cfg(feature = "fault-hooks")]
    if let Some(version) = options
        .faults
        .as_ref()
        .and_then(crate::faults::Faults::version)
    {
        return version;
    }
    #[cfg(not(feature = "fault-hooks"))]
    let _ = options;
    VERSION
}
