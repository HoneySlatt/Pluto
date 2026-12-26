//! The client on a settings page, before a server that answers what a test says.

use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::app::{App, LOST_OFFERS_ANOTHER};
use crate::protocol::{Action, Connection, Event, Route};

/// What the client sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    Request(&'static str, String, Value),
    Stream(&'static str, String, Value),
    /// A stream whose values nobody reads, and for how long.
    Hold(&'static str, String, Duration),
    Stop(String),
}

pub struct Client {
    pub harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
    /// Of the keys of the page under test.
    prefix: &'static str,
}

impl Client {
    /// The client in a window of `size`, connected, with `permissions` once the server said them,
    /// and no settings open. `prefix` begins the keys of the page under test.
    pub fn new(prefix: &'static str, size: Vec2, permissions: Option<&[&str]>) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(size);
        let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [],
            "availableEditors": ["zed"],
            "observability": {"logsDirectoryPath": "/srv/state/logs"},
            "environment": {"environmentId": "e", "label": "Workshop"}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [], "threads": []}});
        let app = harness.state_mut();
        app.load_offline(&config, &shell).expect("the shell loads");
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        harness.state_mut().use_connection_for_tests(connection);
        // The harness would else let a quarter of a second go by at each frame.
        harness.input_mut().time = Some(0.0);
        let mut client = Self {
            harness,
            actions,
            events,
            prefix,
        };
        if let Some(permissions) = permissions {
            let session = json!({"authenticated": true, "permissions": permissions});
            client.answer("auth-session", Ok(session));
        }
        client.steps(2);
        client
    }

    pub fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    pub fn open(&mut self, page: usize) {
        self.app().open_settings_page(page);
        self.steps(3);
    }

    /// What was sent under the page's keys since the last look.
    pub fn sent(&mut self) -> Vec<Sent> {
        let sent = self.actions.try_iter().filter_map(|action| match action {
            Action::Request {
                key,
                method,
                payload,
            } => Some((key.clone(), Sent::Request(method, key, payload))),
            Action::Stream {
                key,
                method,
                payload,
            } => Some((key.clone(), Sent::Stream(method, key, payload))),
            Action::Hold {
                key, method, lease, ..
            } => Some((key.clone(), Sent::Hold(method, key, lease))),
            Action::StopStream(key) => Some((key.clone(), Sent::Stop(key))),
            _ => None,
        });
        sent.filter(|(key, _)| key.starts_with(self.prefix))
            .map(|(_, sent)| sent)
            .collect()
    }

    /// The commands sent since the last look, whatever the page under test. What else was sent is
    /// lost.
    pub fn commands(&mut self) -> Vec<Value> {
        let sent = self.actions.try_iter().filter_map(|action| match action {
            Action::Dispatch(command) => Some(command),
            _ => None,
        });
        sent.collect()
    }

    pub fn answer(&mut self, key: &str, result: Result<Value, &str>) {
        let route = Route::Rpc(key.to_owned());
        self.receive(match result {
            Ok(value) => Event::Data(route, value),
            Err(error) => Event::Failed(route, error.to_owned()),
        });
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.steps(3);
    }

    pub fn lose_connection(&mut self) {
        self.receive(Event::Disconnected(
            "The server closed the connection".into(),
        ));
        self.server_stays_lost();
    }

    /// The server is lost, with nothing more to happen to it. Its next tries, and the words on how
    /// long it has been lost, are planned by the machine's clock, whatever time the test counts: a
    /// slow machine had one fall due while a page was watched at rest.
    pub fn server_stays_lost(&mut self) {
        assert!(!self.harness.state().connected());
        let link = &mut self.app().link;
        link.set_network(None);
        link.lose_earlier(LOST_OFFERS_ANOTHER);
        self.steps(1);
    }

    pub fn reconnect(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.app().use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
        self.steps(3);
    }

    /// Draws until `done`, for what a thread of the client's does.
    pub fn wait(&mut self, done: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(self.harness.state()) {
            assert!(Instant::now() < deadline, "{:?}", self.texts());
            std::thread::sleep(Duration::from_millis(2));
            self.steps(1);
        }
        self.steps(2);
    }

    /// The clock goes on by `seconds`.
    pub fn pass(&mut self, seconds: f64) {
        let now = self.harness.ctx.input(|i| i.time);
        self.harness.input_mut().time = Some(now + seconds);
        self.steps(3);
    }

    /// The time to read what just came: what asks something takes no press before
    /// (`request_wait.rs`).
    pub fn read(&mut self) {
        self.pass(crate::ui::request_wait::WAIT);
    }

    /// Draws `count` frames, at 60 a second.
    pub fn steps(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(1.0 / 60.0);
        }
    }

    /// One frame, `seconds` after the last. Returns when the client asks for the next.
    pub fn frame(&mut self, seconds: f64) -> Duration {
        let now = self.harness.input_mut().time.unwrap_or_default();
        self.harness.input_mut().time = Some(now + seconds);
        self.harness.run_steps(1);
        let windows = &self.harness.output().viewport_output;
        windows[&egui::ViewportId::ROOT].repaint_delay
    }

    /// How long the client would go without drawing, once nothing happens to it. The first second
    /// is another's: the drafts are saved then, by the machine's clock.
    pub fn rest(&mut self) -> Duration {
        self.steps(60);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let rest = self.frame(0.0);
            if rest > Duration::from_secs(1) || Instant::now() > deadline {
                return rest;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The text on screen, from the top down.
    pub fn texts(&self) -> Vec<(String, Rect)> {
        let shapes = &self.harness.output().shapes;
        let texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            _ => None,
        });
        texts.filter(|(text, _)| !text.is_empty()).collect()
    }

    pub fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text == wanted)
    }

    /// Whether `part` is anywhere in what is shown.
    pub fn mentions(&self, part: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(part))
    }

    pub fn toasts(&self) -> Vec<String> {
        let titles = self.harness.state().toasts.titles();
        titles.into_iter().map(str::to_owned).collect()
    }

    pub fn click_at(&mut self, pos: Pos2) -> Option<String> {
        let window = self.harness.ctx.content_rect();
        assert!(window.contains(pos), "{pos:?} is out of the window");
        self.harness.event(egui::Event::PointerMoved(pos));
        self.steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        let mut copied = None;
        for _ in 0..4 {
            self.steps(1);
            let commands = &self.harness.output().platform_output.commands;
            copied = commands
                .iter()
                .fold(copied, |copied, command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => copied,
                });
        }
        copied
    }

    /// Clicks the words `label`, the last drawn: a dialog's come after the page's. Returns what
    /// this put on the clipboard.
    pub fn click(&mut self, label: &str) -> Option<String> {
        let texts = self.texts();
        let found = texts.iter().rfind(|(text, _)| text == label);
        let (_, rect) = found.unwrap_or_else(|| panic!("no {label}: {texts:?}"));
        self.click_at(rect.center())
    }

    /// Clicks what a screen reader calls `name`.
    pub fn click_named(&mut self, name: &str) -> Option<String> {
        let rect = self.named(name).rect();
        self.click_at(rect.center())
    }

    /// What a screen reader calls `name`, the last drawn: a dialog's come after the page's.
    pub fn named<'a>(&'a self, name: &'a str) -> egui_kittest::Node<'a> {
        let found = self.harness.query_all_by_label(name).last();
        found.unwrap_or_else(|| panic!("nothing is called {name}"))
    }

    pub fn has_named(&self, name: &str) -> bool {
        self.harness.query_by_label(name).is_some()
    }

    pub fn type_text(&mut self, text: &str) {
        self.harness.event(egui::Event::Text(text.to_owned()));
        self.steps(2);
    }

    pub fn press(&mut self, key: Key) {
        self.harness.key_press(key);
        self.steps(2);
    }

    /// What a screen reader calls the control that has the keyboard.
    pub fn focused(&self) -> Option<String> {
        let mut found = self.harness.query_all_by(|node| node.is_focused());
        found.next()?.accesskit_node().label()
    }

    /// The controls that `count` Tabs lead to, one after the other, each with a ring around it.
    pub fn tabs(&mut self, count: usize) -> Vec<String> {
        let mut reached = Vec::new();
        for _ in 0..count {
            self.press(Key::Tab);
            // What comes into view does as the next frames are drawn.
            self.steps(2);
            self.ring();
            reached.push(self.focused().unwrap_or_default());
        }
        reached
    }

    /// The ring that shows which control has the keyboard. Only one does.
    pub fn ring(&self) -> Rect {
        let shapes = &self.harness.output().shapes;
        let rings = shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape)
                if shape.stroke == egui::Stroke::new(2.0, crate::theme::primary()) =>
            {
                Some((shape.rect, clipped.clip_rect))
            }
            _ => None,
        });
        let rings: Vec<_> = rings.collect();
        let [(ring, clip)] = rings[..] else {
            panic!("{rings:?} around {:?}", self.focused())
        };
        // Whole, or cut by less than its own width.
        assert!(clip.expand(3.0).contains_rect(ring), "{ring:?} in {clip:?}");
        ring
    }

    /// Saves a picture of the window in the folder that `PLUTO_SETTINGS_SNAPSHOT_DIR` names, for
    /// whoever wants to look at it. No two widgets may have one id: egui then paints a warning
    /// over them, and they would take each other's clicks.
    pub fn picture(&mut self, name: &str) {
        self.harness.event(egui::Event::PointerGone);
        self.steps(2);
        assert!(!self.mentions("widget ID"), "{name}: {:?}", self.texts());
        let Ok(folder) = std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR") else {
            return;
        };
        let width = self.harness.ctx.content_rect().width();
        let file = std::path::Path::new(&folder).join(format!("{name}-{width}.png"));
        let picture = self.harness.render().expect("the picture");
        picture.save(file).expect("the file");
    }
}
