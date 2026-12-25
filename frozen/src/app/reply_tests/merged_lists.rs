//! The core merges the thread lists of several servers by the places that the client gives
//! (`pluto_core::merged_threads`). With the sidebar's rule for a place, the merged rows are in the
//! order that the sidebar gives the same threads in one list.

use std::cmp::Reverse;
use std::sync::Arc;

use pluto_core::merged_threads::{ServerThreads, merged};

use super::*;
use crate::model::Thread;
use crate::ui::sidebar::{activity_at, sections};

/// The place of an active thread (`sidebar::sort_active`).
type Place = (bool, Reverse<i64>, String);

fn place(thread: &Thread) -> Place {
    let at = crate::timeline::parse_time(activity_at(thread)).map_or(0, |at| at.timestamp_millis());
    (
        thread.active_run_id.is_none(),
        Reverse(at),
        thread.id.clone(),
    )
}

/// A server's active threads, in the sidebar's order.
fn list(environment: &str, threads: &[Arc<Thread>]) -> ServerThreads<Place> {
    let sections = sections(threads.iter().map(|thread| &**thread), chrono::Utc::now());
    let of = |thread: &Thread| threads.iter().find(|it| it.id == thread.id).cloned();
    let rows = sections.active.iter().filter_map(|&thread| of(thread));
    ServerThreads {
        environment: environment.into(),
        name: environment.into(),
        threads: Some(rows.map(|thread| (place(&thread), thread)).collect()),
        answers: true,
    }
}

#[test]
fn several_lists_merge_in_the_sidebars_own_order() {
    let thread = |number: usize| {
        // Several worked last at the same minute, and one in seven works now.
        let at = format!("2026-12-24T10:{:02}:00.000Z", number * 7 % 24);
        let later = format!("2026-12-24T11:{:02}:00.000Z", number * 11 % 60);
        let raw = json!({"id": format!("t{number}"), "projectId": "p", "title": "", "createdAt": at,
            "updatedAt": at, "latestUserMessageAt": number.is_multiple_of(5).then_some(later),
            "activeRunId": number.is_multiple_of(7).then_some("run")});
        Arc::new(Thread::from_shell(&raw).expect("a thread"))
    };
    let threads: Vec<_> = (0..60).map(thread).collect();
    let (first, rest) = threads.split_at(17);
    let (second, third) = rest.split_at(20);
    let servers = [
        list("one", first),
        list("two", second),
        list("three", third),
    ];
    let rows = merged(&servers).rows;
    let rows: Vec<_> = rows.iter().map(|row| row.thread.id.as_str()).collect();

    let together = sections(threads.iter().map(|thread| &**thread), chrono::Utc::now());
    let together: Vec<_> = together.active.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(rows.len(), 60);
    assert_eq!(rows, together);
}
