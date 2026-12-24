//! What the server says of its own health, as Settings → Diagnostics shows it: its processes, what
//! they used over the last minutes, and the failures, slow spans and warnings of its traces (T3's
//! `server.ts` contract, `DiagnosticsSettings.logic.ts` and `ResourceTelemetryDiagnostics.logic.ts`).
//!
//! A number that the server left out is `NaN`, which the formats write as a dash: a zero would
//! say something of the server that nobody measured.

use std::collections::BTreeSet;

use serde_json::{Value, json};

/// Written in place of what the server did not say.
pub const UNKNOWN: &str = "\u{2014}";

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Effect's `Option` on the wire: `{"_tag":"Some","value":…}` or `{"_tag":"None"}`.
fn optional(value: &Value) -> &Value {
    match value["_tag"].as_str() {
        Some("Some") => &value["value"],
        Some("None") => &Value::Null,
        _ => value,
    }
}

/// The entries of a list that `read` understands.
fn entries<T>(list: &Value, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(read)
        .collect()
}

/// The message of an answer that says itself why it is empty or partial.
fn failure(answer: &Value) -> Option<String> {
    let error = optional(&answer["error"]);
    let message = error["message"].as_str().map(str::to_owned);
    message.or_else(|| (!error.is_null()).then(|| "The server gave no reason.".into()))
}

/// The server's children (`ServerProcessDiagnosticsResult`).
#[derive(Clone, Debug)]
pub struct Processes {
    pub server_pid: f64,
    pub read_at: String,
    pub count: f64,
    pub cpu: f64,
    pub memory: f64,
    /// Each parent before its children.
    pub list: Vec<Process>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: u64,
    /// Tells it from another that took its number since; the server asks for it before it signals.
    started: Option<u64>,
    pub cpu: f64,
    pub memory: f64,
    pub command: String,
    pub depth: usize,
    pub has_children: bool,
}

impl Processes {
    pub fn read(answer: &Value) -> Self {
        Self {
            server_pid: number(&answer["serverPid"]),
            read_at: text(&answer["readAt"]),
            count: number(&answer["processCount"]),
            cpu: number(&answer["totalCpuPercent"]),
            memory: number(&answer["totalRssBytes"]),
            list: entries(&answer["processes"], Process::read),
            error: failure(answer),
        }
    }

    /// `visibleProcessTree`: without what stands under a `closed` one.
    pub fn visible<'a>(&'a self, closed: &BTreeSet<u64>) -> Vec<&'a Process> {
        let mut under = None;
        let shown = self.list.iter().filter(|process| {
            if under.is_some_and(|depth| process.depth > depth) {
                return false;
            }
            under = closed.contains(&process.pid).then_some(process.depth);
            true
        });
        shown.collect()
    }
}

impl Process {
    fn read(entry: &Value) -> Option<Self> {
        Some(Self {
            pid: entry["pid"].as_u64()?,
            started: entry["startTimeMs"].as_u64(),
            cpu: number(&entry["cpuPercent"]),
            memory: number(&entry["rssBytes"]),
            command: text(&entry["command"]),
            depth: depth(entry),
            has_children: entry["childPids"]
                .as_array()
                .is_some_and(|pids| !pids.is_empty()),
        })
    }

    /// `formatProcessType`.
    pub fn kind(&self) -> &'static str {
        if self.depth > 0 {
            return "Subprocess";
        }
        let command = self.command.to_lowercase();
        let mut words = command.split(|c: char| !c.is_alphanumeric() && c != '_');
        if words.any(|word| matches!(word, "codex" | "claude" | "opencode" | "cursor")) {
            "Agent"
        } else {
            "Process"
        }
    }

    /// `ServerSignalProcessInput`; none for one whose start the server did not say.
    pub fn signal(&self, signal: Signal) -> Option<Value> {
        let started = self.started?;
        Some(json!({"pid": self.pid, "startTimeMs": started, "signal": signal.name()}))
    }
}

fn depth(entry: &Value) -> usize {
    let depth = entry["depth"].as_u64().unwrap_or_default();
    usize::try_from(depth).unwrap_or(usize::MAX)
}

/// What the page can send to a process.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    /// Asks it to stop.
    Interrupt,
    /// Ends it.
    Kill,
}

impl Signal {
    pub fn name(self) -> &'static str {
        match self {
            Self::Interrupt => "SIGINT",
            Self::Kill => "SIGKILL",
        }
    }
}

/// How a signal went (`ServerSignalProcessResult`).
#[derive(Debug, PartialEq)]
pub enum Signaled {
    Sent,
    /// The process had ended already.
    Gone,
    Failed(Option<String>),
}

impl Signaled {
    pub fn read(answer: &Value) -> Self {
        if answer["signaled"] == true {
            return Self::Sent;
        }
        let message = optional(&answer["message"]).as_str();
        // `isStaleProcessSignalMessage` looks for the first; the server of today writes the second.
        let gone = ["not a live descendant", "no longer matches the selected"];
        if message.is_some_and(|message| gone.iter().any(|words| message.contains(words))) {
            return Self::Gone;
        }
        Self::Failed(message.map(str::to_owned))
    }
}

/// `RESOURCE_HISTORY_WINDOWS`: how far back, and how much of it each bar holds, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub label: &'static str,
    window: u64,
    bucket: u64,
}

pub const WINDOWS: [Window; 4] = [
    Window {
        label: "5m",
        window: 5 * 60_000,
        bucket: 30_000,
    },
    Window {
        label: "15m",
        window: 15 * 60_000,
        bucket: 60_000,
    },
    Window {
        label: "30m",
        window: 30 * 60_000,
        bucket: 2 * 60_000,
    },
    Window {
        label: "1h",
        window: 60 * 60_000,
        bucket: 5 * 60_000,
    },
];

impl Window {
    /// `ServerProcessResourceHistoryInput`.
    pub fn input(self) -> Value {
        json!({"windowMs": self.window, "bucketMs": self.bucket})
    }
}

/// What the processes used over a window (`ServerProcessResourceHistoryResult`).
#[derive(Clone, Debug)]
pub struct History {
    pub read_at: String,
    /// In milliseconds; zero while the server takes no sample by itself.
    pub interval: f64,
    pub samples: f64,
    pub cpu_seconds: f64,
    pub bars: Vec<Bar>,
    pub processes: Vec<Used>,
    pub error: Option<String>,
}

/// The processor's use over one part of the window, in percent of one core.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub average: f64,
    pub peak: f64,
}

/// What one process used.
#[derive(Clone, Debug, PartialEq)]
pub struct Used {
    pub key: String,
    pub pid: f64,
    pub command: String,
    pub is_server: bool,
    /// Its place in the tree, the server at zero.
    pub level: usize,
    pub cpu_seconds: f64,
    pub current: f64,
    pub average: f64,
    pub peak: f64,
    pub memory: f64,
}

impl History {
    pub fn read(answer: &Value) -> Self {
        let mut processes = entries(&answer["topProcesses"], Used::read);
        // `ProcessResourceHistoryTable`: the shallowest stand right under the server.
        let children = processes.iter().filter(|used| !used.is_server);
        let shallowest = children.map(|used| used.level).min().unwrap_or_default();
        for used in &mut processes {
            used.level = match used.is_server {
                true => 0,
                false => (used.level - shallowest).saturating_add(1),
            };
        }
        Self {
            read_at: text(&answer["readAt"]),
            interval: number(&answer["sampleIntervalMs"]),
            samples: number(&answer["retainedSampleCount"]),
            cpu_seconds: number(&answer["totalCpuSecondsApprox"]),
            bars: entries(&answer["buckets"], |bucket| {
                Some(Bar {
                    average: bucket["avgCpuPercent"].as_f64()?,
                    peak: bucket["maxCpuPercent"].as_f64()?,
                })
            }),
            processes,
            error: failure(answer),
        }
    }
}

impl Used {
    fn read(entry: &Value) -> Option<Self> {
        Some(Self {
            key: entry["processKey"].as_str()?.to_owned(),
            pid: number(&entry["pid"]),
            command: text(&entry["command"]),
            is_server: entry["isServerRoot"] == true,
            level: depth(entry),
            cpu_seconds: number(&entry["cpuSecondsApprox"]),
            current: number(&entry["currentCpuPercent"]),
            average: number(&entry["avgCpuPercent"]),
            peak: number(&entry["maxCpuPercent"]),
            memory: number(&entry["maxRssBytes"]),
        })
    }
}

/// What the server's trace files hold (`ServerTraceDiagnosticsResult`).
#[derive(Clone, Debug)]
pub struct Traces {
    pub read_at: String,
    pub spans: f64,
    pub failures: f64,
    pub slow: f64,
    /// From how long a span is slow, in milliseconds.
    pub slow_from: f64,
    pub unreadable: f64,
    pub latest_failures: Vec<Failure>,
    pub common_failures: Vec<CommonFailure>,
    pub slowest: Vec<Span>,
    pub logs: Vec<Log>,
    pub names: Vec<SpanName>,
    pub error: Option<String>,
    /// The `error` is that of some files only: the rest was read.
    pub partial: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub name: String,
    pub cause: String,
    pub duration: f64,
    pub ended_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommonFailure {
    pub name: String,
    pub cause: String,
    pub count: f64,
    pub last_seen_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub name: String,
    pub duration: f64,
    pub ended_at: String,
    pub trace: String,
}

/// A warning or an error said during a span.
#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub span: String,
    /// As the server names it.
    pub level: String,
    pub message: String,
    pub seen_at: String,
    pub trace: String,
}

/// The spans of one name together.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanName {
    pub name: String,
    pub count: f64,
    pub failures: f64,
    pub average: f64,
    pub longest: f64,
}

impl Traces {
    pub fn read(answer: &Value) -> Self {
        let named = |entry: &Value, key: &str| entry[key].as_str().map(str::to_owned);
        Self {
            read_at: text(&answer["readAt"]),
            spans: number(&answer["recordCount"]),
            failures: number(&answer["failureCount"]),
            slow: number(&answer["slowSpanCount"]),
            slow_from: number(&answer["slowSpanThresholdMs"]),
            unreadable: number(&answer["parseErrorCount"]),
            latest_failures: entries(&answer["latestFailures"], |entry| {
                Some(Failure {
                    name: named(entry, "name")?,
                    cause: text(&entry["cause"]),
                    duration: number(&entry["durationMs"]),
                    ended_at: text(&entry["endedAt"]),
                })
            }),
            common_failures: entries(&answer["commonFailures"], |entry| {
                Some(CommonFailure {
                    name: named(entry, "name")?,
                    cause: text(&entry["cause"]),
                    count: number(&entry["count"]),
                    last_seen_at: text(&entry["lastSeenAt"]),
                })
            }),
            slowest: entries(&answer["slowestSpans"], |entry| {
                Some(Span {
                    name: named(entry, "name")?,
                    duration: number(&entry["durationMs"]),
                    ended_at: text(&entry["endedAt"]),
                    trace: text(&entry["traceId"]),
                })
            }),
            logs: entries(&answer["latestWarningAndErrorLogs"], |entry| {
                Some(Log {
                    span: text(&entry["spanName"]),
                    level: text(&entry["level"]),
                    message: named(entry, "message")?,
                    seen_at: text(&entry["seenAt"]),
                    trace: text(&entry["traceId"]),
                })
            }),
            names: entries(&answer["topSpansByCount"], |entry| {
                Some(SpanName {
                    name: named(entry, "name")?,
                    count: number(&entry["count"]),
                    failures: number(&entry["failureCount"]),
                    average: number(&entry["averageDurationMs"]),
                    longest: number(&entry["maxDurationMs"]),
                })
            }),
            error: failure(answer),
            partial: *optional(&answer["partialFailure"]) == true,
        }
    }
}

/// `value` with `most` decimals, or with none when it is whole.
fn decimals(value: f64, most: usize) -> String {
    let written = format!("{value:.most$}");
    match written.split_once('.') {
        Some((whole, rest)) if rest.bytes().all(|digit| digit == b'0') => whole.to_owned(),
        _ => written,
    }
}

/// `formatDiagnosticsDuration`.
pub fn duration(milliseconds: f64) -> String {
    if !milliseconds.is_finite() {
        return UNKNOWN.into();
    }
    if milliseconds.round() < 1_000.0 {
        return format!("{} ms", milliseconds.round());
    }
    let most = if milliseconds >= 10_000.0 { 1 } else { 2 };
    format!("{} s", decimals(milliseconds / 1_000.0, most))
}

/// `formatCpuPercent`, with its sign.
pub fn percent(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.1}%")
    } else {
        UNKNOWN.into()
    }
}

/// `formatCpuTime`. The unit is chosen after rounding, so that 59.97 seconds are never "60s".
pub fn cpu_time(seconds: f64) -> String {
    if !seconds.is_finite() {
        return UNKNOWN.into();
    }
    for (value, unit) in [(seconds, "s"), (seconds / 60.0, "m")] {
        let most = if value >= 10.0 { 1 } else { 2 };
        let written = decimals(value, most);
        if written.parse::<f64>().is_ok_and(|shown| shown < 60.0) {
            return format!("{written}{unit}");
        }
    }
    format!("{}h", decimals(seconds / 3_600.0, 2))
}

/// A process's number, as it is.
pub fn pid(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.0}")
    } else {
        UNKNOWN.into()
    }
}

/// `formatProcessName`: the program, without its folder.
pub fn process_name(command: &str) -> &str {
    let Some(first) = command.split_whitespace().next() else {
        return if command.is_empty() { UNKNOWN } else { command };
    };
    let quote = ['\'', '"'];
    let first = first.strip_prefix(quote).unwrap_or(first);
    let first = first.strip_suffix(quote).unwrap_or(first);
    let mut segments = first.split(['/', '\\']).filter(|part| !part.is_empty());
    segments.next_back().unwrap_or(first)
}

/// `shortenTraceId`.
pub fn short_trace(trace: &str) -> String {
    let length = trace.chars().count();
    if length <= 32 {
        return trace.to_owned();
    }
    let start: String = trace.chars().take(18).collect();
    let end: String = trace.chars().skip(length - 10).collect();
    format!("{start}...{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(value: Value) -> Value {
        json!({"_tag": "Some", "value": value})
    }

    fn process(pid: u64, depth: u64, command: &str) -> Value {
        json!({"pid": pid, "startTimeMs": pid * 10, "ppid": 1, "pgid": some(json!(1)),
            "status": "S", "cpuPercent": 1.25, "rssBytes": 2048, "elapsed": "01:00",
            "command": command, "depth": depth, "childPids": []})
    }

    #[test]
    fn the_processes_are_read_as_a_tree() {
        let mut parent = process(10, 0, "node /srv/claude --resume");
        parent["childPids"] = json!([11, 12]);
        let read = Processes::read(
            &json!({"serverPid": 9, "readAt": "2026-12-24T10:00:00.000Z",
            "processCount": 5, "totalRssBytes": 4096, "totalCpuPercent": 12.5,
            "processes": [parent, process(11, 1, "rg x"), process(12, 1, "sh"),
                process(13, 2, "sleep"), process(14, 0, "claudette")],
            "error": {"_tag": "None"}}),
        );
        assert_eq!((read.server_pid, read.count, read.error), (9.0, 5.0, None));
        let read = Processes {
            error: None,
            ..read
        };
        let pids = |closed: &[u64]| -> Vec<u64> {
            let closed = closed.iter().copied().collect();
            read.visible(&closed)
                .iter()
                .map(|shown| shown.pid)
                .collect()
        };
        assert_eq!(pids(&[]), [10, 11, 12, 13, 14]);
        assert_eq!(pids(&[12]), [10, 11, 12, 14]);
        assert_eq!(pids(&[10, 12]), [10, 14]);
        let kinds: Vec<_> = read.list.iter().map(Process::kind).collect();
        assert_eq!(
            kinds,
            ["Agent", "Subprocess", "Subprocess", "Subprocess", "Process"]
        );
        assert!(read.list[0].has_children && !read.list[1].has_children);
    }

    #[test]
    fn a_signal_names_the_very_process() {
        let mut entry = process(11, 0, "sh");
        let read = |entry: &Value| Process::read(entry).unwrap();
        assert_eq!(
            read(&entry).signal(Signal::Interrupt),
            Some(json!({"pid": 11, "startTimeMs": 110, "signal": "SIGINT"}))
        );
        assert_eq!(
            read(&entry).signal(Signal::Kill).unwrap()["signal"],
            "SIGKILL"
        );
        // Without its start, another process could get it.
        entry["startTimeMs"] = json!(null);
        assert_eq!(read(&entry).signal(Signal::Kill), None);

        let answer = |signaled: bool, message: Value| {
            Signaled::read(&json!({"pid": 11, "signaled": signaled, "message": message}))
        };
        let none = json!({"_tag": "None"});
        assert_eq!(answer(true, none.clone()), Signaled::Sent);
        assert_eq!(answer(false, none), Signaled::Failed(None));
        for gone in [
            "Process 11 is not a live descendant of the T3 server.",
            "Process 11 no longer matches the selected process identity.",
        ] {
            assert_eq!(answer(false, some(json!(gone))), Signaled::Gone);
        }
        assert_eq!(
            answer(false, some(json!("Denied."))),
            Signaled::Failed(Some("Denied.".into()))
        );
        assert_eq!(Signaled::read(&json!(null)), Signaled::Failed(None));
    }

    #[test]
    fn the_history_stands_under_the_server() {
        let used = |key: &str, depth: u64, root: bool| {
            json!({"processKey": key, "pid": 5, "command": "node", "depth": depth,
                "isServerRoot": root, "cpuSecondsApprox": 3, "currentCpuPercent": 1,
                "avgCpuPercent": 2, "maxCpuPercent": 3, "maxRssBytes": 4})
        };
        let read = History::read(&json!({"readAt": "r", "sampleIntervalMs": 1000,
            "retainedSampleCount": 60, "totalCpuSecondsApprox": 3.5,
            "buckets": [{"avgCpuPercent": 1, "maxCpuPercent": 4}, {"avgCpuPercent": 1}, 7],
            "topProcesses": [used("root", 0, true), used("b", 3, false), used("a", 2, false),
                {"pid": 4}],
            "error": some(json!({"failureTag": "later", "message": "ps timed out"}))}));
        let levels: Vec<_> = read.processes.iter().map(|used| used.level).collect();
        assert_eq!(levels, [0, 2, 1]);
        let bar = Bar {
            average: 1.0,
            peak: 4.0,
        };
        assert_eq!(read.bars, [bar]);
        assert_eq!(read.error.as_deref(), Some("ps timed out"));
        assert_eq!(
            WINDOWS[1].input(),
            json!({"windowMs": 900_000, "bucketMs": 60_000})
        );
    }

    #[test]
    fn the_traces_keep_what_can_be_read() {
        let read = Traces::read(&json!({"readAt": "r", "recordCount": 12, "failureCount": 1,
            "slowSpanCount": 2, "slowSpanThresholdMs": 1000, "parseErrorCount": 0,
            "latestFailures": [{"name": "f", "cause": "c", "durationMs": 5, "endedAt": "e"}, {}],
            "commonFailures": [{"name": "f", "cause": "c", "count": 2, "lastSeenAt": "l"}],
            "slowestSpans": [{"name": "s", "durationMs": 1500, "endedAt": "e", "traceId": "t"}],
            "latestWarningAndErrorLogs": [{"spanName": "s", "level": "Fatal", "message": "m",
                "seenAt": "e", "traceId": "t"}, "odd"],
            "topSpansByCount": [{"name": "s", "count": 3}],
            "partialFailure": some(json!(true)),
            "error": some(json!({"kind": "trace-file-read-failed", "message": "No access."}))}));
        assert_eq!(read.latest_failures.len(), 1);
        assert_eq!(read.common_failures[0].count, 2.0);
        assert_eq!(read.slowest[0].trace, "t");
        assert_eq!(read.logs.len(), 1);
        assert_eq!(read.logs[0].level, "Fatal");
        assert!(read.names[0].average.is_nan());
        assert!(read.partial && read.error.as_deref() == Some("No access."));
    }

    #[test]
    fn an_answer_of_another_shape_reads_as_unknown() {
        for answer in [
            json!(null),
            json!([]),
            json!({"processes": 3, "error": null}),
        ] {
            let processes = Processes::read(&answer);
            assert!(processes.list.is_empty() && processes.error.is_none());
            assert!(processes.count.is_nan());
            assert_eq!(percent(processes.cpu), "\u{2014}");
            assert_eq!(pid(processes.server_pid), "\u{2014}");
            let history = History::read(&answer);
            assert!(history.bars.is_empty() && history.processes.is_empty());
            assert_eq!(cpu_time(history.cpu_seconds), "\u{2014}");
            assert_eq!(duration(history.interval), "\u{2014}");
            let traces = Traces::read(&answer);
            assert!(!traces.partial && traces.logs.is_empty() && traces.error.is_none());
        }
        // A failure of a shape to come is still one.
        let failed = Processes::read(&json!({"error": some(json!({"code": 4}))}));
        assert_eq!(failed.error.as_deref(), Some("The server gave no reason."));
    }

    #[test]
    fn the_formats_are_those_of_t3() {
        for (value, written) in [
            (0.4, "0 ms"),
            (999.4, "999 ms"),
            (999.6, "1 s"),
            (1500.0, "1.50 s"),
            (2000.0, "2 s"),
            (12_340.0, "12.3 s"),
            (20_010.0, "20 s"),
        ] {
            assert_eq!(duration(value), written);
        }
        for (value, written) in [
            (0.0, "0s"),
            (1.234, "1.23s"),
            (12.34, "12.3s"),
            (59.97, "1m"),
            (90.0, "1.50m"),
            (3599.0, "1h"),
            (5400.0, "1.50h"),
        ] {
            assert_eq!(cpu_time(value), written);
        }
        assert_eq!(percent(12.34), "12.3%");
        for (command, name) in [
            ("/nix/store/x/bin/node --flag", "node"),
            ("\"C:\\\\Tools\\\\pwsh.exe\" -c x", "pwsh.exe"),
            ("'zsh'", "zsh"),
            ("/", "/"),
            ("  ", "  "),
            ("", "\u{2014}"),
        ] {
            assert_eq!(process_name(command), name);
        }
        assert_eq!(short_trace("abc"), "abc");
        let long = format!("{}é{}", "a".repeat(20), "b".repeat(20));
        assert_eq!(
            short_trace(&long),
            format!("{}...{}", "a".repeat(18), "b".repeat(10))
        );
    }
}
