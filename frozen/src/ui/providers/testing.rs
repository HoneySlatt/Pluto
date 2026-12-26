//! A client synced with a server that says what a test tells it: for the tests of the Providers
//! page and of the agents it lists.
use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::{Action, Connection, Event, Route};

const AT: &str = "2026-12-01T10:00:00.000Z";

/// What the server says of Grok's first agent once it runs it no more.
pub(crate) const RETIRED: &str = "The legacy Grok Build ACP integration was retired. You can read existing threads and start new work with Grok Build.";

/// That agent on T3 v0.1.17, whose server no longer has its driver.
pub(crate) fn retired(instance: &str) -> Value {
    json!({"instanceId": instance, "driver": "grok", "displayName": "Grok Build (legacy ACP)",
        "enabled": false, "installed": false, "status": "disabled", "models": [],
        "auth": {"status": "unknown"}, "availability": "unavailable",
        "unavailableReason": RETIRED, "message": RETIRED})
}

pub(crate) struct Client {
    pub harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Client {
    /// `settings` and `providers` as the server's config gives them; one thread, `t`, on
    /// `instance`, whose only turn is over.
    pub fn new(settings: Value, providers: Value, instance: &str) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(Vec2::new(1440.0, 900.0));
        let config = json!({"type": "snapshot", "config": {"settings": settings,
            "providers": providers, "environment": {"label": "Workshop"}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [{"id": "t", "projectId": "p", "title": "Review the notes",
                "createdAt": AT, "updatedAt": AT, "latestRunId": "r", "status": "idle",
                "activeProviderThreadId": "pt",
                "modelSelection": {"instanceId": instance, "model": "old-model"}}]}});
        let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
            "thread": {"id": "t", "projectId": "p", "title": "Review the notes",
                "activeProviderThreadId": "pt",
                "modelSelection": {"instanceId": instance, "model": "old-model"}},
            "providerThreads": [{"id": "pt", "appThreadId": "t", "providerInstanceId": instance,
                "nativeThreadRef": null}],
            "runs": [{"id": "r", "threadId": "t", "ordinal": 1, "status": "completed",
                "providerInstanceId": instance, "userMessageId": "m", "requestedAt": AT,
                "modelSelection": {"instanceId": instance, "model": "old-model"}}],
            "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": "t",
                "sourceItemId": "i", "item": {"id": "i", "threadId": "t", "runId": "r",
                    "status": "completed", "startedAt": AT, "updatedAt": AT, "messageId": "m",
                    "type": "user_message", "text": "Read the notes", "attachments": [],
                    "inputIntent": "turn_start"}},
                {"position": 1, "visibility": "local", "sourceThreadId": "t",
                "sourceItemId": "a", "item": {"id": "a", "threadId": "t", "runId": "r",
                    "status": "completed", "startedAt": AT, "updatedAt": AT, "messageId": "ma",
                    "type": "assistant_message", "text": "Three notes.", "streaming": false}}],
            "updatedAt": AT}});
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        let app = harness.state_mut();
        // On this machine, where nothing answers: a client that reconnects reaches no server.
        app.connect.server = "http://127.0.0.1:1".into();
        app.load_offline(&config, &shell).expect("the shell loads");
        app.use_connection_for_tests(connection);
        app.select_thread(Some("t".into()));
        app.load_offline_thread(&detail).expect("the thread loads");
        harness.run_steps(4);
        Self {
            harness,
            actions,
            events,
        }
    }

    /// The thread `t` on the retired agent, where messages may leave.
    pub fn on_retired_agent() -> Self {
        let codex = json!({"instanceId": "codex", "driver": "codex", "enabled": true,
            "installed": true, "status": "ready", "auth": {"status": "authenticated"},
            "models": [{"slug": "gpt-6", "name": "GPT-6", "isDefault": true}]});
        let mut client = Self::new(json!({}), json!([codex, retired("grok")]), "grok");
        client.harness.state_mut().allow_turn_starts();
        client.sent();
        client
    }

    /// What left for the server since the last look that starts a turn, or prepares one.
    pub fn turns(&mut self) -> Vec<String> {
        Self::turns_of(&self.sent())
    }

    /// The same, of what was looked at.
    pub fn turns_of(sent: &[Action]) -> Vec<String> {
        const STARTS: [&str; 11] = [
            "message.dispatch",
            "orchestration.launchThread",
            "thread.fork",
            "thread.create",
            "thread.runtime-mode.set",
            "thread.interaction-mode.set",
            "projects.mutate",
            "projects.writeFile",
            "queue.resume",
            "prepared-run.retry",
            "scheduledTasks.runNow",
        ];
        let sent = sent.iter().filter_map(|action| match action {
            Action::Dispatch(command) => command["type"].as_str().map(str::to_owned),
            Action::Request { method, .. } => Some((*method).to_owned()),
            _ => None,
        });
        sent.filter(|name| STARTS.contains(&name.as_str()))
            .collect()
    }

    /// The retired agent took nothing: its reason is said, and the thread `t` is still open.
    #[track_caller]
    pub fn assert_no_turn(&mut self) {
        self.harness.run_steps(2);
        assert_eq!(self.turns(), [""; 0]);
        let app = self.harness.state();
        assert_eq!(app.toasts.titles(), [RETIRED]);
        assert_eq!(app.selected.as_deref(), Some("t"), "another thread opened");
    }

    /// The connection drops.
    pub fn disconnect(&mut self) {
        let event = Event::Disconnected("The server went away.".into());
        self.events.send(event).expect("the client listens");
        self.harness.run_steps(3);
    }

    /// Another connection to the same server is open and synced.
    pub fn reconnect(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.harness
            .state_mut()
            .use_connection_for_tests(connection);
        self.actions = actions;
        self.events = events;
        self.harness.run_steps(3);
    }

    /// Another server is chosen, which happens to have the same settings and agents.
    pub fn change_server(&mut self) {
        let app = self.harness.state_mut();
        let config = app.state.config.clone();
        app.change_server();
        self.harness.run_steps(2);
        let app = self.harness.state_mut();
        app.connect.server = "http://127.0.0.1:2".into();
        app.forget_server();
        app.state.config = config;
        app.screen = crate::app::Screen::Main;
        self.reconnect();
    }

    /// Opens Settings → Providers on one instance.
    pub fn open_page(&mut self, instance: &str) {
        let app = self.harness.state_mut();
        app.open_settings_page(crate::ui::settings::PROVIDERS_PAGE);
        app.providers_selected = Some(instance.to_owned());
        self.harness.run_steps(4);
    }

    /// The server's word on its providers changes.
    pub fn providers(&mut self, providers: Value) {
        self.harness.state_mut().state.config["providers"] = providers;
        self.harness.run_steps(3);
    }

    /// The texts drawn last frame, with their place.
    pub fn texts(&self) -> Vec<(String, Rect)> {
        let shapes = &self.harness.output().shapes;
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    pub fn find(&self, wanted: &str) -> Option<Rect> {
        self.texts()
            .into_iter()
            .find(|(text, _)| text == wanted)
            .map(|(_, rect)| rect)
    }

    pub fn shows(&self, wanted: &str) -> bool {
        self.find(wanted).is_some()
    }

    #[track_caller]
    pub fn assert_shows(&self, wanted: &str) {
        assert!(self.shows(wanted), "no {wanted:?} in {:#?}", self.words());
    }

    #[track_caller]
    pub fn assert_hides(&self, unwanted: &str) {
        assert!(!self.shows(unwanted), "{unwanted:?} is shown");
    }

    fn words(&self) -> Vec<String> {
        self.texts().into_iter().map(|(text, _)| text).collect()
    }

    /// Clicks the text drawn as `label`.
    #[track_caller]
    pub fn click(&mut self, label: &str) {
        let Some(rect) = self.find(label) else {
            panic!("no {label:?} in {:#?}", self.words());
        };
        self.click_at(rect.center());
    }

    pub fn click_at(&mut self, pos: Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.run_steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        self.harness.run_steps(3);
    }

    pub fn paste(&mut self, text: &str) {
        self.harness.event(egui::Event::Paste(text.to_owned()));
        self.harness.run_steps(2);
    }

    /// Types `text` in the field shown as `label`, and leaves it there long enough for egui to
    /// make it something that can be undone to.
    #[track_caller]
    pub fn type_in(&mut self, label: &str, text: &str) {
        self.click(label);
        self.paste(text);
        self.harness.run_steps(12);
    }

    /// A key pressed and let go.
    pub fn press(&mut self, modifiers: egui::Modifiers, key: egui::Key) {
        self.harness.key_press_modifiers(modifiers, key);
        self.harness.run_steps(3);
    }

    /// The server tells its settings, as it does after each change of them.
    pub fn settings(&mut self, settings: Value) {
        let changed = json!({"type": "settingsUpdated", "payload": {"settings": settings}});
        self.events
            .send(Event::Data(Route::Config, changed))
            .expect("the client listens");
        self.harness.run_steps(3);
    }

    /// The server ends the request or the stream of `key` with `cause`, as it encodes one.
    pub fn fail(&mut self, key: &str, cause: Value) {
        let exit = json!({"_tag": "Failure", "cause": [cause]});
        self.answer(key, Err(crate::protocol::remote_error(&exit)));
    }

    /// What the client sent since the last look. Not the favicons' requests: what is known of those
    /// is the whole process's, and so depends on the tests that run beside this one.
    pub fn sent(&mut self) -> Vec<Action> {
        let favicon = |action: &Action| matches!(action, Action::Request { key, .. } if key.starts_with("favicon:"));
        let sent = self.actions.try_iter();
        sent.filter(|action| !favicon(action)).collect()
    }

    /// The server's answer to the request or the stream of `key`.
    pub fn answer(&mut self, key: &str, result: Result<Value, String>) {
        let route = Route::Rpc(key.to_owned());
        let event = match result {
            Ok(value) => Event::Data(route, value),
            Err(error) => Event::Failed(route, error),
        };
        self.events.send(event).expect("the client listens");
        self.harness.run_steps(3);
    }
}
