use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, SyncSender};

use serde_json::json;

use super::retries::{BASE, STABLE};
use super::*;
use crate::protocol::Route;

const WIFI: Option<i64> = Some(100);
const KEY: &str = "KEYa7Q2Xb9";
const HOME: &str = "http://127.0.0.1:1";

fn quiet() -> Repaint {
    Repaint::new(|_| {})
}

/// A link to `HOME`, on a machine that has a network.
fn link() -> ServerLink {
    let mut link = ServerLink::new(WIFI);
    link.aim(HOME.into(), Some(Zeroizing::new(KEY.into())));
    link
}

/// Gives `link` a connection that the test holds.
fn hold(link: &mut ServerLink) -> (Receiver<Action>, SyncSender<Event>) {
    let (connection, actions, events) = Connection::fake(quiet());
    link.hold(connection);
    (actions, events)
}

fn snapshot(environment: &str) -> Value {
    json!({"type": "snapshot", "config": {"environment": {"environmentId": environment}}})
}

const HOME_AGAIN: Synced = Synced {
    back: true,
    another_server: false,
};

fn drops(link: &mut ServerLink) {
    link.ended("The server closed the connection".into());
}

fn refuses(link: &mut ServerLink) {
    link.ended("Server refused the connection (HTTP 401). Check authentication.".into());
}

fn left(link: &ServerLink) -> Duration {
    let at = link.next_try().expect("a try is planned");
    at.saturating_duration_since(Instant::now())
}

#[test]
fn commands_wait_for_the_first_snapshot() {
    let mut link = link();
    assert_eq!(link.config(&snapshot("e")), None, "no connection said it");
    let (actions, _events) = hold(&mut link);
    assert!(!link.send(Action::Select(None)));
    // A probe needs no snapshot.
    link.ping();
    assert!(matches!(actions.try_recv(), Ok(Action::Ping)));
    assert_eq!(link.config(&json!({"type": "settingsUpdated"})), None);
    assert!(!link.synced());
    let first = Synced {
        back: false,
        another_server: false,
    };
    assert_eq!(link.config(&snapshot("e")), Some(first));
    assert_eq!(link.config(&snapshot("e")), None, "told once");
    assert!(link.synced() && link.send(Action::Select(None)));
    assert!(matches!(actions.try_recv(), Ok(Action::Select(None))));
    drops(&mut link);
    assert!(!link.synced() && !link.send(Action::Select(None)));
}

#[test]
fn a_lost_server_is_tried_again_for_as_long_as_it_takes() {
    let mut link = link();
    hold(&mut link);
    link.config(&snapshot("e"));
    drops(&mut link);
    let since = link.lost().expect("lost").since;
    let mut waits = Vec::new();
    for _ in 0..12 {
        assert!(link.waits());
        let wait = link.take_wait().expect("another try is planned");
        // Told once, while the plan stays for a client that looks at the time itself.
        assert_eq!(link.take_wait(), None);
        assert!(left(&link) <= wait);
        waits.push(wait);
        hold(&mut link);
        assert!(!link.waits() && link.next_try().is_none(), "on its way");
        drops(&mut link);
    }
    assert!(waits[0] >= BASE, "it lasted no time: {waits:?}");
    assert!(waits[11] >= Duration::from_secs(150), "{waits:?}");
    assert_eq!(link.lost().expect("lost").since, since);
    hold(&mut link);
    assert_eq!(link.config(&snapshot("e")), Some(HOME_AGAIN));
    assert!(link.lost().is_none() && link.next_try().is_none());
}

/// It would be tried several times a second otherwise.
#[test]
fn a_server_that_drops_at_once_is_tried_less_and_less() {
    let mut link = link();
    for failures in 1..12_u32 {
        hold(&mut link);
        assert!(link.config(&snapshot("e")).is_some());
        drops(&mut link);
        let least = Duration::from_secs(1 << (failures - 1).min(7));
        let wait = link.take_wait().expect("another try is planned");
        assert!(wait >= least, "{failures}: {wait:?}");
    }
}

#[test]
fn a_long_session_starts_the_delays_over_and_a_short_one_does_not() {
    for (lasted, longest) in [
        (STABLE, Duration::from_millis(250)),
        (STABLE - BASE, Duration::from_secs(300)),
    ] {
        let mut link = link();
        hold(&mut link);
        link.config(&snapshot("e"));
        // As after a long absence.
        link.retries.failures = 20;
        link.retries.since = Instant::now().checked_sub(lasted);
        drops(&mut link);
        let wait = link.take_wait().expect("another try is planned");
        assert!(
            (longest / 2..=longest).contains(&wait),
            "{lasted:?}: {wait:?}"
        );
    }
}

/// The time a connection lasted is its own: the next one, which never synchronized, did not last.
#[test]
fn a_connection_replaced_leaves_no_time_to_the_next() {
    let mut link = link();
    hold(&mut link);
    link.config(&snapshot("e"));
    link.retries.since = Instant::now().checked_sub(STABLE);
    hold(&mut link);
    drops(&mut link);
    assert!(link.take_wait().expect("another try is planned") >= BASE);
}

#[test]
fn a_refused_key_is_tried_once_at_each_return_and_never_by_itself() {
    let mut link = link();
    hold(&mut link);
    refuses(&mut link);
    let refused = |link: &ServerLink| link.lost().is_some_and(|lost| lost.refused);
    // The client or its owner comes back, then the network does.
    let back: [fn(&mut ServerLink); 2] = [ServerLink::hurry, |link| {
        assert!(link.set_network(None) && link.next_try().is_none());
        assert!(link.set_network(WIFI));
    }];
    for back in back.into_iter().cycle().take(6) {
        assert!(refused(&link) && link.waits());
        assert!(link.next_try().is_none() && link.take_wait().is_none());
        // Nor does a machine that wakes up, which has no try to hurry.
        assert!(!link.slept());
        back(&mut link);
        assert_eq!(left(&link), Duration::ZERO);
        hold(&mut link);
        // One is on its way: whoever comes back meanwhile starts no other.
        back(&mut link);
        assert!(link.next_try().is_none() && !link.waits());
        refuses(&mut link);
    }
    // Another failure is no refusal any more.
    hold(&mut link);
    drops(&mut link);
    assert!(!refused(&link) && link.next_try().is_some());
}

/// The wait is by a clock that stops while the machine sleeps.
#[test]
fn a_machine_that_slept_is_told_from_one_that_waited() {
    let mut link = link();
    assert!(!link.slept(), "nothing waits");
    drops(&mut link);
    assert!(!link.slept());
    // A clock put right by a little is no sleep.
    link.sleep_through(Duration::from_secs(2));
    assert!(!link.slept());
    link.sleep_through(Duration::from_secs(60));
    assert!(link.slept());
    link.hurry();
    assert!(!link.slept() && left(&link) == Duration::ZERO);
    // Nor is a clock set back.
    link.retries.planned.as_mut().expect("a try").since.1 += Duration::from_secs(3600);
    assert!(!link.slept());
}

#[test]
fn nothing_is_tried_without_a_network_and_its_return_tries_at_once() {
    let mut link = link();
    hold(&mut link);
    link.config(&snapshot("e"));
    assert!(!link.set_network(WIFI), "the same is no news");
    // The network goes first: the socket may outlive a short loss.
    assert!(link.set_network(None));
    assert!(link.synced() && !link.has_network());
    for _ in 0..12 {
        drops(&mut link);
        assert!(link.next_try().is_none());
    }
    assert!(link.waits());
    assert!(link.set_network(WIFI));
    assert_eq!(left(&link), Duration::ZERO);
    hold(&mut link);
    drops(&mut link);
    assert!(left(&link) <= BASE * 2, "the delays start over");
    // Lost while a try waits: the wait ends with it.
    assert!(link.set_network(None));
    assert!(link.next_try().is_none());
}

#[test]
fn another_server_at_the_same_address_is_told() {
    let mut link = link();
    let answers = |link: &mut ServerLink, item: Value| {
        hold(link);
        let synced = link.config(&item).expect("synchronized");
        drops(link);
        synced.another_server
    };
    assert!(!answers(&mut link, snapshot("e")));
    assert!(!answers(&mut link, snapshot("e")));
    assert!(answers(&mut link, snapshot("f")));
    assert_eq!(link.environment(), Some("f"));
    // Without an id there is nothing to compare, nor to forget.
    for id in [Value::Null, json!(""), json!(4), json!({"id": "f"})] {
        let mut item = snapshot("");
        item["config"]["environment"]["environmentId"] = id;
        assert!(!answers(&mut link, item));
        assert!(!answers(&mut link, json!({"type": "snapshot"})));
        assert_eq!(link.environment(), Some("f"));
    }
    // Left and come back to, it is still the same address.
    link.aim(format!(" {HOME} "), Some(Zeroizing::default()));
    assert!(answers(&mut link, snapshot("e")));
    // Another address may well be of another server.
    link.aim("http://127.0.0.1:2".into(), Some(Zeroizing::default()));
    assert_eq!(link.environment(), None);
    assert!(!answers(&mut link, snapshot("g")));
}

#[test]
fn a_late_event_of_the_connection_before_is_not_heard() {
    let mut link = link();
    let (_, before) = hold(&mut link);
    let first = link.generation();
    let config = |environment| Event::Data(Route::Config, snapshot(environment));
    before.send(config("old")).expect("held");
    let (_, now) = hold(&mut link);
    assert!(link.generation() > first);
    assert!(before.send(config("late")).is_err());
    assert!(link.events().is_empty());
    now.send(config("new")).expect("held");
    let heard = link.events();
    assert!(matches!(heard.as_slice(),
        [Event::Data(Route::Config, item)] if *item == snapshot("new")));
    // Nor once the link is closed.
    link.close();
    assert!(now.send(config("late")).is_err());
    assert!(link.events().is_empty());
}

#[test]
fn a_change_of_address_ends_the_try_that_waits() {
    let mut link = link();
    for _ in 0..12 {
        drops(&mut link);
    }
    assert!(left(&link) > Duration::from_secs(100));
    let before = link.generation();
    link.aim("nowhere".into(), Some(Zeroizing::default()));
    assert!(link.next_try().is_none() && link.lost().is_none() && !link.waits());
    assert!(link.generation() > before);
    // The next failures are the new address's own.
    let error = link.open(quiet()).expect_err("no address");
    link.ended(error);
    assert!(left(&link) <= BASE * 2);
    // While the client asks the server for a key, nothing goes to it.
    link.aim(HOME.into(), None);
    assert!(link.open(quiet()).is_err() && link.connection().is_none());
    // Asked for with nothing lost, there is nothing to try.
    link.close();
    link.hurry();
    assert!(link.next_try().is_none());
}

/// The window closes during a try: it does not wait for the server, and the try ends too.
#[test]
fn a_link_dropped_during_a_try_waits_for_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    let mut link = ServerLink::new(WIFI);
    link.aim(address, Some(Zeroizing::new(KEY.into())));
    link.open(quiet()).expect("a try");
    let (mut socket, _) = listener.accept().expect("the client");
    let start = Instant::now();
    drop(link);
    assert!(start.elapsed() < Duration::from_secs(1));
    // The server took the connection and never answered: the client hangs up by itself.
    let patience = Some(Duration::from_secs(20));
    socket.set_read_timeout(patience).expect("a timeout");
    let mut asked = Vec::new();
    socket.read_to_end(&mut asked).expect("the end");
    assert!(asked.starts_with(b"GET /ws"));
}

#[test]
fn the_key_is_in_no_text() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("the client");
        let mut request = [0; 4096];
        let size = stream.read(&mut request).expect("a request");
        let sent = String::from_utf8_lossy(&request[..size]).contains(KEY);
        let status = if sent {
            "401 Unauthorized"
        } else {
            "500 No key"
        };
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        stream.write_all(answer.as_bytes()).expect("an answer");
    });
    let mut link = ServerLink::new(WIFI);
    link.aim(address, Some(Zeroizing::new(KEY.into())));
    link.open(quiet()).expect("a try");
    let events = &link.connection().expect("a try").events;
    let Ok(Event::Disconnected(error)) = events.recv_timeout(Duration::from_secs(10)) else {
        panic!("the server refused the key");
    };
    link.ended(error);
    let lost = link.lost().expect("lost");
    assert!(lost.refused, "{}", lost.error);
    assert!(!lost.error.contains(KEY));
    let told = format!("{link:?} {link:#?}");
    assert!(told.contains("127.0.0.1") && !told.contains(KEY), "{told}");
}
