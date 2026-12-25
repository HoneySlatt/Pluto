//! The threads of several servers in one list, which names the servers that did not answer
//! (docs/adr/0110-several-servers-wait-for-uwui.md). No client shows it yet.
//!
//! The order is the client's own: it puts each server's threads in order by its rule, and keeps
//! that order, with each thread's place by the rule, until this server's list changes. Only the
//! places are compared here. Working them out again for every server would cost more than the
//! frame has: reading one time for each of 23,000 threads takes a millisecond by itself.

use std::sync::Arc;

use crate::model::Thread;

/// One server's threads, as the client lists them.
pub struct ServerThreads<P> {
    /// The server's `environmentId`, its own. Its name, its folders and its threads' ids may be
    /// another server's too.
    pub environment: String,
    pub name: String,
    /// Each thread with its place, in order. None until the server gave its list once.
    pub threads: Option<Vec<(P, Arc<Thread>)>>,
    /// Whether the server answers now. While it does not, its threads are the last it gave.
    pub answers: bool,
}

pub struct Row<'a, P> {
    pub server: &'a ServerThreads<P>,
    pub thread: &'a Arc<Thread>,
    place: &'a P,
}

impl<P> Row<'_, P> {
    /// Whether the row says how the thread was when its server last answered.
    pub fn is_old(&self) -> bool {
        !self.server.answers
    }
}

pub struct Merged<'a, P> {
    /// Threads of several servers at one place go by their servers' ids; those of one server stay
    /// in the order it gave.
    pub rows: Vec<Row<'a, P>>,
    /// The servers that do not answer, whether they gave rows before or not.
    pub silent: Vec<&'a ServerThreads<P>>,
}

/// Merges the lists of `servers`, one for each `environmentId`.
pub fn merged<P: Ord>(servers: &[ServerThreads<P>]) -> Merged<'_, P> {
    let count = servers
        .iter()
        .map(|server| server.threads.as_ref().map_or(0, Vec::len));
    let mut rows = Vec::with_capacity(count.sum());
    for server in servers {
        let threads = server.threads.iter().flatten();
        rows.extend(threads.map(|(place, thread)| Row {
            server,
            thread,
            place,
        }));
    }
    // This sort finds the lists already in order and only merges them.
    rows.sort_by(|a, b| {
        let places = a.place.cmp(b.place);
        places.then_with(|| a.server.environment.cmp(&b.server.environment))
    });
    Merged {
        rows,
        silent: servers.iter().filter(|server| !server.answers).collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::*;

    /// As the sidebar orders its threads: the section, those that work first, the latest first,
    /// then the id.
    type Place = (u8, bool, Reverse<i64>, String);

    fn thread(id: &str, working: bool, at: i64) -> (Place, Arc<Thread>) {
        let raw = json!({"id": id, "projectId": "p", "title": id, "createdAt": "", "updatedAt": "",
            "activeRunId": working.then_some("run")});
        let thread = Thread::from_shell(&raw).expect("a thread");
        ((1, !working, Reverse(at), id.into()), Arc::new(thread))
    }

    /// A server that answers, its threads put in order.
    fn server(environment: &str, mut threads: Vec<(Place, Arc<Thread>)>) -> ServerThreads<Place> {
        threads.sort_by(|(a, _), (b, _)| a.cmp(b));
        ServerThreads {
            environment: environment.into(),
            name: "Studio".into(),
            threads: Some(threads),
            answers: true,
        }
    }

    fn rows<'a>(merged: &Merged<'a, Place>) -> Vec<(&'a str, &'a str)> {
        let row = |row: &Row<'a, Place>| (row.server.environment.as_str(), row.thread.id.as_str());
        merged.rows.iter().map(row).collect()
    }

    #[test]
    fn the_rows_of_every_server_go_in_one_order() {
        let servers = [
            server("a", vec![thread("1", false, 50), thread("2", true, 10)]),
            server("b", vec![thread("3", false, 60), thread("4", false, 40)]),
            server("c", vec![thread("5", true, 20)]),
        ];
        let merged = merged(&servers);
        assert_eq!(
            rows(&merged),
            [("c", "5"), ("a", "2"), ("b", "3"), ("a", "1"), ("b", "4")]
        );
        assert!(merged.silent.is_empty());
    }

    /// The same thread id, project, name and time on two servers: two rows, each of its own
    /// server, in an order that does not depend on which server comes first.
    #[test]
    fn two_servers_that_say_the_same_stay_two() {
        let of = |environment| server(environment, vec![thread("t", false, 1)]);
        for servers in [[of("a"), of("b")], [of("b"), of("a")]] {
            let merged = merged(&servers);
            assert_eq!(rows(&merged), [("a", "t"), ("b", "t")]);
            for row in &merged.rows {
                let own = row.server.threads.as_ref().expect("its list");
                assert!(Arc::ptr_eq(row.thread, &own[0].1));
            }
        }
    }

    #[test]
    fn a_server_that_is_down_keeps_its_last_rows_and_is_named() {
        let mut servers = [
            server("a", vec![thread("1", false, 1)]),
            server("b", vec![thread("2", false, 2)]),
            // Lost before its first list, and connected but not listed yet.
            server("c", Vec::new()),
            server("d", Vec::new()),
        ];
        servers[1].answers = false;
        servers[2].answers = false;
        servers[2].name = "Attic".into();
        servers[2].threads = None;
        servers[3].threads = None;
        let merged = merged(&servers);
        let old: Vec<_> = merged
            .rows
            .iter()
            .map(|row| (row.thread.id.as_str(), row.is_old()))
            .collect();
        assert_eq!(old, [("2", true), ("1", false)]);
        let silent = merged.silent.iter();
        let silent: Vec<_> = silent
            .map(|s| (s.name.as_str(), s.environment.as_str()))
            .collect();
        assert_eq!(silent, [("Studio", "b"), ("Attic", "c")]);
    }

    #[test]
    fn no_server_gives_no_row() {
        let merged = merged::<Place>(&[]);
        assert!(merged.rows.is_empty() && merged.silent.is_empty());
    }

    /// 10 servers of 2,300 threads, the size of a long-time user's list. Timed in a release build
    /// only; the best of many, since other programs only ever add to it.
    #[test]
    fn ten_long_lists_merge_within_two_milliseconds() {
        let servers: Vec<_> = (0..10)
            .map(|of| {
                let threads = (0..2_300).map(|i| {
                    // Spread, so that the lists interleave.
                    let at = (i * 7_919 + of * 104_729) % 1_000_003;
                    thread(&format!("{of}-{i}"), i % 40 == 0, at)
                });
                server(&of.to_string(), threads.collect())
            })
            .collect();
        let mut best = Duration::MAX;
        for _ in 0..50 {
            let start = Instant::now();
            let merged = std::hint::black_box(merged(std::hint::black_box(&servers)));
            best = best.min(start.elapsed());
            assert_eq!(merged.rows.len(), 23_000);
            assert!(merged.rows.is_sorted_by_key(|row| row.place));
        }
        println!("10 servers of 2,300 threads merge in {best:?}");
        assert!(
            cfg!(debug_assertions) || best < Duration::from_millis(2),
            "{best:?}"
        );
    }
}
