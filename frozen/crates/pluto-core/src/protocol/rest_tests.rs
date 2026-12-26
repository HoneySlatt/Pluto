//! The connection's thread sleeps while nothing happens, and still wakes for what is due.

use super::*;
use std::net::TcpListener;

const SOON: Duration = Duration::from_secs(10);

/// How many times the thread of this process went to sleep by itself, as Linux counts them.
fn sleeps(thread: &str) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{thread}/status")).expect("the thread");
    let count = status
        .lines()
        .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"));
    count
        .and_then(|count| count.trim().parse().ok())
        .expect("a count")
}

/// What a server does once the socket is open.
#[derive(Clone, Copy, PartialEq)]
enum Answers {
    /// It sends its first snapshot, and answers pings.
    All,
    /// It sends its first snapshot, then nothing.
    First,
    Nothing,
}

/// The address of such a server. What it receives goes to `received`.
fn server(answers: Answers, received: mpsc::Sender<Value>) -> url::Url {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = listener.local_addr().expect("an address").port();
    std::thread::spawn(move || {
        let (tcp, _) = listener.accept().expect("the client");
        let mut socket = tungstenite::accept(tcp).expect("a handshake");
        while let Ok(message) = socket.read() {
            let Message::Text(text) = message else {
                continue;
            };
            let frame: Value = serde_json::from_str(&text).expect("JSON");
            let answer = match answers {
                Answers::All | Answers::First if frame["tag"] == "subscribeServerConfig" => {
                    json!({"_tag": "Chunk", "requestId": frame["id"], "values": [{"type": "snapshot",
                        "config": {"environment": {"orchestrationProtocolVersion": 2}}}]})
                }
                Answers::All if frame["_tag"] == "Ping" => json!({"_tag": "Pong"}),
                _ => Value::Null,
            };
            if !answer.is_null() {
                let _ = socket.send(Message::Text(answer.to_string().into()));
            }
            let _ = received.send(frame);
        }
    });
    socket_url(&format!("http://127.0.0.1:{port}")).expect("an address")
}

/// A connection's thread, run as `Connection::open` does, but for how long it waits.
struct Worker {
    actions: mpsc::Sender<Action>,
    events: mpsc::Receiver<Event>,
    /// What the server received.
    received: mpsc::Receiver<Value>,
    wake: Arc<Wake>,
    /// What `/proc` calls it.
    thread: String,
    running: std::thread::JoinHandle<Result<(), String>>,
}

impl Worker {
    fn start(answers: Answers, limits: Limits) -> Self {
        let (received_in, received) = mpsc::channel();
        let url = server(answers, received_in);
        let (actions, inbox) = mpsc::channel();
        let (outbox, events) = mpsc::channel();
        let wake = Arc::new(Wake::new().expect("eventfd"));
        let worker_wake = wake.clone();
        let (name, thread) = mpsc::channel();
        let running = std::thread::spawn(move || {
            let own = std::fs::read_link("/proc/thread-self").expect("this thread");
            name.send(own.to_string_lossy().into_owned())
                .expect("the test");
            let emit = |event| outbox.send(event).is_ok();
            run(
                url,
                Zeroizing::default(),
                Listing::default(),
                inbox,
                &worker_wake,
                limits,
                &emit,
            )
        });
        let thread = thread.recv_timeout(SOON).expect("the thread");
        Self {
            actions,
            events,
            received,
            wake,
            thread,
            running,
        }
    }

    /// Waits until the server received `tag`.
    fn sent(&self, tag: &str) {
        let is = |frame: &Value| frame["tag"] == tag || frame["_tag"] == tag;
        while !is(&self.received.recv_timeout(SOON).expect(tag)) {}
    }

    fn send(&self, action: Action) {
        self.actions.send(action).expect("the worker");
        self.wake.notify();
    }

    /// Why the thread ended, before `within`.
    fn end(self, within: Duration) -> String {
        let until = Instant::now() + within;
        while !self.running.is_finished() {
            assert!(Instant::now() < until, "it sleeps past its deadline");
            std::thread::sleep(Duration::from_millis(5));
        }
        let ended = self.running.join().expect("the thread");
        ended.expect_err("the connection is lost")
    }
}

/// The interface's thread is woken by nothing either: no event comes.
#[test]
fn a_connection_at_rest_does_not_wake() {
    let worker = Worker::start(Answers::All, LIMITS);
    let event = worker.events.recv_timeout(SOON).expect("an event");
    assert!(matches!(event, Event::Data(Route::Config, _)));
    worker.sent("subscribeServerLifecycle");
    // Its last answer read, it sleeps.
    std::thread::sleep(Duration::from_millis(300));
    let before = sleeps(&worker.thread);
    std::thread::sleep(Duration::from_millis(1600));
    assert_eq!(sleeps(&worker.thread) - before, 0, "wake-ups in 1.6 s");
    assert!(worker.events.try_recv().is_err());

    // What the client sends goes out at once all the same.
    let asked = Instant::now();
    worker.send(Action::Request {
        key: "asked".into(),
        method: "ask",
        payload: json!({}),
    });
    worker.sent("ask");
    assert!(asked.elapsed() < Duration::from_secs(1));
    // The program closes: the thread ends without waiting for a deadline.
    drop(worker.actions);
    worker.wake.notify();
    assert_eq!(worker.running.join().expect("the thread"), Ok(()));
    assert!(asked.elapsed() < Duration::from_secs(2));
}

/// Longer than any of these tests: what ends one of them is the limit it shortens.
const FAR: Limits = Limits {
    silence: Duration::from_secs(60),
    probe: Duration::from_secs(60),
    heartbeat: Duration::from_secs(60),
    handshake: Duration::from_secs(60),
};
const SHORT: Duration = Duration::from_millis(300);
/// Enough for `SHORT` on a loaded machine.
const PATIENCE: Duration = Duration::from_millis(1500);

#[test]
fn a_server_that_sends_no_snapshot_is_left_in_time() {
    let start = Instant::now();
    let limits = Limits {
        handshake: SHORT,
        ..FAR
    };
    let worker = Worker::start(Answers::Nothing, limits);
    worker.sent("subscribeServerConfig");
    let why = worker.end(PATIENCE);
    assert_eq!(why, "The server did not complete the handshake");
    assert!(start.elapsed() >= SHORT);
}

#[test]
fn a_server_that_falls_silent_is_left_in_time() {
    let start = Instant::now();
    let limits = Limits {
        silence: SHORT,
        ..FAR
    };
    let worker = Worker::start(Answers::First, limits);
    worker.sent("subscribeServerLifecycle");
    assert_eq!(worker.end(PATIENCE), "The server stopped answering");
    assert!(start.elapsed() >= SHORT);
}

#[test]
fn a_probe_without_an_answer_ends_the_connection_in_time() {
    let limits = Limits {
        probe: SHORT,
        ..FAR
    };
    let worker = Worker::start(Answers::First, limits);
    worker.sent("subscribeServerLifecycle");
    // Its last answer read, it sleeps.
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    worker.send(Action::Ping);
    worker.sent("Ping");
    assert_eq!(worker.end(PATIENCE), "The server stopped answering");
    assert!(start.elapsed() >= SHORT);
}

/// The thread sleeps until these: one forgotten here would be noticed at the next ping only.
#[test]
fn each_request_wakes_the_thread_when_it_is_slow_then_late() {
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let request = |method| SlowRequest {
        method,
        started: std::time::SystemTime::now(),
        threshold: slow_threshold(method).expect("watched"),
    };
    let route = || Route::Rpc("key".into());
    let pending = Pending::from([
        (1, (Route::Command("command".into()), Some(start))),
        (2, (route(), Some(after(1)))),
        (3, (route(), Some(after(2)))),
        // A subscription waits for nothing.
        (4, (Route::Shell, None)),
        (5, (route(), Some(after(3)))),
    ]);
    let watched = BTreeMap::from([
        (2, request("server.getSettings")),
        (3, request("server.updateServer")),
    ]);
    let writes = BTreeSet::from([5]);
    let mut due: Vec<Instant> = request_deadlines(&pending, &watched, &writes).collect();
    due.sort();
    assert_eq!(due, [16, 30, 76, 122, 182, 303].map(after));

    // At each of these times something is done, and nothing just before.
    let told = |now| {
        (
            slow(&pending, &watched, now).len(),
            late(&pending, &watched, &writes, now).len(),
        )
    };
    let moment = Duration::from_nanos(1);
    let mut before = (0, 0);
    for due in due {
        assert_eq!(told(due), before, "{:?}", due - start);
        let then = told(due + moment);
        assert_ne!(then, before, "{:?}", due - start);
        before = then;
    }
}
