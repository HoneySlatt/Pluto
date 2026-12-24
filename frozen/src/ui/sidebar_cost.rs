//! What a frame costs with 1,000 threads in the sidebar. Timed, so it is not part of a plain
//! `cargo test`; run it alone, on a quiet machine:
//!
//! ```sh
//! cargo test --release --manifest-path frozen/Cargo.toml -p pluto --lib sidebar_cost -- \
//!     --ignored --nocapture
//! ```

use std::sync::Arc;

use serde_json::{Value, json};

use crate::app::{App, offline_harness};

const THREADS: usize = 1_000;
const FRAMES: usize = 400;
const ROUNDS: usize = 7;

fn at(minutes_ago: usize) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(minutes_ago as i64))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A long-time user's list: 2% pinned, 28% active, 10% snoozed, the rest settled. Every fifth
/// thread is in a group of five, and one in fifty carries a tag.
fn threads(count: usize) -> Value {
    (0..count)
        .map(|i| {
            let mut thread = json!({"id": format!("thread-{i:04}"), "projectId": "p",
                "title": format!("Thread number {i}"), "createdAt": at(i * 7 + 20),
                "updatedAt": at(i * 5 + 3), "latestUserMessageAt": at(i * 5 + 4),
                "branch": "main", "runtimeMode": "full-access",
                "modelSelection": {"instanceId": "codex", "model": "gpt"}});
            match i % 50 {
                0 => {
                    thread["pinnedAt"] = json!(at(i));
                    thread["pinOrderKey"] =
                        json!(format!("m{}b", ["c", "h", "p", "w"][i / 50 % 4]));
                }
                1..=14 => {}
                15..=19 => {
                    thread["snoozedAt"] = json!(at(5));
                    thread["snoozedUntil"] = json!("9999-12-31T23:59:59.000Z");
                }
                _ => {
                    thread["settledOverride"] = json!("settled");
                    thread["settledAt"] = json!(at(i));
                }
            }
            if i % 5 == 0 {
                let group = i / 25;
                thread["group"] = json!({"id": format!("group-{group}"),
                    "name": format!("Group {group}")});
            }
            if i % 50 == 7 {
                thread["tags"] = json!(["later"]);
            }
            thread
        })
        .collect()
}

fn loaded(app: &mut App, settings: Value, threads: &Value) {
    let config = json!({"type": "snapshot", "config": {"providers": [], "settings": settings,
        "environment": {"capabilities": {"threadGroups": true, "threadPinning": true,
            "threadSettlement": true, "threadSnooze": true}}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": threads}});
    app.load_offline(&config, &shell).unwrap();
}

/// The processor time this thread has used, in microseconds: unlike the time that passes, a busy
/// machine hardly adds to it.
fn cpu_time() -> f64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid, exclusively borrowed `timespec` for the whole call, the only
    // memory the call writes, and the clock is one every Linux kernel has.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(result, 0, "no thread clock");
    time.tv_sec as f64 * 1e6 + time.tv_nsec as f64 / 1e3
}

/// The best round's median frame, in microseconds: other programs only ever add to a frame. With
/// `changing`, a thread changes before each one, as when an agent works.
fn frame_cost(settings: &Value, threads: &Value, open_shelves: bool, changing: bool) -> f64 {
    let mut harness = offline_harness();
    harness.set_size(eframe::egui::vec2(1440.0, 900.0));
    let app = harness.state_mut();
    loaded(app, settings.clone(), threads);
    // Without one, the new-thread page looks for the last project used in every thread, many times
    // a frame, which would hide what the sidebar costs.
    app.draft_project_id = Some("p".into());
    app.settled_expanded = open_shelves;
    app.snoozed_expanded = open_shelves;
    harness.run_steps(40);
    (0..ROUNDS)
        .map(|_| {
            let mut frames: Vec<f64> = (0..FRAMES)
                .map(|_| {
                    if changing {
                        let threads = &mut harness.state_mut().state.threads;
                        Arc::make_mut(&mut threads[1]).updated_at = at(0);
                    }
                    let start = cpu_time();
                    harness.step();
                    cpu_time() - start
                })
                .collect();
            frames.sort_by(f64::total_cmp);
            frames[FRAMES / 2]
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
#[ignore = "a timed measure: run it alone, in release"]
fn a_frame_with_1000_threads() {
    let plain = json!({});
    let grouped = json!({"threadGroupsEnabled": true});
    let filtered = json!({"threadGroupsEnabled": true, "hideTaggedThreads": true,
        "hiddenThreadTags": ["later"]});
    println!(
        "no thread: {:.0} us a frame",
        frame_cost(&plain, &json!([]), false, false)
    );
    // They fill the window as 1,000 do: what more those cost grows with the list.
    println!(
        "20 threads, groups off, shelves closed: {:.0} us a frame",
        frame_cost(&plain, &threads(20), false, false)
    );
    let threads = threads(THREADS);
    for (name, settings, changing) in [
        ("groups off", &plain, false),
        ("groups on", &grouped, false),
        ("groups on, tagged threads hidden", &filtered, false),
        ("groups off, one changing", &plain, true),
        ("groups on, one changing", &grouped, true),
    ] {
        for open in [false, true] {
            println!(
                "{THREADS} threads, {name}, shelves {}: {:.0} us a frame",
                if open { "open" } else { "closed" },
                frame_cost(settings, &threads, open, changing)
            );
        }
    }
}
