//! The client before a server that answers what a test says, with a script in place of the
//! microphone: no test listens to the machine it runs on, nor downloads a model.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::Vec2;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::app::App;
use crate::protocol::{Action, Connection, Event, Route};
use crate::ui::settings_parts::testing::Client;
use crate::ui::voice::Phase;
use crate::ui::voice::recorder::Recorders;
use crate::ui::voice::recorder::tests::{PATIENT, script};

const AT: &str = "2026-12-24T10:00:00.000Z";
pub(in crate::ui) const TOKEN: &str = "session-token-1f3a";
pub(in crate::ui) const PARAKEET: &str = "handy-computer/parakeet-tdt-0.6b-v3-gguf";
pub(in crate::ui) const TURBO: &str = "handy-computer/whisper-large-v3-turbo-gguf";
pub(in crate::ui) const ENGLISH_ONLY: &str = "handy-computer/parakeet-unified-en-0.6b-gguf";
/// It tells five languages apart, and French is not one of them.
pub(in crate::ui) const SENSEVOICE: &str = "handy-computer/SenseVoiceSmall-gguf";
pub(in crate::ui) const ALL: &[&str] = &["orchestration:operate", "settings:write"];
const PATIENCE: Duration = Duration::from_secs(20);
/// Between two looks at whether the client still waits.
const LOOK: Duration = Duration::from_millis(20);

/// A request the server got.
#[derive(Debug)]
pub(in crate::ui) struct Asked {
    /// After `/api/voice/`, with its query.
    pub(in crate::ui) path: String,
    pub(in crate::ui) body: Vec<u8>,
}

impl Asked {
    pub(in crate::ui) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    /// The options and the samples of a recording.
    pub(in crate::ui) fn recording(&self) -> (Value, &[u8]) {
        let (length, rest) = self.body.split_at(4);
        let length = u32::from_le_bytes(length.try_into().unwrap());
        // The highest bit says that the samples are of 16 bits.
        assert_ne!(length & 1 << 31, 0);
        let (options, sound) = rest.split_at((length & !(1 << 31)) as usize);
        (serde_json::from_slice(options).unwrap(), sound)
    }
}

/// What a path answers.
#[derive(Clone)]
struct Said {
    status: u16,
    body: Vec<u8>,
    /// The connection closes before the whole body, as when the server dies.
    cut: bool,
}

#[derive(Default)]
struct Answers {
    said: Mutex<HashMap<String, Said>>,
    changed: Condvar,
    /// The paths whose client left before they answered.
    given_up: Mutex<Vec<String>>,
}

/// The server's HTTP side. A request waits until the test has said what its path answers.
pub(in crate::ui) struct Server {
    pub(in crate::ui) address: String,
    asked: Receiver<Asked>,
    answers: Arc<Answers>,
}

impl Server {
    pub(in crate::ui) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (got, asked) = channel();
        let answers = Arc::new(Answers::default());
        let told = answers.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (got, told) = (got.clone(), told.clone());
                std::thread::spawn(move || serve(stream, &got, &told));
            }
        });
        Self {
            address,
            asked,
            answers,
        }
    }

    /// From now on `path` answers this.
    pub(in crate::ui) fn say(&self, path: &str, status: u16, body: &Value) {
        let body = body.to_string().into_bytes();
        let cut = false;
        self.answer(path, Said { status, body, cut });
    }

    /// From now on `path` gives this sound, the connection lost after it when it is `cut`.
    pub(in crate::ui) fn sound(&self, path: &str, body: Vec<u8>, cut: bool) {
        let status = 200;
        self.answer(path, Said { status, body, cut });
    }

    fn answer(&self, path: &str, answer: Said) {
        let mut said = self.answers.said.lock().unwrap();
        said.insert(path.to_owned(), answer);
        self.answers.changed.notify_all();
    }

    /// Its models: `active` is selected, those of `installed` are there, and others are on their way:
    /// their id, their state and how many bytes came.
    fn offer(&self, active: &str, installed: &[&str], arriving: &[(&str, &str, u64)]) {
        let models = catalogue(active, installed, arriving);
        self.say("models", 200, &json!({"models": models}));
        let model = models.iter().find(|model| model["id"] == active);
        let model = model.cloned().unwrap_or_default();
        let state = if model["state"] == "installed" {
            "ready"
        } else {
            "missing-model"
        };
        let status = json!({"supported": true, "state": state, "modelId": active,
            "model": model["name"], "languages": model["languages"],
            "supportsLanguageDetection": model["supportsLanguageDetection"]});
        self.say("status", 200, &status);
    }

    /// Gives `app` a server that answers what the settings page asks, and holds a key.
    pub(in crate::ui) fn attach(app: &mut App) {
        let server = Self::start();
        server.offer(
            PARAKEET,
            &[PARAKEET],
            &[(TURBO, "downloading", 200_000_000)],
        );
        server.say("cloud/keys", 200, &json!({"openai": true, "xai": false}));
        app.connect.server = server.address;
        app.connect.token = Zeroizing::new(TOKEN.into());
    }

    /// From now on the requests to `path` wait.
    pub(in crate::ui) fn hold(&self, path: &str) {
        self.answers.said.lock().unwrap().remove(path);
    }

    /// The next request.
    pub(in crate::ui) fn next(&self) -> Asked {
        self.asked.recv_timeout(PATIENCE).expect("a request")
    }

    /// Whether the client left while it waited for `path` to answer.
    pub(in crate::ui) fn was_given_up(&self, path: &str) -> bool {
        let given_up = self.answers.given_up.lock().unwrap();
        given_up.iter().any(|route| route == path)
    }

    /// The paths asked for since the last look.
    pub(in crate::ui) fn paths(&self) -> Vec<String> {
        self.asked.try_iter().map(|asked| asked.path).collect()
    }
}

fn serve(stream: TcpStream, got: &Sender<Asked>, answers: &Answers) {
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        head.push(line.trim_end().to_owned());
    }
    let Some(path) = head.first().and_then(|line| line.split(' ').nth(1)) else {
        return;
    };
    let path = path.strip_prefix("/api/voice/").unwrap_or(path).to_owned();
    // The address of a sound holds what lets one listen to it, and never the client's token.
    let listens = path.starts_with("synthesis/audio?token=");
    let signed = head.contains(&format!("Authorization: Bearer {TOKEN}"));
    assert_ne!(signed, listens, "{path}");
    let length = head
        .iter()
        .find_map(|line| line.strip_prefix("Content-Length: "));
    let mut body = vec![0; length.map_or(0, |length| length.parse().unwrap())];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let route = path.split('?').next().unwrap_or_default().to_owned();
    let _ = got.send(Asked { path, body });
    let deadline = Instant::now() + PATIENCE;
    let mut said = answers.said.lock().unwrap();
    let Said { status, body, cut } = loop {
        if let Some(answer) = said.get(&route) {
            break answer.clone();
        }
        if has_left(reader.get_ref()) {
            answers.given_up.lock().unwrap().push(route);
            return;
        }
        if Instant::now() > deadline {
            return;
        }
        said = answers.changed.wait_timeout(said, LOOK).unwrap().0;
    };
    drop(said);
    let size = body.len() + usize::from(cut);
    let head = format!("HTTP/1.1 {status} Said\r\nContent-Length: {size}\r\n\r\n");
    let _ = reader
        .get_mut()
        .write_all(&[head.as_bytes(), &body].concat());
}

/// Whether the client closed its end. It says nothing more while it waits for an answer.
fn has_left(client: &TcpStream) -> bool {
    client.set_nonblocking(true).unwrap();
    let more = client.peek(&mut [0]);
    client.set_nonblocking(false).unwrap();
    match more {
        Ok(more) => more == 0,
        Err(error) => error.kind() != ErrorKind::WouldBlock,
    }
}

/// The client in a thread of its own, `a`, with another, `b`, in the list.
pub(in crate::ui) struct Desk {
    pub(in crate::ui) client: Client,
    pub(in crate::ui) server: Server,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Desk {
    /// Connected to a server that can do all of it, whose model knows the person's languages.
    pub(in crate::ui) fn new(size: Vec2, permissions: &[&str]) -> Self {
        let mut client = Client::new("voice", size, Some(permissions));
        let (connection, actions, events) = Connection::fake(crate::repaint(&client.harness.ctx));
        client.app().use_connection_for_tests(connection);
        client.app().allow_turn_starts();
        let server = Server::start();
        let app = client.app();
        app.connect.server = server.address.clone();
        app.connect.token = Zeroizing::new(TOKEN.into());
        let mut desk = Self {
            client,
            server,
            actions,
            events,
        };
        desk.speaks(&["fr", "en"]);
        desk.announce(
            json!({"voiceTranscription": true, "cloudVoiceTranscription": true,
            "voicePcm16": true}),
        );
        desk.models(PARAKEET, &[PARAKEET]);
        desk.server
            .say("cloud/keys", 200, &json!({"openai": true, "xai": false}));
        desk.open("a");
        desk
    }

    /// The server announces these capabilities.
    pub(in crate::ui) fn announce(&mut self, capabilities: Value) {
        let config = json!({"type": "snapshot", "config": {"settings": {},
            "keybindings": [{"command": "composer.dictation", "shortcut": {"key": "d",
                "modKey": true, "shiftKey": true, "metaKey": false, "ctrlKey": false,
                "altKey": false}}],
            "providers": [{"instanceId": "codex", "driver": "codex", "displayName": "Codex",
                "enabled": true, "status": "ready", "models": [{"slug": "gpt", "name": "GPT"}]}],
            "environment": {"environmentId": "e", "label": "Workshop",
                "capabilities": capabilities}}});
        let app = self.client.app();
        app.load_offline(&config, &shell(&json!({})))
            .expect("the shell loads");
        self.client.steps(2);
    }

    /// The list says `more` of the thread `a`: its last run, its mode.
    pub(in crate::ui) fn list(&mut self, more: &Value) {
        let listed = self.app().state.shell(&shell(more));
        listed.expect("the shell loads");
        self.client.steps(2);
    }

    /// The open thread holds `parts` from now on, beside what is always there.
    pub(in crate::ui) fn show(&mut self, parts: &Value) {
        let thread = self.app().selected_thread_id().map(str::to_owned);
        let mut projection = json!({"thread": {"id": thread}});
        for (key, part) in parts.as_object().expect("the parts by name") {
            projection[key] = part.clone();
        }
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1,
            "projection": projection});
        self.app()
            .load_offline_thread(&snapshot)
            .expect("the thread loads");
        self.client.steps(3);
    }

    /// Its agent asks something: an `item` of the thread, for a request of this `kind`.
    pub(in crate::ui) fn ask(&mut self, kind: &str, item: Value) {
        self.show(&asking("a", kind, &item));
    }

    /// The same for the thread `id`, in either view.
    pub(in crate::ui) fn ask_in(&mut self, id: &str, kind: &str, item: Value) {
        self.receive_thread(id, &asking(id, kind, &item));
    }

    /// The server sends what the thread `id` holds: these `parts`, by name.
    fn receive_thread(&mut self, id: &str, parts: &Value) {
        let mut projection = parts.clone();
        projection["thread"] = json!({"id": id});
        let content = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection});
        let content = Event::Data(Route::Thread(id.into()), content);
        self.events.send(content).expect("the client listens");
        self.client.steps(3);
    }

    /// A side chat of `a` that nobody used, `s`, in the panel beside it.
    pub(in crate::ui) fn open_aside(&mut self) {
        let mut listed = shell(&json!({}));
        let mut aside = listed["snapshot"]["threads"][0].clone();
        aside["id"] = json!("s");
        aside["title"] = json!("Aside");
        aside["lineage"] = json!({"parentThreadId": "a", "relationshipToParent": "fork",
            "rootThreadId": "a", "sideChat": true});
        let threads = listed["snapshot"]["threads"].as_array_mut();
        threads.expect("the threads").push(aside);
        self.app().state.shell(&listed).expect("the shell loads");
        let environment = &mut self.app().state.config["environment"];
        environment["capabilities"]["sideChats"] = json!(true);
        self.app().open_related_thread("s", None);
        self.client.steps(3);
        self.receive_thread("s", &json!({}));
    }

    /// The thread `id` is deleted, by another client.
    pub(in crate::ui) fn delete(&mut self, id: &str) {
        let removed = json!({"kind": "thread.removed", "sequence": 2, "threadId": id});
        let removed = Event::Data(Route::Shell, removed);
        self.events.send(removed).expect("the client listens");
        self.client.steps(3);
    }

    /// The microphone is this script.
    pub(in crate::ui) fn microphone(&mut self, sound: &'static str) {
        self.app().voice.recorders = Some(Recorders {
            programs: Arc::new(move || vec![script(sound)]),
            limits: PATIENT,
        });
    }

    /// The person's system is in these languages.
    pub(in crate::ui) fn speaks(&mut self, languages: &[&str]) {
        let languages = languages.iter().map(|code| (*code).to_owned());
        self.app().voice.languages = Some(languages.collect());
    }

    /// The server's models: `active` is selected, those of `installed` are there.
    pub(in crate::ui) fn models(&self, active: &str, installed: &[&str]) {
        self.catalogue(active, installed, &[]);
    }

    /// The same, some of them on their way: their id, their state and how many bytes came.
    pub(in crate::ui) fn catalogue(
        &self,
        active: &str,
        installed: &[&str],
        arriving: &[(&str, &str, u64)],
    ) {
        self.server.offer(active, installed, arriving);
    }

    pub(in crate::ui) fn app(&mut self) -> &mut App {
        self.client.app()
    }

    pub(in crate::ui) fn open(&mut self, thread: &str) {
        self.app().select_thread(Some(thread.into()));
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1,
            "projection": {"thread": {"id": thread}}});
        self.app()
            .load_offline_thread(&snapshot)
            .expect("the thread loads");
        self.client.steps(3);
    }

    /// The next request, which the client makes for this `path`.
    pub(in crate::ui) fn asked(&mut self, path: &str) -> Asked {
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            self.client.steps(1);
            match self.server.asked.recv_timeout(Duration::from_millis(5)) {
                Ok(asked) => {
                    assert_eq!(asked.path, path);
                    return asked;
                }
                Err(_) => assert!(
                    std::time::Instant::now() < deadline,
                    "{path} was not asked for: {:?}",
                    self.client.texts()
                ),
            }
        }
    }

    /// What left for an agent since the last look: messages, answers and the rest.
    pub(in crate::ui) fn commands(&mut self) -> Vec<Value> {
        let commands = self.actions.try_iter().filter_map(|action| match action {
            Action::Dispatch(command) => Some(command),
            _ => None,
        });
        commands.collect()
    }

    /// The messages among them.
    pub(in crate::ui) fn sent(&mut self) -> Vec<Value> {
        let mut commands = self.commands();
        commands.retain(|command| command["type"] == "message.dispatch");
        commands
    }

    /// Draws only when the client asks for it, as its window does, until `done`. Returns how many
    /// frames that took.
    pub(in crate::ui) fn live(&mut self, done: impl Fn(&Client) -> bool) -> usize {
        // As the window's own loop: the earliest frame asked for, by whichever thread.
        let due = Arc::new(Mutex::new(Some(Instant::now())));
        let asked = due.clone();
        self.client
            .harness
            .ctx
            .set_request_repaint_callback(move |info| {
                let at = Instant::now() + info.delay.min(PATIENCE);
                let mut due = asked.lock().unwrap();
                *due = Some(due.map_or(at, |due| due.min(at)));
            });
        let start = Instant::now();
        let (mut last, mut frames) = (start, 0);
        while !done(&self.client) {
            assert!(
                start.elapsed() < PATIENCE,
                "after {frames} frames: {:?}",
                self.client.texts()
            );
            if due.lock().unwrap().is_none_or(|due| Instant::now() < due) {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            *due.lock().unwrap() = None;
            let passed = last.elapsed().as_secs_f64();
            last = Instant::now();
            self.client.frame(passed);
            frames += 1;
        }
        self.client.harness.ctx.set_request_repaint_callback(|_| ());
        frames
    }

    pub(in crate::ui) fn lose_connection(&mut self) {
        let gone = Event::Disconnected("The server closed the connection".into());
        self.events.send(gone).expect("the client listens");
        self.client.steps(3);
        assert!(!self.app().connected());
    }

    /// Lets the requests on their way end, and draws what they answered.
    pub(in crate::ui) fn settle(&mut self) {
        self.client.wait(|app| app.voice.jobs.is_empty());
    }

    /// Whether the server was asked nothing since the last look, and is not being asked.
    pub(in crate::ui) fn asked_nothing(&mut self) -> bool {
        self.app().voice.jobs.is_empty() && self.server.paths().is_empty()
    }
}

/// How much the open microphone heard.
pub(in crate::ui) fn recorded(app: &App) -> Duration {
    match app.voice.dictation.as_ref().map(|it| &it.phase) {
        Some(Phase::Recording(recording)) => recording.length(),
        _ => Duration::ZERO,
    }
}

/// What the thread `id` holds while its agent asks: an `item`, for a request of this `kind`.
fn asking(id: &str, kind: &str, item: &Value) -> Value {
    let mut asked = json!({"id": "i", "threadId": id, "ordinal": 1, "status": "waiting",
        "title": "Asked", "startedAt": AT, "updatedAt": AT, "requestId": "r"});
    for (key, part) in item.as_object().expect("the item's fields") {
        asked[key] = part.clone();
    }
    let request = json!({"id": "r", "kind": kind, "status": "pending", "createdAt": AT,
        "responseCapability": {"type": "live"}});
    json!({"turnItems": [asked], "runtimeRequests": [request],
        "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": id,
            "sourceItemId": "i", "item": asked}]})
}

/// The project and its two threads, `more` of the first beside what is always there.
fn shell(more: &Value) -> Value {
    let row = |id: &str, title: &str| {
        json!({"id": id, "projectId": "p", "title": title, "createdAt": AT, "updatedAt": AT,
            "modelSelection": {"instanceId": "codex", "model": "gpt"},
            "runtimeMode": "full-access", "interactionMode": "default"})
    };
    let mut first = row("a", "Fix the parser");
    for (key, part) in more.as_object().expect("the row's fields") {
        first[key] = part.clone();
    }
    json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Parser", "workspaceRoot": "/fixture/parser"}],
        "threads": [first, row("b", "Write the docs")]}})
}

/// T3's catalogue in short, in its order.
pub(in crate::ui) fn catalogue(
    active: &str,
    installed: &[&str],
    arriving: &[(&str, &str, u64)],
) -> Vec<Value> {
    let models = [
        (
            ENGLISH_ONLY,
            "Parakeet Unified",
            "Fast and accurate English.",
            730_858_176_u64,
            &["en"][..],
            false,
        ),
        (
            PARAKEET,
            "Parakeet V3",
            "Fast, with 25 European languages.",
            739_508_576,
            &[
                "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv",
                "lt", "mt", "pl", "pt", "ro", "ru", "sk", "sl", "es", "sv", "uk",
            ],
            true,
        ),
        (
            TURBO,
            "Whisper Turbo",
            "Accurate, with 100 languages.",
            886_000_000,
            &[
                "en", "fr", "de", "ja", "zh", "es", "it", "ko", "pt", "ru", "ar",
            ],
            true,
        ),
        (
            "handy-computer/cohere-transcribe-03-2026-gguf",
            "Cohere Transcribe",
            "Accurate, one language at a time.",
            2_352_361_856,
            &["en", "fr", "de"],
            false,
        ),
        (
            SENSEVOICE,
            "SenseVoice",
            "Fast, for East Asian languages.",
            241_000_000,
            &["zh", "yue", "en", "ja", "ko"],
            true,
        ),
    ];
    // The last one is there only for the tests that name it.
    let named = active == SENSEVOICE || installed.contains(&SENSEVOICE);
    let models = models.into_iter().take(if named { 5 } else { 4 });
    let models = models.map(|(id, name, description, size, languages, detects)| {
        let on_its_way = arriving.iter().find(|(of, ..)| *of == id);
        let (state, downloaded) = match on_its_way {
            Some((_, state, downloaded)) => (*state, *downloaded),
            None if installed.contains(&id) => ("installed", 0),
            None => ("downloadable", 0),
        };
        json!({"id": id, "name": name, "description": description, "size": size,
            "languages": languages, "accuracy": 0.9, "speed": 0.9,
            "recommended": id == ENGLISH_ONLY, "supportsStreaming": false,
            "supportsLanguageDetection": detects, "supportsTranslation": id == TURBO,
            "active": id == active, "state": state, "downloaded": downloaded})
    });
    models.collect()
}
