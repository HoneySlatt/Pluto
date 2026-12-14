//! A session's log appended to from outside, timed (docs/adr/0076-the-session-logs-format.md).
//!
//! ```text
//! append measure FOLDER COUNT BYTES   COUNT entries of about BYTES each, in a new data root in FOLDER
//! ```
//!
//! It prints, in milliseconds, the minimum, median, 99th percentile and maximum of one gated
//! append (an entry sent, then waited for until its batch is synced, as an effect's intent is),
//! then the time per entry when COUNT entries are sent at once and the writer groups them into
//! batches; then how long reopening the log and reading its last 1 % take. These are the figures
//! of docs/measurements.md, labelled with their machine. FOLDER must be on the disk measured and
//! must not exist yet.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use pluto_base::id::SessionId;
use pluto_base::time::UnixMillis;
use pluto_log::content::Content;
use pluto_log::entry::Body;
use pluto_log::kinds::{Block, Engine, ModelBlock, Origin, SessionStart};
use pluto_session::{Options, Pending, Reader, Writer};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let result = match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["measure", folder, count, bytes] => measure(&PathBuf::from(folder), count, bytes),
        _ => Err("usage: append measure FOLDER COUNT BYTES".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("append: {message}");
            ExitCode::FAILURE
        }
    }
}

fn block(text: &str, millis: i64) -> Pending {
    Pending::new(
        Body::ModelBlock(ModelBlock {
            index: 0,
            block: Block::Text {
                text: Content::Inline(text.to_owned()),
            },
            partial: false,
        }),
        UnixMillis(millis),
    )
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn measure(root: &Path, count: &str, bytes: &str) -> Result<(), String> {
    let count: usize = count
        .parse()
        .map_err(|_| format!("COUNT is not a number: {count}"))?;
    let bytes: usize = bytes
        .parse()
        .map_err(|_| format!("BYTES is not a number: {bytes}"))?;
    if count < 100 {
        return Err("COUNT must be at least 100".to_owned());
    }
    if root.exists() {
        return Err(format!("{} exists already", root.display()));
    }
    pluto_platform::create_folder_durably(root).map_err(|error| error.to_string())?;
    // The layout is written by the holder of the data root's lock alone, as its contract asks.
    let root_lock = pluto_platform::lock::Lock::acquire(
        &root.join(pluto_platform::layout::LOCK_NAME),
        pluto_platform::lock::DEFAULT_WAIT,
    )
    .map_err(|error| error.to_string())?;
    pluto_platform::layout::open(root).map_err(|error| error.to_string())?;
    drop(root_lock);
    let session = SessionId::from_parts(1_797_230_000_000, [0x42; 10]);
    let start = SessionStart {
        session,
        origin: Origin::Native,
        parent: None,
        engine: Engine {
            name: "pluto-loop".to_owned(),
            cli: None,
        },
        workspace: None,
        model: None,
        profile: None,
    };
    let text = "x".repeat(bytes.saturating_sub(150).max(1));
    let writer = Writer::create(root, start, UnixMillis(0), Options::default())
        .map_err(|error| error.to_string())?;

    let mut times: Vec<Duration> = Vec::with_capacity(count);
    for n in 0..count {
        let started = Instant::now();
        writer
            .append(block(&text, n as i64))
            .wait()
            .map_err(|error| error.to_string())?;
        times.push(started.elapsed());
    }
    times.sort_unstable();
    let at = |fraction: f64| times[((times.len() - 1) as f64 * fraction).round() as usize];
    println!(
        "{count} gated appends of about {bytes} bytes: min {:.3} ms, median {:.3} ms, p99 {:.3} ms, max {:.3} ms",
        milliseconds(times[0]),
        milliseconds(at(0.5)),
        milliseconds(at(0.99)),
        milliseconds(times[times.len() - 1]),
    );

    let started = Instant::now();
    let tickets: Vec<_> = (0..count)
        .map(|n| writer.append(block(&text, (count + n) as i64)))
        .collect();
    for ticket in tickets {
        ticket.wait().map_err(|error| error.to_string())?;
    }
    let burst = started.elapsed();
    println!(
        "{count} appends sent at once: {:.1} ms in all, {:.4} ms an entry",
        milliseconds(burst),
        milliseconds(burst) / count as f64,
    );
    writer
        .close(UnixMillis((2 * count) as i64))
        .map_err(|error| error.to_string())?;

    let started = Instant::now();
    let (writer, _) = Writer::open(
        root,
        session,
        UnixMillis((2 * count + 1) as i64),
        Options::default(),
    )
    .map_err(|error| error.to_string())?;
    let reopened = started.elapsed();
    writer
        .close(UnixMillis((2 * count + 2) as i64))
        .map_err(|error| error.to_string())?;

    let total = 2 * count as u64;
    let from = total - total / 100;
    let started = Instant::now();
    let mut reader = Reader::open(root, session).map_err(|error| error.to_string())?;
    let read = reader
        .read(from, None)
        .map_err(|error| error.to_string())?
        .count();
    let late = started.elapsed();
    println!(
        "reopening {total} entries: {:.1} ms; reading {read} entries from seq {from}: {:.1} ms",
        milliseconds(reopened),
        milliseconds(late),
    );
    Ok(())
}
