//! The durable write, run from outside (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md).
//!
//! ```text
//! durable-write write PATH                   one write, for scripts/durable-write-order.py under strace
//! durable-write measure FOLDER COUNT BYTES   COUNT writes of BYTES to one file in FOLDER, timed
//! ```
//!
//! `measure` prints the minimum, median, 99th percentile and maximum of one write, its syncs
//! included, in milliseconds: the figures of docs/measurements.md, labelled with their machine.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use pluto_platform::durable::write_durably;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let result = match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["write", path] => write_durably(&PathBuf::from(path), b"durable write\n")
            .map_err(|error| error.to_string()),
        ["measure", folder, count, bytes] => measure(PathBuf::from(folder), count, bytes),
        _ => Err("usage: durable-write write PATH | measure FOLDER COUNT BYTES".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("durable-write: {message}");
            ExitCode::FAILURE
        }
    }
}

fn measure(folder: PathBuf, count: &str, bytes: &str) -> Result<(), String> {
    let count: usize = count
        .parse()
        .map_err(|_| format!("COUNT is not a number: {count}"))?;
    let bytes: usize = bytes
        .parse()
        .map_err(|_| format!("BYTES is not a number: {bytes}"))?;
    if count == 0 {
        return Err("COUNT must be at least 1".to_owned());
    }
    let content = vec![b'x'; bytes];
    let target = folder.join("measured");
    let mut times: Vec<Duration> = Vec::with_capacity(count);
    for _ in 0..count {
        let started = Instant::now();
        write_durably(&target, &content).map_err(|error| error.to_string())?;
        times.push(started.elapsed());
    }
    times.sort_unstable();
    let at = |fraction: f64| times[((times.len() - 1) as f64 * fraction).round() as usize];
    let milliseconds = |duration: Duration| duration.as_secs_f64() * 1000.0;
    println!(
        "{count} writes of {bytes} bytes: min {:.3} ms, median {:.3} ms, p99 {:.3} ms, max {:.3} ms",
        milliseconds(times[0]),
        milliseconds(at(0.5)),
        milliseconds(at(0.99)),
        milliseconds(times[times.len() - 1]),
    );
    Ok(())
}
