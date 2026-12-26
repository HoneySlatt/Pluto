//! The subscriptions of several threads, against a server that keeps what it was asked.

use super::*;
use std::net::TcpListener;

const SOON: Duration = Duration::from_secs(10);

/// A server on this computer that synchronizes, then says each frame it receives and sends each
/// one it is given.
pub(super) struct Server {
    pub connection: Connection,
    received: mpsc::Receiver<Value>,
    answers: mpsc::Sender<Value>,
}

impl Server {
    pub fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        let (received_in, received) = mpsc::channel();
        let (answers, answers_out) = mpsc::channel::<Value>();
        std::thread::spawn(move || {
            let (tcp, _) = listener.accept().expect("the client");
            let mut socket = tungstenite::accept(tcp).expect("a handshake");
            // Between two reads, what the test sends goes out.
            socket
                .get_ref()
                .set_read_timeout(Some(Duration::from_millis(5)))
                .expect("a timeout");
            loop {
                match socket.read() {
                    Ok(Message::Text(text)) => {
                        let frame: Value = serde_json::from_str(&text).expect("JSON");
                        if received_in.send(frame).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(error))
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => return,
                }
                while let Ok(answer) = answers_out.try_recv() {
                    if socket
                        .send(Message::Text(answer.to_string().into()))
                        .is_err()
                    {
                        return;
                    }
                }
            }
        });
        let connection = Connection::open(
            &format!("http://127.0.0.1:{port}"),
            Zeroizing::new(String::new()),
            Repaint::new(|_| {}),
        )
        .expect("a connection");
        let server = Self {
            connection,
            received,
            answers,
        };
        let config = server.request("subscribeServerConfig");
        server.chunk(
            &config,
            json!({"type":"snapshot",
                "config":{"environment":{"orchestrationProtocolVersion":2}}}),
        );
        server.request("subscribeServerLifecycle");
        assert!(matches!(server.event(), Event::Data(Route::Config, _)));
        server
    }

    /// The next request for `method`: its id and payload.
    pub fn request(&self, method: &str) -> Value {
        loop {
            let frame = self.received.recv_timeout(SOON).expect("a request");
            if frame["tag"] == method {
                return frame;
            }
        }
    }

    /// The frames about subscriptions received since the last call, up to a request sent last.
    fn asked(&self) -> Vec<Value> {
        self.connection.send(Action::Request {
            key: "end".into(),
            method: "end",
            payload: json!({}),
        });
        let mut asked = Vec::new();
        loop {
            let frame = self.received.recv_timeout(SOON).expect("a frame");
            if frame["tag"] == "end" {
                return asked;
            }
            if frame["_tag"] == "Interrupt" || frame["tag"] == "orchestration.subscribeThread" {
                asked.push(frame);
            }
        }
    }

    /// Sends `action`; the thread it subscribed to, with the request's id, and the ids of the
    /// requests it ended.
    fn after(&self, action: Action) -> (Vec<(String, String)>, Vec<String>) {
        self.connection.send(action);
        let (mut opened, mut ended) = (Vec::new(), Vec::new());
        let text = |value: &Value| value.as_str().expect("text").to_owned();
        for frame in self.asked() {
            if frame["_tag"] == "Interrupt" {
                ended.push(text(&frame["requestId"]));
            } else {
                opened.push((text(&frame["payload"]["threadId"]), text(&frame["id"])));
            }
        }
        (opened, ended)
    }

    fn chunk(&self, request: &Value, value: Value) {
        self.answer(json!({"_tag":"Chunk","requestId":request["id"],"values":[value]}));
    }

    pub fn answer(&self, frame: Value) {
        self.answers.send(frame).expect("the server");
    }

    pub fn event(&self) -> Event {
        self.connection.events.recv_timeout(SOON).expect("an event")
    }

    /// The next event of a thread's subscription.
    fn next_of_a_thread(&self) -> Event {
        loop {
            let event = self.event();
            match &event {
                Event::Data(Route::Thread(_), _) | Event::Failed(Route::Thread(_), _) => {
                    return event;
                }
                Event::Disconnected(message) => panic!("{message}"),
                _ => {}
            }
        }
    }
}

fn select(id: &str) -> Action {
    Action::Select(Some(id.into()))
}

/// The id of the request that subscribed to `thread` alone, and ended nothing.
#[track_caller]
fn opened(asked: &(Vec<(String, String)>, Vec<String>), thread: &str) -> String {
    let (opened, ended) = asked;
    assert_eq!(ended.len(), 0, "{asked:?}");
    assert_eq!(opened.len(), 1, "{asked:?}");
    assert_eq!(opened[0].0, thread);
    opened[0].1.clone()
}

const NOTHING: (Vec<(String, String)>, Vec<String>) = (Vec::new(), Vec::new());

#[test]
fn a_followed_thread_keeps_its_stream_while_the_selection_changes() {
    let server = Server::new();
    let a = opened(&server.after(select("a")), "a");
    let b = opened(&server.after(Action::Follow("b".into())), "b");
    // `a` was only selected: its stream ends. `b` is followed, and keeps its own.
    let (selected, ended) = server.after(select("c"));
    assert_eq!(ended, [a]);
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].0, "c");
    let c = selected[0].1.clone();
    // A followed thread is selected without a second stream, and left without losing it.
    assert_eq!(server.after(select("b")), (Vec::new(), vec![c]));
    assert_eq!(server.after(Action::Select(None)), NOTHING);
    // Nothing ends a stream but its last holder.
    assert_eq!(server.after(select("b")), NOTHING);
    assert_eq!(server.after(Action::Unfollow("b".into())), NOTHING);
    assert_eq!(server.after(Action::Select(None)), (Vec::new(), vec![b]));
    assert_eq!(server.after(Action::Unfollow("never".into())), NOTHING);
}

/// Asked to select the selected thread again, the client lost its content or saw it fail: the
/// stream starts over, from a snapshot.
#[test]
fn the_selected_thread_selected_again_starts_from_a_snapshot() {
    let server = Server::new();
    let a = opened(&server.after(select("a")), "a");
    let (again, ended) = server.after(select("a"));
    assert_eq!(ended, [a]);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].0, "a");
    // Followed too, it still has one stream.
    assert_eq!(server.after(Action::Follow("a".into())), NOTHING);
    let (last, ended) = server.after(select("a"));
    assert_eq!(ended, [again[0].1.clone()]);
    assert_eq!(last.len(), 1);
    // Once its stream failed, there is none to end.
    server.answer(json!({"_tag":"Exit","requestId":last[0].1,
        "exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"message":"Not yet."}}]}}));
    assert!(matches!(
        server.next_of_a_thread(),
        Event::Failed(Route::Thread(_), _)
    ));
    opened(&server.after(select("a")), "a");
}

#[test]
fn each_thread_receives_from_its_own_stream() {
    let server = Server::new();
    let a = opened(&server.after(select("a")), "a");
    let b = opened(&server.after(Action::Follow("b".into())), "b");
    for (request, thread, value) in [(&b, "b", 1), (&a, "a", 2), (&b, "b", 3)] {
        server.chunk(&json!({"id":request}), json!(value));
        match server.next_of_a_thread() {
            Event::Data(Route::Thread(id), received) => {
                assert_eq!((id.as_str(), received), (thread, json!(value)));
            }
            _ => panic!("{thread} received nothing"),
        }
    }
    // One fails: the other goes on, and following it again opens a new stream.
    server.answer(json!({"_tag":"Exit","requestId":b,
        "exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"message":"Not yet."}}]}}));
    match server.next_of_a_thread() {
        Event::Failed(Route::Thread(id), message) => {
            assert_eq!((id.as_str(), message.as_str()), ("b", "Not yet."));
        }
        _ => panic!("the failure was lost"),
    }
    let again = opened(&server.after(Action::Follow("b".into())), "b");
    assert_ne!(again, b);
    // What still comes on a stream that ended goes nowhere.
    assert_eq!(
        server.after(Action::Unfollow("b".into())),
        (Vec::new(), vec![again.clone()])
    );
    server.chunk(&json!({"id":again}), json!("late"));
    server.chunk(&json!({"id":a}), json!("a"));
    match server.next_of_a_thread() {
        Event::Data(Route::Thread(id), received) => {
            assert_eq!((id.as_str(), received), ("a", json!("a")));
        }
        _ => panic!("the selected thread's stream was lost"),
    }
}

/// The server works for as long as the stream is held, and what it brings wakes nobody.
#[test]
fn a_held_stream_ends_with_its_lease_and_brings_nothing() {
    let server = Server::new();
    let hold = |lease: u64| {
        server.connection.send(Action::Hold {
            key: "samples".into(),
            method: "sample",
            payload: json!({}),
            lease: Duration::from_millis(lease),
        });
    };
    let stop = || server.after(Action::StopStream("samples".into()));
    let ended = |request: &Value| (Vec::new(), vec![request["id"].as_str().unwrap().to_owned()]);
    // Only what the client asks for itself comes to it.
    let quiet = || {
        server.connection.send(Action::Request {
            key: "asked".into(),
            method: "ask",
            payload: json!({}),
        });
        let asked = server.request("ask");
        server.answer(json!({"_tag":"Exit","requestId":asked["id"],
            "exit":{"_tag":"Success","value":1}}));
        assert!(matches!(server.event(), Event::Data(Route::Rpc(key), _) if key == "asked"));
    };

    hold(60_000);
    let first = server.request("sample");
    for sample in 0..3 {
        server.chunk(&first, json!(sample));
    }
    quiet();
    // Held again, it is the same stream, which ends once.
    hold(60_000);
    assert_eq!(stop(), ended(&first));
    assert_eq!(stop(), NOTHING);

    // Each time counts from the last.
    let from = Instant::now();
    hold(1_500);
    let second = server.request("sample");
    std::thread::sleep(Duration::from_millis(1_000));
    hold(1_500);
    let end = server.received.recv_timeout(SOON).expect("its end");
    assert_eq!(end["_tag"], "Interrupt");
    assert_eq!(end["requestId"], second["id"]);
    assert!(
        from.elapsed() >= Duration::from_millis(2_500),
        "{:?}",
        from.elapsed()
    );

    // A server that has none is not asked again for as long as it is held, and it is no error.
    hold(60_000);
    let third = server.request("sample");
    server.answer(json!({"_tag":"Exit","requestId":third["id"],
        "exit":{"_tag":"Failure","cause":[{"_tag":"Die","defect":"Unknown request tag: sample"}]}}));
    quiet();
    hold(60_000);
    assert_eq!(stop(), NOTHING);
    hold(60_000);
    server.request("sample");
}
