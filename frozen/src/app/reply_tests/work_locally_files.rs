//! The files of a message that goes on in another thread: that thread has its own, so deleting
//! either leaves the other its files. What fails on the way sends nothing and leaves nothing.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::side_by_side::{both, content};
use super::work_locally::{
    LABEL, LEAVING, Server, buttons, failed, left, press, setup, shown, toasts,
};
use super::*;
use crate::protocol::{NO_RECEIPT, THREAD_ID_TAKEN};

/// The files of T3's server (`AttachmentUpload.ts`, `AttachmentClaims.ts`), whose bytes come and
/// go over HTTP.
#[derive(Default)]
pub(super) struct Files {
    shelf: Arc<Mutex<Shelf>>,
    /// Held, no byte moves.
    pub(super) gate: Arc<Mutex<()>>,
}

#[derive(Default)]
pub(super) struct Shelf {
    pub(super) stored: BTreeMap<String, Vec<u8>>,
    /// The uploads as they were announced, by id.
    pub(super) announced: HashMap<String, Value>,
    /// What was asked and moved, in order.
    pub(super) log: Vec<String>,
    /// The step that fails, as the log has it, and why.
    pub(super) fails: Option<(&'static str, &'static str)>,
}

impl Shelf {
    fn step(&mut self, what: &str, name: &str) -> Result<(), String> {
        let step = format!("{what} {name}");
        let failed = self.fails.filter(|(failing, _)| *failing == step);
        self.log.push(step);
        failed.map_or(Ok(()), |(_, why)| Err(why.to_owned()))
    }

    /// The bytes that `path` is read from or sent to, as T3 answers.
    fn exchange(&mut self, path: &str, body: Vec<u8>) -> (u16, Vec<u8>) {
        let refused = |why: String| (500, why.into_bytes());
        if let Some(id) = path.strip_prefix("/read/") {
            let mut bytes = self.stored.get(id).cloned().unwrap_or_default();
            return match self.step("read", id) {
                Err(why) if why == "cut" => {
                    bytes.pop();
                    (200, bytes)
                }
                Err(why) => refused(why),
                Ok(()) => (200, bytes),
            };
        }
        let id = path.strip_prefix("/upload/").expect("a known address");
        let announced = self.announced[id].clone();
        let stored = self.step("store", announced["name"].as_str().expect("a name"));
        // Stored, and the client never knows.
        let unheard = stored == Err("unheard".into());
        if let Err(why) = stored
            && !unheard
        {
            return refused(why);
        }
        if announced["sizeBytes"] != body.len() {
            return refused("Another size than announced.".into());
        }
        self.stored.insert(id.to_owned(), body);
        (if unheard { 0 } else { 200 }, Vec::new())
    }
}

fn answer(shelf: &Mutex<Shelf>, gate: &Mutex<()>, mut stream: TcpStream) -> std::io::Result<()> {
    let mut read = Vec::new();
    let mut buffer = [0; 16 * 1024];
    let head = loop {
        let count = stream.read(&mut buffer)?;
        read.extend_from_slice(&buffer[..count]);
        if let Some(end) = read.windows(4).position(|end| end == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let text = String::from_utf8_lossy(&read[..head]).into_owned();
    let length = text.lines().find_map(|line| {
        let length = line.strip_prefix("Content-Length: ")?;
        length.parse::<usize>().ok()
    });
    while read.len() < head + length.unwrap_or(0) {
        let count = stream.read(&mut buffer)?;
        read.extend_from_slice(&buffer[..count]);
    }
    drop(gate.lock().unwrap_or_else(PoisonError::into_inner));
    let path = text.split(' ').nth(1).expect("a path");
    let (status, body) = lock(shelf).exchange(path, read.split_off(head));
    if status == 0 {
        return Ok(());
    }
    write!(
        stream,
        "HTTP/1.1 {status} Told\r\nConnection: close\r\n\r\n"
    )?;
    stream.write_all(&body)
}

fn lock(shelf: &Mutex<Shelf>) -> MutexGuard<'_, Shelf> {
    shelf.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_upload(id: &str) -> bool {
    id.starts_with("pending-")
}

impl Files {
    /// The client reads and sends files here.
    pub(super) fn open(&self, desk: &mut Desk) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("an address");
        let (shelf, gate) = (self.shelf.clone(), self.gate.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // A client that left hears nothing.
                let _ = answer(&shelf, &gate, stream);
            }
        });
        desk.app().connect.server = format!("http://{address}");
    }

    pub(super) fn shelf(&self) -> MutexGuard<'_, Shelf> {
        lock(&self.shelf)
    }

    /// The uploads that no message took and nobody deleted, by name.
    pub(super) fn uploads(&self) -> Vec<String> {
        let shelf = self.shelf();
        let uploads = shelf.stored.keys().filter(|id| is_upload(id));
        let names = uploads.map(|id| shelf.announced[id]["name"].as_str().expect("a name"));
        names.map(str::to_owned).collect()
    }

    pub(super) fn has(method: &str) -> bool {
        method == "assets.createUrl" || method.starts_with("attachments.")
    }

    pub(super) fn answer(&self, method: &str, input: &Value) -> Result<Value, String> {
        let mut shelf = self.shelf();
        match method {
            "assets.createUrl" => {
                let id = input["resource"]["attachmentId"].as_str().expect("an id");
                shelf.step("find", id)?;
                let there = shelf.stored.contains_key(id);
                there.then_some(()).ok_or("Asset not found.")?;
                Ok(json!({"relativeUrl": format!("/read/{id}"), "expiresAt": 1}))
            }
            "attachments.createUploadUrl" => {
                shelf.step("announce", input["name"].as_str().expect("a name"))?;
                let images = ["image/gif", "image/jpeg", "image/png", "image/webp"];
                let mime = input["mimeType"].as_str().expect("a type");
                assert!(input["type"] == "file" || images.contains(&mime), "{input}");
                let id = format!("pending-{}-bin", uuid::Uuid::new_v4());
                shelf.announced.insert(id.clone(), input.clone());
                Ok(json!({"attachmentId": id, "relativeUrl": format!("/upload/{id}")}))
            }
            "attachments.delete" => {
                let id = input["attachmentId"].as_str().expect("an id");
                assert!(is_upload(id), "{id} is a thread's");
                shelf.stored.remove(id);
                Ok(json!({}))
            }
            other => panic!("{other}: not asked by this client"),
        }
    }

    /// `claimPendingAttachments`: the new thread gets a copy of each upload it names.
    pub(super) fn claim(&self, launch: &Value) -> Result<(), String> {
        let shelf = self.shelf();
        let named = launch["initialMessage"]["attachments"].as_array();
        for file in named.expect("a list") {
            let id = file["id"].as_str().expect("an id");
            if !is_upload(id) {
                continue;
            }
            let (Some(bytes), Some(announced)) = (shelf.stored.get(id), shelf.announced.get(id))
            else {
                return Err(format!("Attachment {} cannot be sent.", file["name"]));
            };
            assert_eq!(file["sizeBytes"], bytes.len());
            assert_eq!(file["type"], announced["type"]);
        }
        Ok(())
    }
}

/// `count` bytes that no text decoder takes.
pub(super) fn bytes(count: usize) -> Vec<u8> {
    (0..count).map(|at| (at % 251) as u8 ^ 0x80).collect()
}

/// The setup of `thread` failed, with these attachments in its message, whose files the server
/// has.
fn stopped_with(server: &Server, desk: &mut Desk, thread: &str, attachments: &[Value]) {
    for attachment in attachments {
        let size = attachment["sizeBytes"].as_u64().expect("a size");
        let id = attachment["id"].as_str().expect("an id").to_owned();
        let stored = &mut server.files.shelf().stored;
        stored.insert(id, bytes(size as usize));
    }
    let mut projection = left(thread, "failed");
    projection["messages"][0]["attachments"] = json!(attachments);
    content(desk, thread, projection);
    setup(desk, thread, "failed");
    desk.sent();
}

pub(super) fn text(id: &str, name: &str, size: usize) -> Value {
    json!({"type": "file", "id": id, "name": name, "mimeType": "text/plain", "sizeBytes": size})
}

/// The window on `a`, whose message has the files `one.txt` and `two.txt`.
fn two_files() -> (Server, Desk) {
    let server = Server::default();
    let mut desk = Desk::new();
    server.files.open(&mut desk);
    let files = [text("a-1", "one.txt", 5), text("a-2", "two.txt", 7)];
    stopped_with(&server, &mut desk, "a", &files);
    (server, desk)
}

/// The server answers until `done`, looked at before each answer.
fn serve_until(server: &mut Server, desk: &mut Desk, done: impl Fn(&Server, &mut Desk) -> bool) {
    for _ in 0..1000 {
        if done(server, desk) {
            return;
        }
        server.serve(desk);
        desk.steps(1);
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("{:?}\n{:?}", server.files.shelf().log, toasts(desk));
}

/// The client goes on by itself until `done`.
pub(super) fn wait(desk: &mut Desk, done: impl Fn(&mut Desk) -> bool) {
    for _ in 0..1000 {
        if done(desk) {
            return;
        }
        desk.steps(1);
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("{:?}", toasts(desk));
}

/// The server answers until the message went, or stays.
fn serve_all(server: &mut Server, desk: &mut Desk) {
    serve_until(server, desk, |_, desk| !desk.shows(LEAVING));
    // What leaves last is taken too.
    server.serve(desk);
}

/// The connection drops, before the server told anything more.
fn drop_connection(desk: &mut Desk) {
    desk.receive(Event::Disconnected("gone".into()));
}

/// The client reaches the same server again.
fn come_back(desk: &mut Desk) {
    let (connection, actions, events) = Connection::fake(crate::repaint(&desk.harness.ctx));
    desk.app().connection = Some(connection);
    (desk.actions, desk.events) = (actions, events);
    let config = json!({"type": "snapshot", "config": {"settings": {}}});
    desk.receive(Event::Data(Route::Config, config));
}

fn stays(desk: &Desk) {
    assert_eq!(buttons(desk, LABEL), (1, 1));
    assert_eq!(buttons(desk, "Retry"), (1, 1));
    assert!(!desk.shows(LEAVING));
}

#[test]
fn a_message_takes_files_of_its_own() {
    let mut server = Server::default();
    let mut desk = Desk::new();
    server.files.open(&mut desk);
    let source = json!({"kind": "snap-shot", "capturedAt": AT, "appName": "Editor"});
    let image = json!({"type": "image", "id": "a-1", "name": "shot.png", "mimeType": "image/png",
        "sizeBytes": 70_000, "source": source});
    let pasted = json!({"type": "file", "id": "a-2", "name": "pasted-text.txt",
        "mimeType": "text/plain;charset=utf-8", "sizeBytes": 400_000,
        "source": {"_tag": "pasted-text"}});
    let svg = json!({"type": "file", "id": "a-3", "name": "logo.svg", "mimeType": "image/svg+xml",
        "sizeBytes": 9});
    // Taken by an older server.
    let old = json!({"type": "image", "id": "a-4", "name": "old", "mimeType": "image/SVG+xml",
        "sizeBytes": 8, "source": source});
    // That of a thread whose own id begins like an upload's is the thread's.
    let named = text("pending-work-0c5b", "plan.txt", 4);
    let upload = format!("pending-{}-txt", uuid::Uuid::new_v4());
    let new = text(&upload, "new.txt", 3);
    let unknown = json!({"type": "model", "id": "a-6", "name": "part.step",
        "mimeType": "model/step", "sizeBytes": 6, "future": 1});
    let sent = [image, pasted, svg, old, named, new.clone(), unknown];
    stopped_with(&server, &mut desk, "a", &sent);
    server.files.shelf().announced.insert(upload.clone(), new);
    let mut projection = left("a", "failed");
    projection["messages"][0]["attachments"] = json!(sent);
    let context = json!({"version": 1, "records": [
        {"kind": "file", "id": "c1", "attachmentId": "a-2"},
        {"kind": "image", "id": "c2", "attachmentId": "a-1"}]});
    projection["messages"][0]["context"] = context.clone();
    content(&mut desk, "a", projection);
    desk.sent();

    press(&mut desk, LABEL);
    assert!(desk.shows(LEAVING), "from the press");
    press(&mut desk, LABEL);
    assert_eq!(buttons(&desk, LABEL), (1, 0));
    assert_eq!(buttons(&desk, "Retry"), (1, 0));
    serve_until(&mut server, &mut desk, |server, _| !server.ran().is_empty());

    let [launch] = server.launches.as_slice() else {
        panic!("{:?}", server.launches);
    };
    let named = &launch["initialMessage"]["attachments"];
    let ids: Vec<&str> = (0..sent.len())
        .map(|at| named[at]["id"].as_str().expect("an id"))
        .collect();
    let mut expected = sent.to_vec();
    for at in 0..5 {
        let (id, was) = (ids[at], &sent[at]);
        assert!(is_upload(id) && id != was["id"], "{id}");
        let shelf = server.files.shelf();
        let size = was["sizeBytes"].as_u64().expect("a size") as usize;
        assert!(shelf.stored[id] == bytes(size), "{was}");
        assert_eq!(shelf.announced[id]["type"], named[at]["type"]);
        assert_eq!(shelf.announced[id]["name"], was["name"]);
        expected[at]["id"] = json!(id);
    }
    // Neither server takes another image than the four that agents see: it goes as a file.
    expected[3]["type"] = json!("file");
    expected[3]
        .as_object_mut()
        .expect("fields")
        .remove("source");
    assert_eq!(*named, json!(expected));
    let mut told = context;
    told["records"][0]["attachmentId"] = json!(ids[1]);
    told["records"][1]["attachmentId"] = json!(ids[0]);
    assert_eq!(launch["initialMessage"]["context"], told);
    // One after another: no two are in memory.
    let steps = [
        ("a-1", "shot.png"),
        ("a-2", "pasted-text.txt"),
        ("a-3", "logo.svg"),
    ];
    let steps = steps.into_iter();
    let steps = steps.chain([("a-4", "old"), ("pending-work-0c5b", "plan.txt")]);
    let steps: Vec<String> = steps
        .flat_map(|(id, name)| {
            let (find, read) = (format!("find {id}"), format!("read {id}"));
            [
                find,
                format!("announce {name}"),
                read,
                format!("store {name}"),
            ]
        })
        .collect();
    assert_eq!(server.files.shelf().log, steps);
    assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
    assert_eq!(toasts(&mut desk), [""; 0]);
}

/// Without files, the message leaves at once and nothing else is asked.
#[test]
fn a_message_without_files_asks_for_nothing_more() {
    let mut desk = failed();
    desk.sent();
    press(&mut desk, LABEL);
    let asked: Vec<_> = desk.requests().into_iter().map(|asked| asked.1).collect();
    assert_eq!(asked, ["orchestration.launchThread"]);
}

/// Whatever fails for its second file, nothing is launched, the owner reads which file and why,
/// and no upload stays behind. Then it goes, once.
#[test]
fn a_file_that_does_not_go_holds_its_message() {
    let unread = "The server answered 500.";
    let cut = "The server gave 6 bytes of it, not 7.";
    let late = "The server did not answer in time.";
    let unheard = "The server could not be reached, or did not answer in time.";
    let cases = [
        ("find a-2", "Asset not found.", "Asset not found."),
        ("find a-2", NO_RECEIPT, late),
        ("announce two.txt", "Read only.", "Read only."),
        ("read a-2", "gone", unread),
        ("read a-2", "cut", cut),
        ("store two.txt", "The disk is full.", "The disk is full."),
        ("store two.txt", "unheard", unheard),
    ];
    for (step, fails, why) in cases {
        let (mut server, mut desk) = two_files();
        server.files.shelf().fails = Some((step, fails));
        press(&mut desk, LABEL);
        serve_all(&mut server, &mut desk);
        let said = format!("Message not sent: 'two.txt' could not be copied: {why}");
        assert_eq!(toasts(&mut desk), [said], "{step}");
        assert!(server.launches.is_empty(), "{step}");
        stays(&desk);
        assert_eq!(server.files.uploads(), [""; 0], "{step}");

        server.files.shelf().fails = None;
        press(&mut desk, LABEL);
        serve_all(&mut server, &mut desk);
        assert_eq!(server.ran(), [("local:a-r", "Fix a")]);
        assert_eq!(shown(&mut desk).as_deref(), Some("local:a-r"));
    }
}

/// Known before anything is asked.
#[test]
fn a_file_past_the_servers_limit_is_refused_at_once() {
    let cap = 50 * 1024 * 1024;
    for sizes in [json!([cap, cap + 1]), json!([cap + 1, null])] {
        let mut desk = Desk::new();
        // The size is only told.
        let mut large = text("a-2", "film.mp4", 0);
        large["sizeBytes"] = sizes[0].clone();
        large["fullSizeBytes"] = sizes[1].clone();
        let mut projection = left("a", "failed");
        projection["messages"][0]["attachments"] = json!([text("a-1", "one.txt", 5), large]);
        content(&mut desk, "a", projection);
        setup(&mut desk, "a", "failed");
        press(&mut desk, LABEL);
        let said = "Message not sent: 'film.mp4' is too large to attach (50 MB at most).";
        assert_eq!(toasts(&mut desk), [said]);
        assert!(desk.requests().is_empty());
        stays(&desk);
    }
}

/// The launch is refused once its files are uploaded: they are deleted, and the next press uploads
/// them again.
#[test]
fn a_refused_message_leaves_no_upload() {
    let refusals = [
        "Provider instance codex is disabled",
        NO_RECEIPT,
        THREAD_ID_TAKEN,
    ];
    for refusal in refusals {
        let (mut server, mut desk) = two_files();
        server.refuses = Some(refusal);
        press(&mut desk, LABEL);
        serve_all(&mut server, &mut desk);
        assert_eq!(server.launches.len(), 1);
        assert_eq!(server.files.uploads(), [""; 0], "{refusal}");
        if refusal == THREAD_ID_TAKEN {
            assert_eq!(buttons(&desk, LABEL), (0, 0));
            continue;
        }
        stays(&desk);
    }
    // What may not leave is not copied first.
    let (server, mut desk) = two_files();
    desk.app().block_turn_starts = true;
    press(&mut desk, LABEL);
    assert!(desk.requests().is_empty());
    assert!(desk.shows("Turn starts are blocked in this run"));
    stays(&desk);
    // Nor is it launched once it may not.
    desk.app().block_turn_starts = false;
    press(&mut desk, LABEL);
    desk.app().block_turn_starts = true;
    let mut server = server;
    serve_all(&mut server, &mut desk);
    assert!(server.launches.is_empty());
    assert_eq!(server.files.uploads(), [""; 0]);
    stays(&desk);
}

/// The connection drops at each step. The owner reads it, nothing leaves by itself, the uploads
/// go once the server is back, and the next press makes the one thread.
#[test]
fn a_connection_that_drops_leaves_nothing_behind() {
    // The last step that the server saw; the answer to it is lost.
    let steps = ["find a-1", "find a-2", "announce two.txt"];
    for step in steps {
        let (mut server, mut desk) = two_files();
        press(&mut desk, LABEL);
        let last = |server: &Server| server.files.shelf().log.last().cloned();
        for _ in 0..1000 {
            let told = server.take(&mut desk);
            if last(&server).as_deref() == Some(step) {
                break;
            }
            for event in told {
                desk.receive(event);
            }
            desk.steps(1);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(last(&server).as_deref(), Some(step));
        let name = if step == "find a-1" { "one" } else { "two" };
        lost_and_sent_again(&mut server, &mut desk, name);
    }
}

/// The same while the bytes move: the upload that ends after the drop goes too.
#[test]
fn a_transfer_that_outlives_the_connection_is_deleted() {
    for ends_before_the_server_is_back in [true, false] {
        let (mut server, mut desk) = two_files();
        press(&mut desk, LABEL);
        serve_until(&mut server, &mut desk, |server, _| {
            server
                .files
                .shelf()
                .log
                .last()
                .is_some_and(|last| last == "find a-2")
        });
        let gate = server.files.gate.clone();
        let held = gate.lock().expect("the gate");
        // The address of the upload arrives; its bytes wait.
        for _ in 0..3 {
            server.serve(&mut desk);
        }
        drop_connection(&mut desk);
        let said = "Message not sent: 'two.txt' could not be copied: The connection dropped.";
        assert_eq!(toasts(&mut desk), [said]);
        if !ends_before_the_server_is_back {
            come_back(&mut desk);
        }
        drop(held);
        wait(&mut desk, |_| server.files.uploads().len() == 2);
        if ends_before_the_server_is_back {
            wait(&mut desk, |desk| desk.app().unwanted_uploads.len() == 2);
            come_back(&mut desk);
        }
        serve_until(&mut server, &mut desk, |server, _| {
            server.files.uploads().is_empty()
        });
        assert!(desk.app().unwanted_uploads.is_empty(), "it asks once");
        assert!(server.launches.is_empty());
        stays(&desk);
    }
}

/// The message left with its files: the server had it or not, the next press makes no second one.
#[test]
fn a_launch_that_the_connection_took_goes_once() {
    for (arrives, listed, launches) in [(true, false, 2), (true, true, 1), (false, false, 1)] {
        let (mut server, mut desk) = two_files();
        press(&mut desk, LABEL);
        serve_until(&mut server, &mut desk, |server, desk| {
            server.files.uploads().len() == 2 && desk.app().awaits_reply("launch:local:a-r")
        });
        if arrives {
            server.take(&mut desk);
        }
        server.lags = true;
        drop_connection(&mut desk);
        assert_eq!(toasts(&mut desk), [""; 0], "it may be there");
        come_back(&mut desk);
        server.serve(&mut desk);
        assert_eq!(server.files.uploads(), [""; 0]);
        // The list does not say that it is there, or says so while the files go again.
        stays(&desk);
        press(&mut desk, LABEL);
        serve_until(&mut server, &mut desk, |server, _| {
            server.files.uploads().len() == 1
        });
        server.lags = !listed;
        serve_until(&mut server, &mut desk, |_, desk| {
            shown(desk).as_deref() == Some("local:a-r")
        });
        server.serve(&mut desk);
        assert_eq!(server.ran(), [("local:a-r", "Fix a")]);
        assert_eq!(server.launches.len(), launches);
        if listed {
            assert_eq!(server.files.uploads(), [""; 0], "for nothing");
        }
    }
}

fn lost_and_sent_again(server: &mut Server, desk: &mut Desk, name: &str) {
    drop_connection(desk);
    let said =
        format!("Message not sent: '{name}.txt' could not be copied: The connection dropped.");
    assert_eq!(toasts(desk), [said]);
    assert_eq!(buttons(desk, LABEL), (1, 0), "nothing leaves now");
    come_back(desk);
    stays(desk);
    server.serve(desk);
    assert_eq!(server.files.uploads(), [""; 0]);
    assert!(server.launches.is_empty());
    press(desk, LABEL);
    serve_all(server, desk);
    assert_eq!(server.ran(), [("local:a-r", "Fix a")]);
}

/// Another server has neither the message nor its files.
#[test]
fn a_message_does_not_follow_to_another_server() {
    let (mut server, mut desk) = two_files();
    press(&mut desk, LABEL);
    serve_until(&mut server, &mut desk, |server, _| {
        server.files.uploads().len() == 1
    });
    drop_connection(&mut desk);
    desk.app().forget_server();
    desk.sent();
    come_back(&mut desk);
    assert!(
        desk.requests().iter().all(|(_, method, _)| {
            !Files::has(method) && *method != "orchestration.launchThread"
        })
    );
    assert!(desk.app().resent.is_empty());
}

/// It goes on while the owner is elsewhere, on a page without a composer too. What fails there
/// names the thread, the panel's as well, and each of the two has its own files.
#[test]
fn files_go_whatever_is_on_screen() {
    let (mut server, mut desk) = two_files();
    press(&mut desk, LABEL);
    desk.app().open_settings();
    desk.steps(2);
    serve_until(&mut server, &mut desk, |server, _| !server.ran().is_empty());
    serve_until(&mut server, &mut desk, |_, desk| !toasts(desk).is_empty());
    assert_eq!(toasts(&mut desk), ["Started in background"]);

    // A file is refused, or the message once its files are there.
    for file in [true, false] {
        let (mut server, mut desk) = two_files();
        if file {
            server.files.shelf().fails = Some(("store two.txt", "The disk is full."));
        } else {
            server.refuses = Some("Provider instance codex is disabled");
        }
        press(&mut desk, LABEL);
        desk.select("b");
        serve_until(&mut server, &mut desk, |_, desk| !toasts(desk).is_empty());
        assert!(desk.shows("In “Thread a”."), "{:?}", desk.texts());
        assert!(server.ran().is_empty());
    }

    let mut server = Server::default();
    let mut desk = both();
    server.files.open(&mut desk);
    stopped_with(&server, &mut desk, "a", &[text("a-1", "main.txt", 5)]);
    stopped_with(&server, &mut desk, "s", &[text("s-1", "beside.txt", 6)]);
    server.files.shelf().fails = Some(("store beside.txt", "The disk is full."));
    for _ in 0..2 {
        // The first that can be pressed.
        let texts = desk.texts();
        let places = texts.iter().filter(|(text, _)| text == LABEL);
        let mut places: Vec<_> = places.map(|(_, rect)| rect.center()).collect();
        places.sort_by(|a, b| a.x.total_cmp(&b.x));
        let [main, beside] = places.as_slice() else {
            panic!("{texts:?}");
        };
        let waits = desk.shows(LEAVING);
        desk.click_at(if waits { *beside } else { *main });
    }
    serve_until(&mut server, &mut desk, |server, desk| {
        !server.ran().is_empty() && toasts(desk).len() == 1
    });
    assert_eq!(server.ran(), [("local:a-r", "Fix a")]);
    let said = "Message not sent: 'beside.txt' could not be copied: The disk is full.";
    assert_eq!(toasts(&mut desk), [said]);
    assert!(desk.shows("In “Helper s”."), "{:?}", desk.texts());
    assert_eq!(server.files.uploads(), ["main.txt"], "the thread took it");
}

/// Attaches the file `sent` of a message to the open composer.
fn attach(server: &Server, desk: &mut Desk, sent: &Value) {
    let id = sent["id"].as_str().expect("an id").to_owned();
    server.files.shelf().stored.insert(id, bytes(6));
    let file = crate::ui::attachments::sent_file(sent).expect("a sent file");
    let incoming = desk.app().incoming_images.clone();
    let mut incoming = incoming.lock().expect("the attachments");
    incoming.push(file.map(Attached::File));
    drop(incoming);
    desk.steps(2);
}

/// A composer takes such a file too: it goes up like one that is dropped on it.
#[test]
fn a_sent_file_can_be_attached_to_a_composer() {
    let mut server = Server::default();
    let mut desk = Desk::new();
    server.files.open(&mut desk);
    let image = json!({"type": "image", "id": "b-1", "name": "shot.png", "mimeType": "image/png",
        "sizeBytes": 6});
    attach(&server, &mut desk, &image);
    serve_until(&mut server, &mut desk, |_, desk| {
        desk.app().composer_files[0].upload.is_some()
    });
    let files = desk.app().file_attachments().expect("it is there");
    let id = files[0]["id"].as_str().expect("an id");
    assert!(server.files.shelf().stored[id] == bytes(6));
    let mut expected = image.clone();
    expected["id"] = json!(id);
    assert_eq!(files, [expected]);
    // Lost with the connection, before its address came.
    desk.sent();
    attach(&server, &mut desk, &text("b-2", "late.txt", 6));
    server.take(&mut desk);
    desk.receive(Event::Disconnected("gone".into()));
    let lost = desk.app().composer_files[1].upload.clone();
    assert_eq!(lost, Some(Err("The connection dropped.".into())));
}
