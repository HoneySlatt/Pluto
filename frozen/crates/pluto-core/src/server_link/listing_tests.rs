//! The list of threads is asked for once: trimmed for a client that can do without the rest, then
//! from where it was, against a server on this computer that answers as T3's does.

use serde_json::json;

use super::list_server::{NEWEST_SETTLED, Server, thread};
use super::sent_once_tests::Client;
use super::*;

/// Four threads at work or just done, and `settled` that are over.
fn threads(settled: usize) -> Vec<Value> {
    (0..4 + settled).map(|n| thread(n, 4)).collect()
}

/// The same, with a subagent at rest and one at work, both of the first thread.
fn with_subagents(settled: usize) -> Vec<Value> {
    let mut threads = threads(settled);
    for (id, run) in [("rests", Value::Null), ("works", json!("run-now"))] {
        let mut child = thread(1, 4);
        child["id"] = json!(id);
        child["activeRunId"] = run;
        child["lineage"] = json!({"rootThreadId": "thread-000000",
            "parentThreadId": "thread-000000", "relationshipToParent": "subagent"});
        threads.push(child);
    }
    threads
}

fn listed(client: &mut Client) {
    client.until("the list", |client| client.state.has_list());
}

/// The connection is cut, then `change` happens on the server, and the client is back.
fn cut_while(server: &Server, client: &mut Client, change: impl FnOnce(&Server)) {
    let (before, asked) = (client.cuts, server.host().asked.len());
    server.host().cut();
    client.until("the cut", |client| client.cuts > before);
    change(server);
    let sequence = server.host().sequence;
    client.until("the list again", |client| {
        server.host().asked.len() > asked && client.state.list_sequence() == Some(sequence)
    });
}

#[test]
fn a_light_list_leaves_out_what_is_over_and_what_rests() {
    let (server, address) = Server::of(with_subagents(100));
    let mut client = Client::light(address);
    listed(&mut client);
    assert_eq!(
        server.host().asked,
        [json!({"omitIdleSubagents": true, "omitOlderSettled": true})]
    );
    let held = &client.state.threads;
    assert_eq!(held.len(), 4 + NEWEST_SETTLED + 1);
    assert!(held.get("works").is_some());
}

/// The desktop needs every thread: its shelves, its counts and its search read them all.
#[test]
fn a_client_that_needs_every_thread_asks_for_them() {
    let (server, address) = Server::of(with_subagents(100));
    let mut client = Client::of(address);
    listed(&mut client);
    assert_eq!(server.host().asked, [json!({})]);
    assert_eq!(client.state.threads.len(), 106);
}

/// One of T3's before these forms: it is asked as before, and nothing it would not know.
#[test]
fn an_older_server_gives_its_whole_list() {
    let (server, address) = Server::of(with_subagents(100));
    let config = json!({"environment": {"environmentId": "home", "serverVersion": "0.0.45",
        "orchestrationProtocolVersion": 2}});
    server.host().config = config;
    let mut client = Client::light(address);
    listed(&mut client);
    assert_eq!(server.host().asked, [json!({})]);
    assert_eq!(client.state.threads.len(), 106);
    // It knows where a client was all the same.
    cut_while(&server, &mut client, |_| ());
    let asked = json!({"afterSequence": 100, "requestCompletionMarker": true});
    assert_eq!(server.host().asked[1], asked);
    assert_eq!(client.state.threads.len(), 106);
}

#[test]
fn a_client_that_comes_back_hears_what_changed_alone() {
    for light in [false, true] {
        let (server, address) = Server::of(threads(200));
        let mut client = if light {
            Client::light(address)
        } else {
            Client::of(address)
        };
        listed(&mut client);
        let (count, first) = (client.state.threads.len(), server.host().bytes);
        cut_while(&server, &mut client, |server| {
            let mut host = server.host();
            host.change("thread-000001", |thread| {
                thread["title"] = json!("Another title");
                true
            });
            host.change("thread-000002", |_| false);
        });
        let mut asked = json!({"afterSequence": 100, "requestCompletionMarker": true});
        if light {
            asked["omitIdleSubagents"] = json!(true);
            asked["omitOlderSettled"] = json!(true);
        }
        assert_eq!(server.host().asked[1], asked);
        let threads = &client.state.threads;
        assert_eq!(threads.len(), count - 1);
        assert_eq!(threads.get("thread-000001").unwrap().title, "Another title");
        assert!(threads.get("thread-000002").is_none());
        let second = server.host().bytes - first;
        assert!(second < first / 5, "{second} bytes after {first}");
        // What changed nothing in the list moves it forward too.
        cut_while(&server, &mut client, |server| server.host().sequence += 5);
        cut_while(&server, &mut client, |_| ());
        assert_eq!(server.host().asked[3]["afterSequence"], 107);
    }
}

/// The server lost the changes since: its answer is the whole list, which takes the place of the
/// one held.
#[test]
fn a_list_that_cannot_go_on_comes_whole() {
    let (server, address) = Server::of(threads(3));
    let mut client = Client::of(address);
    listed(&mut client);
    cut_while(&server, &mut client, |server| {
        let mut host = server.host();
        host.change("thread-000003", |_| false);
        host.pruned = host.sequence;
    });
    assert_eq!(server.host().asked[1]["afterSequence"], 100);
    assert_eq!(client.state.threads.len(), 6);
}

/// A sequence means something to the server that gave it alone, as it was then.
#[test]
fn the_list_of_another_server_or_version_is_asked_for_whole() {
    for (field, other) in [
        ("environmentId", json!("another")),
        ("serverVersion", json!("0.1.18")),
        ("databaseMigration", json!(8)),
    ] {
        let (server, address) = Server::of(threads(3));
        let mut client = Client::of(address);
        listed(&mut client);
        cut_while(&server, &mut client, |server| {
            let mut host = server.host();
            host.config["environment"][field] = other;
            // Told by no change.
            host.threads.truncate(2);
            host.sequence += 1;
        });
        assert_eq!(server.host().asked[1], json!({}), "{field}");
        assert_eq!(client.state.threads.len(), 2, "{field}");
    }
}

#[test]
fn a_list_held_for_too_long_is_asked_for_whole() {
    let (server, address) = Server::of(threads(3));
    let mut client = Client::of(address);
    listed(&mut client);
    client.state.list_earlier(Duration::from_secs(13 * 60 * 60));
    cut_while(&server, &mut client, |_| ());
    assert_eq!(server.host().asked[1], json!({}));
}

/// Its client left the server, and holds its list no more.
#[test]
fn a_server_left_is_asked_for_its_whole_list() {
    let (server, address) = Server::of(threads(3));
    let mut client = Client::of(address);
    listed(&mut client);
    client.link.forget_server();
    client.state = State::default();
    cut_while(&server, &mut client, |_| ());
    assert_eq!(server.host().asked[1], json!({}));
    assert_eq!(client.state.threads.len(), 7);
}

/// What an opening and a reconnection cost with the threads of a long-time user, of which 40 are
/// open: the bytes that come, and the time to a list that can be read, without that of the server.
/// A client that asks for every thread does what each one did before.
#[test]
#[ignore = "a timed measure: run it alone, in release"]
fn what_the_list_costs_with_2300_threads() {
    let threads: Vec<_> = (0..2_300).map(|n| thread(n, 40)).collect();
    let middle = |mut times: Vec<Duration>| {
        times.sort_unstable();
        times[times.len() / 2].as_secs_f64() * 1e3
    };
    for (what, light) in [("every thread", false), ("trimmed", true)] {
        let mut opened = Vec::new();
        let mut back = Vec::new();
        let mut bytes = [0; 2];
        let mut held = 0;
        for _ in 0..21 {
            let (server, address) = Server::of(threads.clone());
            let began = Instant::now();
            let mut client = if light {
                Client::light(address)
            } else {
                Client::of(address)
            };
            listed(&mut client);
            opened.push(began.elapsed().saturating_sub(server.host().took));
            bytes[0] = server.host().bytes;
            held = client.state.threads.len();

            // One thread moved while the connection was away.
            let cuts = client.cuts;
            server.host().cut();
            client.until("the cut", |client| client.cuts > cuts);
            let mut host = server.host();
            host.change("thread-000001", |thread| {
                thread["title"] = json!("Another title");
                true
            });
            let sequence = host.sequence;
            host.took = Duration::ZERO;
            drop(host);
            let began = Instant::now();
            client.until("the list again", |client| {
                client.state.list_sequence() == Some(sequence)
            });
            back.push(began.elapsed().saturating_sub(server.host().took));
            bytes[1] = server.host().bytes - bytes[0];
        }
        println!(
            "{what}: {held} threads; opening {} bytes, {:.1} ms; again {} bytes, {:.1} ms",
            bytes[0],
            middle(opened),
            bytes[1],
            middle(back)
        );
    }
}
