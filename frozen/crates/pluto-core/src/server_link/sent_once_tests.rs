//! What starts or feeds a turn is done once, whenever the connection is cut: against a server on
//! this computer that keeps its receipts as T3's does, and against a connection held by the test.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener};
use std::sync::mpsc::{Receiver, SyncSender, channel};
use std::sync::{Arc, Mutex};

use serde_json::json;
use tungstenite::Message;

use super::deliveries::MOST;
use super::*;
use crate::commands::{launch_input, message_dispatch};
use crate::model::command;
use crate::protocol::{NO_RECEIPT, STOPPED};

const WIFI: Option<i64> = Some(100);
const SOON: Duration = Duration::from_secs(10);

/// What the server keeps on its disk.
#[derive(Default)]
struct Kept {
    receipts: HashMap<String, Value>,
    /// The ids of the messages it took, in order.
    messages: Vec<String>,
    /// The commands that came, those already done included.
    came: usize,
}

/// Where the server is cut, the first time a message comes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    BeforeTheWrite,
    AfterTheWrite,
    BeforeTheReceipt,
    /// Done and written on its disk, then the server starts again.
    ByItsRestart,
}

impl Kept {
    /// Does `command` once (`Orchestrator.ts`): its receipt.
    fn takes(&mut self, command: &Value) -> Value {
        self.came += 1;
        let text = |value: &Value| value.as_str().expect("an id").to_owned();
        let messages = &mut self.messages;
        let receipt = self.receipts.entry(text(&command["commandId"]));
        let done = receipt.or_insert_with(|| {
            let first = &command["initialMessage"]["messageId"];
            let id = first.as_str().or(command["messageId"].as_str());
            messages.push(id.expect("a message").to_owned());
            json!({"sequence": messages.len()})
        });
        done.clone()
    }
}

/// Serves one connection until its client leaves, or it is cut.
fn serve(listener: &TcpListener, kept: &Mutex<Kept>, cut: Option<Cut>) {
    let (tcp, _) = listener.accept().expect("the client");
    let mut socket = tungstenite::accept(tcp).expect("a handshake");
    loop {
        let text = match socket.read() {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(_) => return,
        };
        let frame: Value = serde_json::from_str(&text).expect("JSON");
        let chunk =
            |value: Value| json!({"_tag": "Chunk", "requestId": frame["id"], "values": [value]});
        let answer = match frame["tag"].as_str() {
            Some("subscribeServerConfig") => chunk(json!({"type": "snapshot", "config": {
                "environment": {"environmentId": "home", "orchestrationProtocolVersion": 2}}})),
            Some("orchestration.subscribeShell") => chunk(json!({"kind": "snapshot",
                "snapshot": {"snapshotSequence": 1, "projects": [], "threads": []}})),
            Some("orchestration.dispatchCommand" | "orchestration.launchThread") => {
                if cut == Some(Cut::AfterTheWrite) {
                    return;
                }
                let receipt = kept.lock().expect("kept").takes(&frame["payload"]);
                if cut.is_some() {
                    return;
                }
                json!({"_tag": "Exit", "requestId": frame["id"],
                    "exit": {"_tag": "Success", "value": receipt}})
            }
            _ => continue,
        };
        let sent = socket.send(Message::Text(answer.to_string().into()));
        if sent.is_err()
            || cut == Some(Cut::BeforeTheWrite) && answer["values"][0]["kind"] != Value::Null
        {
            return;
        }
    }
}

/// A server cut once at `cut`: its address, and what it keeps.
fn server(cut: Cut) -> (SocketAddr, Arc<Mutex<Kept>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address");
    let kept = Arc::<Mutex<Kept>>::default();
    let disk = kept.clone();
    std::thread::spawn(move || {
        serve(&listener, &disk, Some(cut));
        let listener = if cut == Cut::ByItsRestart {
            drop(listener);
            std::thread::sleep(Duration::from_millis(300));
            TcpListener::bind(address).expect("its port again")
        } else {
            listener
        };
        loop {
            serve(&listener, &disk, None);
        }
    });
    (address, kept)
}

/// A client, as the desktop and the phone are: it reads what the link says, and opens it again.
pub(super) struct Client {
    pub link: ServerLink,
    pub state: State,
    woken: Receiver<()>,
    repaint: Repaint,
    /// The answers to what it sent.
    told: Vec<Event>,
    pub cuts: usize,
}

impl Client {
    pub fn of(address: SocketAddr) -> Self {
        Self::with(ServerLink::new(WIFI), address)
    }

    /// One that does without the threads that are over, as the phone.
    pub fn light(address: SocketAddr) -> Self {
        let mut link = ServerLink::new(WIFI);
        link.trim_list();
        Self::with(link, address)
    }

    fn with(mut link: ServerLink, address: SocketAddr) -> Self {
        let (wake, woken) = channel();
        let repaint = Repaint::new(move |_| {
            let _ = wake.send(());
        });
        link.aim(
            format!("http://{address}"),
            Some(Zeroizing::new(String::new())),
        );
        link.open(repaint.clone()).expect("a try");
        Self {
            link,
            state: State::default(),
            woken,
            repaint,
            told: Vec::new(),
            cuts: 0,
        }
    }

    pub fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + SOON;
        while !done(self) {
            assert!(Instant::now() < deadline, "{what}");
            if self.link.waits() {
                std::thread::sleep(Duration::from_millis(20));
                self.link.open(self.repaint.clone()).expect("a try");
            }
            let _ = self.woken.recv_timeout(Duration::from_millis(100));
            for event in self.link.events() {
                match event {
                    Event::Data(Route::Config, item) => {
                        self.state.config_event(&item);
                        self.link.config(&item);
                    }
                    Event::Data(Route::Shell, item) => self.state.shell(&item).expect("a list"),
                    Event::Disconnected(error) => {
                        self.cuts += 1;
                        self.link.ended(error);
                    }
                    event => self.told.push(event),
                }
            }
            self.told.extend(self.link.deliver(&self.state));
        }
    }
}

#[test]
fn a_message_cut_at_any_step_is_on_the_server_once() {
    for cut in [
        Cut::BeforeTheWrite,
        Cut::AfterTheWrite,
        Cut::BeforeTheReceipt,
        Cut::ByItsRestart,
    ] {
        for launch in [false, true] {
            let (address, kept) = server(cut);
            let mut client = Client::of(address);
            client.until("synchronized", |client| client.link.synced());
            let (action, route, id) = if launch {
                let input = launch_input("t", "p", "hi", "hi", &json!({}), "full-access", "");
                let id = input["initialMessage"]["messageId"].clone();
                let (key, method) = ("launch:t".to_owned(), "orchestration.launchThread");
                let action = Action::Request {
                    key: key.clone(),
                    method,
                    payload: input,
                };
                (action, Route::Rpc(key), id)
            } else {
                let sent = message_dispatch("t", "hi", &json!({}), "auto");
                let route = command_of(&sent);
                let id = sent["messageId"].clone();
                (Action::Dispatch(sent), route, id)
            };
            assert!(client.link.send(action));
            assert_eq!(client.link.sending(&route), Some(Sending::OnItsWay));
            client.until("a receipt", |client| !client.told.is_empty());
            let [Event::Data(told, _)] = client.told.as_slice() else {
                panic!("one receipt: {cut:?}");
            };
            assert_eq!(*told, route);
            assert_eq!(client.link.sending(&route), None);
            assert!(client.cuts > 0, "{cut:?}");
            // It came once or twice, and is there once.
            let kept = kept.lock().expect("kept");
            assert_eq!(kept.messages, [id.as_str().expect("an id")], "{cut:?}");
            let came = match cut {
                Cut::BeforeTheWrite | Cut::AfterTheWrite => 1,
                Cut::BeforeTheReceipt | Cut::ByItsRestart => 2,
            };
            assert_eq!(kept.came, came, "{cut:?}");
        }
    }
}

fn command_of(sent: &Value) -> Route {
    Route::Command(sent["commandId"].as_str().expect("an id").into())
}

/// A link to a server that the test holds.
struct Held {
    link: ServerLink,
    state: State,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Held {
    fn new() -> Self {
        let mut link = ServerLink::new(WIFI);
        link.aim("nowhere".into(), Some(Zeroizing::new(String::new())));
        let (connection, actions, events) = Connection::fake(Repaint::new(|_| {}));
        link.hold(connection);
        link.config(&json!({"type": "snapshot"}));
        Self {
            link,
            state: State::default(),
            actions,
            events,
        }
    }

    /// Another connection in place of the one there was, which says its configuration only.
    fn again(&mut self) {
        let (connection, actions, events) = Connection::fake(Repaint::new(|_| {}));
        self.link.ended("cut".into());
        self.link.hold(connection);
        (self.actions, self.events) = (actions, events);
        self.link.config(&json!({"type": "snapshot"}));
        assert!(self.link.deliver(&self.state).is_empty());
    }

    /// The list, where each of `asking` is a thread and the request that waits in it.
    fn lists(&mut self, asking: &[(&str, &str)]) -> Vec<Event> {
        let at = "2026-12-26T10:00:00.000Z";
        let threads: Vec<Value> = asking
            .iter()
            .map(|(thread, request)| {
                json!({"id": thread, "projectId": "p", "title": "t", "createdAt": at,
                    "updatedAt": at, "status": "waiting", "pendingRuntimeRequest":
                    {"id": request, "kind": "command", "createdAt": at}})
            })
            .collect();
        self.says(Event::Data(
            Route::Shell,
            json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "projects": [],
                "threads": threads}}),
        ))
    }

    /// What the client hears of `event`.
    fn says(&mut self, event: Event) -> Vec<Event> {
        self.answers(event, |_| ())
    }

    /// The same, for a client that does `act` as it hears it.
    fn answers(&mut self, event: Event, act: impl FnOnce(&mut Self)) -> Vec<Event> {
        self.events.send(event).expect("held");
        let mut heard = self.link.events();
        act(self);
        for event in &heard {
            if let Event::Data(Route::Shell, item) = event {
                self.state.shell(item).expect("a list");
            }
        }
        heard.retain(|event| !matches!(event, Event::Data(Route::Shell, _)));
        heard.extend(self.link.deliver(&self.state));
        heard
    }

    fn sends(&mut self, command: Value) -> Value {
        assert!(self.link.send(Action::Dispatch(command.clone())));
        command
    }

    /// Sends what a message goes after.
    fn steps(&mut self, command: &Value) {
        assert!(self.link.send_kept(Action::Dispatch(command.clone())));
    }

    /// The server took `step`, and its client sends the rest of the message.
    fn goes_on(&mut self, step: &Value, act: impl FnOnce(&mut Self)) {
        assert_eq!(self.answers(receipt(step), act).len(), 1);
    }

    fn left(&self) -> Vec<Action> {
        self.actions.try_iter().collect()
    }

    fn sent(&self) -> Vec<Value> {
        let actions = self.left().into_iter();
        actions
            .map(|action| match action {
                Action::Dispatch(command) => command,
                _ => panic!("another action"),
            })
            .collect()
    }
}

fn receipt(sent: &Value) -> Event {
    Event::Data(command_of(sent), json!({}))
}

fn late(sent: &Value) -> Event {
    Event::Failed(command_of(sent), NO_RECEIPT.into())
}

/// The images of the message `id` of `thread`, on their way.
fn images(thread: &str, id: &str) -> Action {
    Action::Request {
        key: format!("persist:{id}"),
        method: "assets.persistChatAttachments",
        payload: json!({"threadId": thread, "messageId": id, "attachments": []}),
    }
}

fn message(thread: &str) -> Value {
    message_dispatch(thread, "hi", &json!({}), "auto")
}

fn answer(thread: &str, request: &str) -> Value {
    let mut answer = command("runtime-request.respond", thread);
    answer["requestId"] = json!(request);
    answer
}

#[test]
fn what_follows_an_answer_waits_behind_it_and_other_threads_do_not() {
    let mut held = Held::new();
    let first = held.sends(answer("t", "r"));
    let after = held.sends(message("t"));
    let other = held.sends(message("u"));
    held.sends(command("thread.pin", "t"));
    assert_eq!(held.sent().len(), 4, "each leaves at once");
    held.again();
    assert_eq!(held.sent(), [other], "a pin is not kept");
    // What is written meanwhile does not pass either.
    let last = held.sends(message("t"));
    assert!(held.sent().is_empty());
    assert!(held.lists(&[("t", "r")]).is_empty());
    assert_eq!(held.sent(), [first, after, last]);
}

#[test]
fn an_answer_whose_request_ended_is_given_up() {
    let mut held = Held::new();
    let ended = held.sends(answer("t", "r"));
    let mut dismissed = command("thread.user-input.dismiss", "u");
    dismissed["requestId"] = json!("q");
    let dismissed = held.sends(dismissed);
    let after = held.sends(message("t"));
    held.sent();
    held.again();
    let told = held.lists(&[("u", "q")]);
    let [Event::Failed(route, why)] = told.as_slice() else {
        panic!("one is given up");
    };
    assert_eq!((route, why.as_str()), (&command_of(&ended), REQUEST_ENDED));
    assert_eq!(held.sent(), [dismissed.clone(), after]);
    // Late on a connection that goes on, the list there is says it.
    assert!(held.says(late(&dismissed)).is_empty());
    assert_eq!(held.sent(), std::slice::from_ref(&dismissed));
    held.lists(&[]);
    assert_eq!(held.says(late(&dismissed)).len(), 1);
    assert!(held.sent().is_empty());
}

/// The list names one of the requests of a thread, the newest approval: the others wait too.
#[test]
fn an_answer_goes_again_while_its_thread_asks_anything() {
    let mut held = Held::new();
    let answers = ["older", "newest"].map(|request| held.sends(answer("t", request)));
    held.sent();
    held.again();
    assert!(held.lists(&[("t", "newest")]).is_empty());
    assert_eq!(held.sent(), answers);
}

#[test]
fn a_message_never_passes_the_one_before_it() {
    let mut held = Held::new();
    let first = held.sends(message("t"));
    for _ in 0..3 {
        held.says(late(&first));
    }
    assert_eq!(held.sent().len(), 3);
    assert_eq!(held.link.sending(&command_of(&first)), Some(Sending::Waits));
    let [second, other] = ["t", "u"].map(|thread| held.sends(message(thread)));
    assert_eq!(held.sent(), std::slice::from_ref(&other));
    let sending = [&second, &other].map(|sent| held.link.sending(&command_of(sent)));
    assert_eq!(sending, [Some(Sending::Waits), Some(Sending::OnItsWay)]);
    held.says(receipt(&first));
    assert_eq!(held.sent(), std::slice::from_ref(&second));
    // Taken back, it holds nothing any more.
    for _ in 0..3 {
        held.says(late(&second));
    }
    held.sent();
    let third = held.sends(message("t"));
    assert!(held.sent().is_empty());
    assert!(held.link.take_back(&command_of(&second)));
    assert!(held.link.deliver(&held.state).is_empty());
    assert_eq!(held.sent(), [third]);
}

/// A message goes a step at a time, each once its client has the answer to the last: what its
/// thread sent meanwhile is behind them all.
#[test]
fn what_follows_a_message_waits_for_its_last_step() {
    let mut held = Held::new();
    let fork = json!({"type": "thread.fork", "commandId": "fork", "sourceThreadId": "k",
        "targetThreadId": "t"});
    let access = command("thread.runtime-mode.set", "t");
    held.steps(&fork);
    held.sent();
    held.again();
    assert_eq!(held.sent(), std::slice::from_ref(&fork));
    let next = held.sends(message("t"));
    assert!(held.sent().is_empty());
    held.goes_on(&fork, |held| held.steps(&access));
    assert_eq!(held.sent(), std::slice::from_ref(&access));
    let said = message("t");
    held.goes_on(&access, |held| {
        held.sends(said.clone());
    });
    assert_eq!(held.sent(), [said.clone(), next.clone()]);
    // Cut again, both are in the same order.
    held.again();
    assert_eq!(held.sent(), [said, next]);
}

/// So for the images of a message, which are no command.
#[test]
fn what_follows_a_message_waits_for_its_images() {
    let mut held = Held::new();
    held.link.send(images("t", "m"));
    let next = held.sends(message("t"));
    held.again();
    let [Action::Request { .. }] = held.left().as_slice() else {
        panic!("the images alone");
    };
    let said = message("t");
    let stored = Event::Data(Route::Rpc("persist:m".into()), json!({"attachments": []}));
    held.answers(stored, |held| {
        held.sends(said.clone());
    });
    assert_eq!(held.sent(), [said, next]);
}

/// The server would store the images twice, or make two folders for one new thread: a try that is
/// slow is left to it, for as long as the connection holds.
#[test]
fn what_the_server_would_do_twice_goes_again_after_a_cut_alone() {
    let launch = Action::Request {
        key: "launch:t".into(),
        method: "orchestration.launchThread",
        payload: json!({"commandId": "c", "threadId": "t"}),
    };
    let mut with_a_file = message("t");
    with_a_file["attachments"] = json!([{"type": "file", "id": "pending-1"}]);
    let route = command_of(&with_a_file);
    for (action, route) in [
        (images("t", "m"), Route::Rpc("persist:m".into())),
        (launch, Route::Rpc("launch:t".into())),
        (Action::Dispatch(with_a_file), route),
    ] {
        let mut held = Held::new();
        assert!(held.link.send(action));
        assert_eq!(held.left().len(), 1);
        assert!(
            held.says(Event::Failed(route.clone(), NO_RECEIPT.into()))
                .is_empty()
        );
        assert_eq!(held.link.sending(&route), Some(Sending::Waits));
        assert_eq!(held.left().len(), 0, "{route:?}");
        held.again();
        assert_eq!(held.left().len(), 1, "{route:?}");
        // The server said that it stopped: it is at work on it no more.
        held.says(Event::Failed(route.clone(), STOPPED.into()));
        assert_eq!(held.left().len(), 1, "{route:?}");
        // Late once more, its answer is heard all the same.
        held.says(Event::Failed(route.clone(), NO_RECEIPT.into()));
        assert_eq!(
            held.says(Event::Data(route.clone(), json!({}))).len(),
            1,
            "{route:?}"
        );
        assert_eq!(held.link.sending(&route), None);
    }
}

/// The approval that a message declines first is asked no more: the message goes without, and
/// before those written after it.
#[test]
fn a_message_goes_on_in_its_place_when_its_step_is_given_up() {
    let mut held = Held::new();
    held.steps(&answer("t", "r"));
    let next = held.sends(message("t"));
    held.again();
    let told = held.lists(&[]);
    assert!(matches!(told.as_slice(), [Event::Failed(_, why)] if why == REQUEST_ENDED));
    assert!(held.sent().is_empty(), "its client has yet to send it");
    let said = held.sends(message("t"));
    assert!(held.link.deliver(&held.state).is_empty());
    assert_eq!(held.sent(), [said, next]);
}

/// A fork that is nobody's message, which the server ended before: whoever asked for it hears that
/// it may be made.
#[test]
fn what_the_link_does_not_keep_is_told_once_without_its_receipt() {
    let mut held = Held::new();
    let fork = held.sends(command("thread.fork", "t"));
    let told = held.says(Event::Failed(command_of(&fork), STOPPED.into()));
    assert!(matches!(told.as_slice(), [Event::Failed(_, why)] if why == NO_RECEIPT));
    assert_eq!(held.sent(), [fork]);
    held.again();
    assert!(held.sent().is_empty());
}

/// The message taken back is not the one whose step waits before it.
#[test]
fn a_message_taken_back_leaves_the_steps_of_another() {
    let mut held = Held::new();
    let access = command("thread.runtime-mode.set", "t");
    held.steps(&access);
    let second = held.sends(message("t"));
    held.link.ended("cut".into());
    assert!(held.link.take_back(&command_of(&second)));
    held.again();
    assert_eq!(held.sent(), [access]);
}

#[test]
fn a_message_taken_back_takes_its_change_of_access_along_and_no_other() {
    let access = |mode: &str| {
        let mut access = command("thread.runtime-mode.set", "t");
        access["runtimeMode"] = json!(mode);
        access
    };
    let mut held = Held::new();
    let first = [access("approval-required"), message("t")].map(|sent| held.sends(sent));
    let elsewhere = held.sends(message("u"));
    let [_, second] = [access("full-access"), message("t")].map(|sent| held.sends(sent));
    held.sent();
    held.again();
    assert_eq!(held.sent().len(), 5);
    held.link.ended("cut".into());
    assert_eq!(
        held.link.sending(&command_of(&second)),
        Some(Sending::Waits)
    );
    assert!(held.link.take_back(&command_of(&second)));
    assert_eq!(held.link.sending(&command_of(&second)), None);
    held.again();
    let [mode, message] = first;
    assert_eq!(held.sent(), [mode, message.clone(), elsewhere.clone()]);
    // The message without its access would be another one.
    assert!(held.link.take_back(&command_of(&message)));
    held.again();
    assert_eq!(held.sent(), [elsewhere]);
    assert!(!held.link.take_back(&command_of(&message)));
}

#[test]
fn what_waits_is_bounded_and_kept_for_its_server_alone() {
    let mut held = Held::new();
    for _ in 0..MOST {
        held.sends(message("t"));
    }
    let one_more = message("t");
    assert!(!held.link.send(Action::Dispatch(one_more.clone())));
    assert_eq!(held.link.sending(&command_of(&one_more)), None);
    assert_eq!(held.sent().len(), MOST);
    // What starts no turn goes all the same.
    held.sends(command("thread.pin", "t"));
    held.again();
    let waiting = held.sent();
    assert_eq!(waiting.len(), MOST);
    let kept = |held: &Held| {
        let waiting = waiting.iter().map(command_of);
        waiting
            .filter(|route| held.link.sending(route).is_some())
            .count()
    };
    // The same address, with another key.
    held.link.aim(" nowhere ".into(), None);
    assert_eq!(kept(&held), MOST);
    held.link.aim("elsewhere".into(), None);
    assert_eq!(kept(&held), 0);
}

#[test]
fn a_command_asked_again_by_its_client_is_kept_once() {
    let mut held = Held::new();
    let sent = held.sends(message("t"));
    held.sends(sent.clone());
    held.sent();
    held.again();
    assert_eq!(held.sent(), std::slice::from_ref(&sent));
    assert_eq!(held.says(receipt(&sent)).len(), 1);
    held.again();
    assert!(held.sent().is_empty());
}

/// Two messages of one thread, both slow to store their images, have their answers read
/// at once. The first still has a change of access to make.
#[test]
fn two_messages_whose_images_are_answered_together_keep_their_order() {
    let mut held = Held::new();
    held.link.send(images("t", "a"));
    held.link.send(images("t", "b"));
    for id in ["a", "b"] {
        held.says(Event::Failed(
            Route::Rpc(format!("persist:{id}")),
            NO_RECEIPT.into(),
        ));
    }
    held.left();
    for id in ["a", "b"] {
        let stored = Event::Data(
            Route::Rpc(format!("persist:{id}")),
            json!({"attachments": []}),
        );
        held.events.send(stored).expect("held");
    }
    assert_eq!(held.link.events().len(), 2);
    let access = command("thread.runtime-mode.set", "t");
    let [first, second] = [message("t"), message("t")];
    // The client handles the answer of the first, then of the second.
    held.steps(&access);
    held.sends(second.clone());
    held.link.deliver(&held.state);
    let mut sent = held.sent();
    held.goes_on(&access, |held| {
        held.sends(first.clone());
    });
    sent.extend(held.sent());
    assert_eq!(sent, [access, first, second]);
}

/// The agent waits for the owner's answer, which goes whatever waits before it.
#[test]
fn an_answer_leaves_though_an_image_is_slow() {
    let mut held = Held::new();
    held.link.send(images("t", "a"));
    held.says(Event::Failed(
        Route::Rpc("persist:a".into()),
        NO_RECEIPT.into(),
    ));
    held.left();
    let approval = held.sends(answer("t", "r"));
    assert_eq!(held.sent(), [approval]);
}

/// The last place is taken by a step: its message still leaves.
#[test]
fn the_last_place_serves_a_message_to_its_end() {
    let mut held = Held::new();
    for n in 0..MOST - 1 {
        held.sends(message(&format!("u{n}")));
    }
    let access = command("thread.runtime-mode.set", "t");
    held.steps(&access);
    assert!(!held.link.send(Action::Dispatch(message("t"))));
    held.sent();
    let said = message("t");
    held.goes_on(&access, |held| {
        held.sends(said.clone());
    });
    assert_eq!(held.sent(), [said]);
}
