//! The page, against a server that answers what the tests say.

use eframe::egui::{Key, Modifiers, Vec2};

use super::*;
use crate::protocol::{NO_RECEIPT, UNKNOWN_REQUEST};
use crate::ui::settings_parts::testing::{Client, Sent};

pub(in crate::ui) const ALL: &[&str] = &[
    DIAGNOSTICS_READ,
    ENVIRONMENT_MAINTAIN,
    "orchestration:operate",
];
const SIZE: Vec2 = Vec2::new(1440.0, 2600.0);
const PROCESSES: &str = "server.getProcessDiagnostics";
const HISTORY: &str = "server.getProcessResourceHistory";
const TRACES: &str = "server.getTraceDiagnostics";
const SIGNAL: &str = "server.signalProcess";

/// `minutes` ago, as the server writes it.
fn ago(minutes: i64) -> String {
    let time = chrono::Utc::now() - chrono::TimeDelta::minutes(minutes);
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn none() -> Value {
    json!({"_tag": "None"})
}

fn some(value: Value) -> Value {
    json!({"_tag": "Some", "value": value})
}

fn process(pid: u64, depth: u64, command: &str, children: &[u64]) -> Value {
    json!({"pid": pid, "startTimeMs": pid * 1000, "ppid": 1, "pgid": none(), "status": "S",
        "cpuPercent": 12.34, "rssBytes": 52_428_800, "elapsed": "01:00", "command": command,
        "depth": depth, "childPids": children})
}

pub(in crate::ui) fn processes() -> Value {
    json!({"serverPid": 4100, "readAt": ago(0), "processCount": 4, "totalRssBytes": 734_003_200,
    "totalCpuPercent": 37.02, "error": none(), "processes": [
        process(4210, 0, "/nix/store/abc-codex/bin/codex app-server --listen stdio", &[4211]),
        process(4211, 1, "bash -lc 'cargo test --workspace'", &[4212]),
        process(4212, 2, "/opt/rust/bin/cargo test --workspace", &[]),
        process(4300, 0, "node /srv/tools/language-server.js --stdio", &[]),
    ]})
}

pub(in crate::ui) fn history() -> Value {
    let used = |key: &str, command: &str, depth: u64, root: bool| {
        json!({"processKey": key, "pid": 4100 + depth, "ppid": 1, "command": command,
            "depth": depth, "isServerRoot": root, "firstSeenAt": ago(9), "lastSeenAt": ago(0),
            "currentCpuPercent": 3.2, "avgCpuPercent": 8.41, "maxCpuPercent": 61.0,
            "cpuSecondsApprox": 74.5, "currentRssBytes": 1, "maxRssBytes": 209_715_200,
            "sampleCount": 540})
    };
    let bucket = |index: u32| {
        let peak = f64::from((index * 37) % 90 + 5);
        json!({"startedAt": ago(1), "endedAt": ago(0), "avgCpuPercent": peak / 2.5,
            "maxCpuPercent": peak, "maxRssBytes": 1, "maxProcessCount": 4})
    };
    json!({"readAt": ago(0), "windowMs": 900_000, "bucketMs": 60_000, "sampleIntervalMs": 1000,
        "retainedSampleCount": 12_540, "totalCpuSecondsApprox": 93.0,
        "buckets": (0..15).map(bucket).collect::<Vec<_>>(), "error": none(),
        "topProcesses": [used("root", "node /srv/server/bin.js", 0, true),
            used("codex", "/nix/store/abc-codex/bin/codex app-server", 1, false),
            used("cargo", "cargo test --workspace", 3, false)]})
}

pub(in crate::ui) fn traces() -> Value {
    let cause = "Error: spawn git ENOENT\n    at ChildProcess._handle.onexit (node:internal)\n    \
                 at onErrorNT (node:internal/child_process:484:16)\n    at processTicks";
    let trace = "4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7";
    json!({"traceFilePath": "/srv/t", "scannedFilePaths": ["/srv/t"], "readAt": ago(3),
        "recordCount": 48_211, "parseErrorCount": 0, "firstSpanAt": none(), "lastSpanAt": none(),
        "failureCount": 3, "interruptionCount": 0, "slowSpanThresholdMs": 1000,
        "slowSpanCount": 7, "logLevelCounts": {},
        "topSpansByCount": [{"name": "orchestration.dispatch", "count": 12_001,
            "failureCount": 2, "totalDurationMs": 1, "averageDurationMs": 4.4,
            "maxDurationMs": 2310.0}],
        "slowestSpans": [{"name": "git.status", "durationMs": 12_340.0, "endedAt": ago(12),
            "traceId": trace, "spanId": "a"}],
        "commonFailures": [{"name": "git.fetch", "cause": cause, "count": 1204,
            "lastSeenAt": ago(4), "traceId": trace, "spanId": "a"}],
        "latestFailures": [{"name": "git.fetch", "cause": cause, "durationMs": 81.0,
            "endedAt": ago(4), "traceId": trace, "spanId": "a"},
            {"name": "provider.start", "cause": "Timed out.", "durationMs": 30_000.0,
                "endedAt": ago(90), "traceId": trace, "spanId": "b"}],
        "latestWarningAndErrorLogs": [{"spanName": "provider.start", "level": "Warning",
            "message": "The agent took more than 20 s to answer.", "seenAt": ago(90),
            "traceId": trace, "spanId": "b"}],
        "partialFailure": none(), "error": none()})
}

/// The key of the only request of `method` in `sent`, and what it carries.
fn request(sent: &[Sent], method: &str) -> (String, Value) {
    let found = sent.iter().filter_map(|sent| match sent {
        Sent::Request(name, key, payload) if *name == method => Some((key, payload)),
        _ => None,
    });
    let found: Vec<_> = found.collect();
    assert_eq!(found.len(), 1, "{method}: {sent:?}");
    (found[0].0.clone(), found[0].1.clone())
}

/// What was asked, but for the samples, which are asked for with each history.
fn methods(sent: &[Sent]) -> Vec<&str> {
    let names = sent.iter().filter_map(|sent| match sent {
        Sent::Request(method, ..) | Sent::Stream(method, ..) => Some(*method),
        Sent::Hold(..) => None,
        Sent::Stop(key) => Some(key.as_str()),
    });
    let names: Vec<_> = names.collect();
    let held = sent.iter().filter(|sent| **sent == sampling()).count();
    let asked = names.iter().filter(|name| **name == HISTORY).count();
    assert_eq!(held, asked, "{sent:?}");
    names
}

/// Asks the server to sample for some time more.
fn sampling() -> Sent {
    let method = "subscribeResourceTelemetry";
    Sent::Hold(method, SAMPLING.into(), Duration::from_secs(15))
}

/// The page with all that the server says.
fn answered(size: Vec2, permissions: &[&str]) -> Client {
    let mut client = Client::new(KEY, size, Some(permissions));
    client.open(DIAGNOSTICS_PAGE);
    let sent = client.sent();
    for (method, answer) in [
        (PROCESSES, processes()),
        (HISTORY, history()),
        (TRACES, traces()),
    ] {
        client.answer(&request(&sent, method).0, Ok(answer));
    }
    assert_eq!(client.sent(), []);
    client
}

#[test]
fn nothing_is_asked_while_the_page_is_closed() {
    // All of the General page, whose button is at its end.
    let mut client = Client::new(KEY, Vec2::new(1440.0, 3400.0), Some(ALL));
    client.open(0);
    client.pass(20.0);
    assert_eq!(client.sent(), []);
    // The way T3 leads to it.
    client.click("View diagnostics");
    let sent = client.sent();
    assert_eq!(methods(&sent), [PROCESSES, HISTORY, TRACES]);
    assert_eq!(sent[0], sampling());
    assert_eq!(request(&sent, PROCESSES).1, json!({}));
    assert_eq!(request(&sent, TRACES).1, json!({}));
    let (key, input) = request(&sent, HISTORY);
    assert_eq!(input, json!({"windowMs": 900_000, "bucketMs": 60_000}));
    assert!(client.shows("Loading live processes...") && client.shows("Loading failures..."));

    client.open(0);
    assert_eq!(client.sent(), [Sent::Stop(SAMPLING.into())]);
    client.answer(&key, Ok(history()));
    assert!(client.app().diagnostics.history.answer.is_none());
    client.pass(20.0);
    assert_eq!(client.sent(), []);
    assert!(client.toasts().is_empty());
}

#[test]
fn the_history_alone_is_asked_again_every_five_seconds() {
    let mut client = answered(SIZE, ALL);
    let rest = client.rest();
    assert!(
        rest > Duration::from_secs(3) && rest < Duration::from_secs(5),
        "{rest:?}"
    );
    client.pass(2.0);
    assert_eq!(client.sent(), []);
    client.pass(2.5);
    let sent = client.sent();
    assert_eq!(methods(&sent), [HISTORY]);
    // Not while one is on its way, and nothing is drawn to wait for it.
    client.pass(6.0);
    assert_eq!(client.sent(), []);
    assert!(client.rest() > Duration::from_secs(10));
    client.answer(&request(&sent, HISTORY).0, Ok(history()));
    let sent = client.sent();
    assert_eq!(methods(&sent), [HISTORY]);
    // A failure says why, and the last answer stays.
    client.answer(&request(&sent, HISTORY).0, Err("ps timed out"));
    assert!(client.shows("ps timed out") && client.shows("12,540"));

    client.click_named("Refresh process diagnostics");
    client.click_named("Refresh trace diagnostics");
    assert_eq!(methods(&client.sent()), [PROCESSES, TRACES]);
    // Each on its way already.
    client.click_named("Refresh process diagnostics");
    assert_eq!(client.sent(), []);
}

#[test]
fn another_window_is_another_question() {
    let mut client = answered(SIZE, ALL);
    client.pass(5.5);
    let late = request(&client.sent(), HISTORY).0;
    client.click("1h");
    let (key, input) = request(&client.sent(), HISTORY);
    assert_eq!(input, json!({"windowMs": 3_600_000, "bucketMs": 300_000}));
    // The answer for the last window comes after the question for this one.
    client.answer(&late, Ok(history()));
    assert!(client.shows("Collecting process resource samples..."));
    client.answer(&key, Ok(history()));
    assert!(!client.shows("Collecting process resource samples..."));
}

#[test]
fn all_that_the_server_says_is_shown() {
    let mut client = answered(SIZE, ALL);
    for wanted in [
        "4",
        "37.0%",
        "700 MB",
        "4100",
        "codex",
        "Agent",
        "Subprocess",
        "Process",
        "12.3%",
        "50.0 MB",
        "1.55m",
        "12,540",
        "1 s",
        "61.0%",
        "200 MB",
        "48,211",
        "git.fetch",
        "Timed out.",
        "30 s",
        "1h ago",
        "1,204",
        "git.status",
        "4bf92f3577b34da6a3...aa0ba902b7",
        "WARNING",
        "12,001",
        "2.31 s",
        "Checked 3m ago",
    ] {
        assert!(client.shows(wanted), "{wanted}: {:?}", client.texts());
    }

    // The children go with their parent, and come back.
    assert!(client.shows("cargo test --workspace"));
    client.click_named("Collapse bash");
    assert!(client.has_named("Send SIGKILL to bash (4211)"));
    assert!(!client.has_named("Send SIGKILL to cargo (4212)"));
    client.click_named("Expand bash");
    assert!(client.has_named("Send SIGKILL to cargo (4212)"));

    // A long text is cut until it is asked for whole.
    let cut = |client: &Client| {
        let texts = client.texts();
        let cause = texts.iter().filter(|(text, _)| text.contains("ENOENT"));
        cause
            .map(|(_, rect)| rect.height())
            .fold(f32::INFINITY, f32::min)
    };
    let short = cut(&client);
    client.click("Show full error");
    client.click("Show full error");
    assert!(cut(&client) > short, "{:?}", client.texts());
    client.click("Show less");
    assert_eq!(cut(&client), short);
}

#[test]
fn a_signal_is_confirmed_then_names_the_very_process() {
    let mut client = answered(SIZE, ALL);
    client.click_named("Send SIGKILL to cargo (4212)");
    assert!(client.shows("Send SIGKILL to cargo?"));
    assert!(client.shows("Send SIGKILL to process 4212? This cannot be handled by the process."));
    client.click("Cancel");
    client.click_named("Send SIGINT to bash (4211)");
    client.harness.key_press(Key::Escape);
    client.steps(2);
    assert!(!client.app().diagnostics.dialog_open());
    assert_eq!(client.app().settings_page, Some(DIAGNOSTICS_PAGE));
    assert_eq!(client.sent(), []);

    client.click_named("Send SIGINT to bash (4211)");
    client.click("Send SIGINT");
    let sent = client.sent();
    let (key, payload) = request(&sent, SIGNAL);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        payload,
        json!({"pid": 4211, "startTimeMs": 4_211_000, "signal": "SIGINT"})
    );
    // One at a time.
    client.click_named("Send SIGKILL to node (4300)");
    assert!(!client.app().diagnostics.dialog_open());
    client.answer(
        &key,
        Ok(json!({"pid": 4211, "signal": "SIGINT", "signaled": true, "message": none()})),
    );
    assert!(client.toasts().is_empty());
    assert_eq!(methods(&client.sent()), [PROCESSES]);
}

#[test]
fn a_signal_that_failed_says_why() {
    let gone = "Process 4300 no longer matches the selected process identity.";
    for (answer, title, words) in [
        (
            Ok(json!({"signaled": false, "message": some(json!(gone))})),
            "Process already exited",
            "The process is not a child of the T3 Server. It might already have exited.",
        ),
        (
            Ok(json!({"signaled": false, "message": some(json!("Not permitted."))})),
            "Could not send SIGKILL",
            "Not permitted.",
        ),
        (
            Ok(json!({"signaled": false, "message": none()})),
            "Could not send SIGKILL",
            "Failed to send SIGKILL.",
        ),
        (
            Err("This request needs more."),
            "Could not send SIGKILL",
            "This request needs more.",
        ),
    ] {
        let mut client = answered(SIZE, ALL);
        client.click_named("Send SIGKILL to node (4300)");
        client.click("Send SIGKILL");
        let (key, _) = request(&client.sent(), SIGNAL);
        client.answer(&key, answer);
        assert_eq!(client.toasts(), [title]);
        assert!(client.shows(words), "{:?}", client.texts());
        assert_eq!(methods(&client.sent()), [PROCESSES]);
    }
}

#[test]
fn what_the_connection_may_not_do_is_not_asked() {
    let mut client = Client::new(KEY, SIZE, Some(&["orchestration:read"]));
    client.open(DIAGNOSTICS_PAGE);
    client.pass(20.0);
    assert_eq!(client.sent(), []);
    assert!(client.shows("This connection does not have access to diagnostics and usage."));

    let mut client = answered(SIZE, &[DIAGNOSTICS_READ]);
    client.click_named("Send SIGKILL to node (4300)");
    assert!(!client.app().diagnostics.dialog_open());
    assert!(!client.has_named("Open logs folder"));

    // Learnt while the page is open.
    let mut client = Client::new(KEY, SIZE, None);
    client.open(DIAGNOSTICS_PAGE);
    assert_eq!(client.sent().len(), 4);
    let session = json!({"authenticated": true, "permissions": []});
    client.answer("auth-session", Ok(session));
    assert_eq!(client.sent(), [Sent::Stop(SAMPLING.into())]);
    client.pass(20.0);
    assert_eq!(client.sent(), []);
}

#[test]
fn an_older_server_is_asked_once() {
    let mut client = Client::new(KEY, SIZE, Some(ALL));
    client.open(DIAGNOSTICS_PAGE);
    for sent in client.sent() {
        match sent {
            Sent::Request(_, key, _) => client.answer(&key, Err(UNKNOWN_REQUEST)),
            // The connection keeps to itself that the server has none.
            Sent::Hold(..) => {}
            Sent::Stream(..) | Sent::Stop(_) => unreachable!(),
        }
    }
    let texts = client.texts();
    let said = |text: &str| {
        texts
            .iter()
            .filter(|(shown, _)| shown.contains(text))
            .count()
    };
    assert_eq!(said("older than this version of Pluto"), 3);
    assert_eq!(said(UNKNOWN_REQUEST), 0);
    assert!(client.toasts().is_empty());
    client.pass(20.0);
    assert_eq!(client.sent(), []);
}

#[test]
fn a_lost_connection_asks_again_for_what_it_lost() {
    let mut client = Client::new(KEY, SIZE, Some(ALL));
    client.open(DIAGNOSTICS_PAGE);
    let sent = client.sent();
    client.answer(&request(&sent, PROCESSES).0, Ok(processes()));
    let late = request(&sent, TRACES).0;
    client.lose_connection();
    assert!(client.mentions("this is what it said last"));
    client.click_named("Refresh process diagnostics");
    client.click_named("Send SIGKILL to node (4300)");
    assert!(!client.app().diagnostics.dialog_open());
    client.reconnect();
    // The stream comes back with the client's others.
    assert_eq!(methods(&client.sent()), [HISTORY, TRACES]);
    client.answer(&late, Ok(traces()));
    assert!(client.app().diagnostics.traces.answer.is_none());
}

#[test]
fn an_answer_from_the_last_server_changes_nothing() {
    let mut client = answered(SIZE, ALL);
    client.click_named("Send SIGKILL to node (4300)");
    client.click("Send SIGKILL");
    client.click_named("Refresh trace diagnostics");
    let sent = client.sent();
    client.click_named("Send SIGKILL to cargo (4212)");
    client.app().forget_server();
    client.app().settings_page = None;
    client.steps(2);
    client.open(DIAGNOSTICS_PAGE);
    client.answer(&request(&sent, TRACES).0, Ok(traces()));
    client.answer(&request(&sent, SIGNAL).0, Err("Not permitted."));
    assert!(client.toasts().is_empty());
    assert!(client.app().diagnostics.traces.answer.is_none());
    assert!(client.app().diagnostics.processes.answer.is_none());
}

#[test]
fn a_part_that_could_not_be_read_is_said() {
    let mut client = answered(SIZE, ALL);
    client.click_named("Refresh trace diagnostics");
    let mut partial = traces();
    partial["partialFailure"] = some(json!(true));
    partial["error"] = some(json!({"kind": "trace-file-read-failed", "message": "No access."}));
    let (key, _) = request(&client.sent(), TRACES);
    client.answer(&key, Ok(partial));
    assert!(
        client.shows(
            "Some trace files could not be read, so diagnostics may be incomplete. No access."
        )
    );
    client.click_named("Refresh process diagnostics");
    let (key, _) = request(&client.sent(), PROCESSES);
    client.answer(&key, Ok(json!({"odd": 1})));
    assert!(client.shows("No live descendant processes found."));
    assert!(client.shows("\u{2014}"));
}

#[test]
fn many_processes_draw_those_on_screen_alone() {
    let mut client = answered(Vec2::new(1440.0, 900.0), ALL);
    let mut many = processes();
    many["processes"] = (1..5000)
        .map(|pid| process(pid, 0, &format!("worker-{pid}"), &[]))
        .collect();
    client.click_named("Refresh process diagnostics");
    let (key, _) = request(&client.sent(), PROCESSES);
    client.answer(&key, Ok(many));
    let texts = client.texts();
    let rows = texts.iter().filter(|(text, _)| text.starts_with("worker-"));
    // A name and a command each.
    assert!((2..80).contains(&rows.count()), "{}", texts.len());
}

#[test]
fn the_keyboard_answers_the_question_alone() {
    let mut client = answered(SIZE, ALL);
    client.click_named("Send SIGKILL to cargo (4212)");
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    let round = ["Send SIGKILL", "Close", "Cancel"];
    assert_eq!(client.tabs(6), [round, round].concat());
    client.press(Key::Tab);
    client.press(Key::Enter);
    let (_, payload) = request(&client.sent(), SIGNAL);
    assert_eq!(payload["pid"], 4212);
}

#[test]
fn a_signal_without_an_answer_may_have_been_sent() {
    let said = "SIGKILL may have been sent";
    let ask = || {
        let mut client = answered(SIZE, ALL);
        client.click_named("Send SIGKILL to node (4300)");
        client.click("Send SIGKILL");
        let key = request(&client.sent(), SIGNAL).0;
        (client, key)
    };
    let (mut client, _) = ask();
    client.lose_connection();
    assert!(
        client.toasts().contains(&said.to_owned()),
        "{:?}",
        client.toasts()
    );
    client.reconnect();
    assert!(methods(&client.sent()).contains(&PROCESSES));

    // The page closed meanwhile.
    let (mut client, _) = ask();
    client.open(0);
    client.lose_connection();
    assert!(client.toasts().contains(&said.to_owned()));

    // The time for an answer passed.
    let (mut client, key) = ask();
    client.answer(&key, Err(NO_RECEIPT));
    assert_eq!(client.toasts(), [said]);
    assert!(!client.mentions("conversation"));
    assert_eq!(methods(&client.sent()), [PROCESSES]);

    // The user left the server.
    let (mut client, _) = ask();
    client.app().change_server();
    client.steps(2);
    assert_eq!(client.toasts(), [said]);
    assert!(client.app().diagnostics.signaling.is_none());
}

#[test]
fn the_keyboard_goes_through_a_long_table_both_ways() {
    // The table ends under the window's edge.
    let mut client = answered(Vec2::new(1440.0, 560.0), ALL);
    let mut many = processes();
    many["processes"] = (1..=60)
        .map(|pid| process(pid, 0, &format!("worker-{pid}"), &[]))
        .collect();
    client.click_named("Refresh process diagnostics");
    let (key, _) = request(&client.sent(), PROCESSES);
    client.answer(&key, Ok(many));
    let on_screen = |client: &Client, row: u64| {
        let name = format!("worker-{row}");
        let texts = client.texts();
        let place = texts.iter().find(|(text, _)| *text == name);
        let (_, place) = place.unwrap_or_else(|| panic!("{name} is not drawn"));
        // Under the page's bar.
        assert!(
            place.top() > 52.0 && place.bottom() < 560.0,
            "{name}: {place:?}"
        );
    };
    client.click_named("Refresh process diagnostics");
    let reached = client.tabs(1)[0].clone();
    let mut names = vec![reached];
    while !names.last().unwrap().contains("INT to worker-1 ") {
        names.extend(client.tabs(1));
        assert!(names.len() < 20, "{names:?}");
    }
    for row in 2..=60 {
        let reached = client.tabs(2);
        let wanted = [
            format!("Send SIGKILL to worker-{row} ({row})"),
            format!("Send SIGINT to worker-{row} ({row})"),
        ];
        assert_eq!(reached, wanted);
        on_screen(&client, row);
    }
    // Then on to what follows, and back.
    let next = client.tabs(1);
    assert!(!next[0].contains("worker"), "{next:?}");
    for row in (1..=60).rev() {
        for signal in ["SIGINT", "SIGKILL"] {
            client
                .harness
                .key_press_modifiers(Modifiers::SHIFT, Key::Tab);
            client.steps(3);
            let wanted = format!("Send {signal} to worker-{row} ({row})");
            assert_eq!(client.focused(), Some(wanted));
        }
        on_screen(&client, row);
    }
}

#[test]
fn nothing_is_asked_while_the_window_is_hidden() {
    let mut client = answered(SIZE, ALL);
    client.rest();
    // Hidden, a window gets a frame a second at the most, and the first of them at any time of
    // that second.
    for first in [0.1, 0.9, 0.01] {
        client.frame(5.5);
        // egui may lay a frame out twice.
        assert!(client.frame(0.0) < Duration::from_millis(2));
        // To know whether it is, two more are asked for at the most, and none after them.
        let mut rest = client.frame(first);
        if rest < Duration::from_millis(2) {
            rest = client.frame(1.0);
        }
        assert!(rest > Duration::from_secs(10), "{rest:?}");
        assert_eq!(client.sent(), []);
    }

    // It comes back, for whatever reason it is drawn.
    client.steps(3);
    let (key, _) = request(&client.sent(), HISTORY);
    client.answer(&key, Ok(history()));
    client.pass(5.5);
    let sent = client.sent();
    assert_eq!(methods(&sent), [HISTORY]);
    // Asked for by hand while it looks, and answered late: it looks from the start again.
    client.answer(&request(&sent, HISTORY).0, Ok(history()));
    client.frame(5.5);
    client.app().diagnostics.history.wanted = true;
    client.frame(0.01);
    let (key, _) = request(&client.sent(), HISTORY);
    client.frame(6.0);
    client.answer(&key, Ok(history()));
    let sent = client.sent();
    assert_eq!(methods(&sent), [HISTORY]);
    // An answer that comes once it is hidden brings no other question.
    client.answer(&request(&sent, HISTORY).0, Ok(history()));
    client.frame(5.5);
    assert!(client.frame(1.0) > Duration::from_secs(10));
    assert_eq!(client.sent(), []);
}

#[test]
fn two_processes_of_one_name_are_told_apart() {
    let mut client = answered(Vec2::new(720.0, 2600.0), ALL);
    for pid in ["4210", "4211", "4212", "4300", "4101", "4103"] {
        assert!(client.shows(pid), "{pid}: {:?}", client.texts());
    }
    for shown in ["12.3%", "50.0 MB", "1.24m", "200 MB"] {
        assert!(client.shows(shown), "{shown}");
    }
    // Under the server itself, whose name has no more room than theirs.
    let mut deep = processes();
    deep["processes"][3]["pid"] = json!(4_194_304);
    client.click_named("Refresh process diagnostics");
    let (key, _) = request(&client.sent(), PROCESSES);
    client.answer(&key, Ok(deep));
    let texts = client.texts();
    let (_, pid) = texts.iter().find(|(text, _)| text == "4194304").unwrap();
    for (text, place) in &texts {
        let beside = place.center().y == pid.center().y && place != pid;
        assert!(!beside || !place.intersects(*pid), "{text}");
    }
}

/// For whoever wants to look at them. The window is never narrower than 720 points; the widths
/// under it are those of a compositor that does not ask.
#[test]
fn the_page_is_drawn_at_every_width() {
    for width in [360.0, 616.0, 720.0, 1440.0] {
        let mut client = answered(Vec2::new(width, 2600.0), ALL);
        client.picture("diagnostics");
        if width < 600.0 {
            continue;
        }
        client.click_named("Send SIGKILL to cargo (4212)");
        assert!(client.app().diagnostics.dialog_open());
        client.picture("diagnostics-signal");
    }
}
