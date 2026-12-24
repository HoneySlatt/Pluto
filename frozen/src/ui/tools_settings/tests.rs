//! The page and its dialogs, against a server that answers what the tests say.

use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Key, Modifiers, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::protocol::{Action, Connection, Event, Route};
use crate::theme;

const LIST: &str = "mcpGateway.servers";
const FIND: &str = "tools.agentMcpServers";
const WRITE_SETTINGS: &str = "server.updateSettings";
const SIGN_IN: &str = "mcpGateway.signIn.start";
const COMPLETE: &str = "mcpGateway.signIn.complete";
const SIGN_OUT: &str = "mcpGateway.signOut";
const AT: &str = "2026-12-01T10:00:00.000Z";
const PAGE: &str = "https://auth.example.com/authorize?state=1";
const LANDED: &str = "http://localhost:4100/callback?code=abc";
const SECRET: &str = "s3cret-Value";

fn http(url: &str) -> Value {
    json!({"enabled": true, "transport": {"type": "http", "url": url, "headers": []}})
}

/// One server of each kind that the list tells apart.
fn servers() -> Value {
    json!({
        "docs": http("https://docs.example.com/mcp"),
        "linear": http("https://mcp.linear.example/mcp"),
        "github": {"enabled": true, "transport": {"type": "http",
            "url": "https://api.github.example/mcp", "headers": [{"name": "Authorization",
                "value": "", "sensitive": true, "valueRedacted": true}]}},
        "files": {"enabled": true, "transport": {"type": "stdio", "command": "npx",
            "args": ["-y", "@example/files", "/srv/shared notes"], "env": [
                {"name": "API_KEY", "value": "", "sensitive": true, "valueRedacted": true},
                {"name": "LOG", "value": "debug", "sensitive": false}]}},
        "search": {"enabled": false, "transport": {"type": "http",
            "url": "https://search.example.com/mcp", "headers": []}},
        "beam": {"enabled": true, "transport": {"type": "ws", "url": "wss://beam.example/mcp"}},
        "tracker": {"enabled": true, "timeout": 30, "transport": {"type": "http",
            "url": "https://tracker.example.com/mcp", "headers": []}},
    })
}

/// What the gateway says of them.
fn states() -> Value {
    let state = |name: &str, sign_in: &str, unavailable: Value| json!({"name": name, "summary": "", "signIn": sign_in, "unavailable": unavailable});
    json!({"servers": [
        state("docs", "signed-in", Value::Null),
        state("linear", "signed-out", Value::Null),
        state("github", "no-sign-in", Value::Null),
        state("files", "no-sign-in", "runs-locally".into()),
        state("search", "no-sign-in", "turned-off".into()),
        state("tracker", "unreachable", Value::Null),
    ]})
}

fn settings() -> Value {
    json!({"mcpServers": servers(), "mcpGatewayEnabled": true, "disabledAgentMcpServers": [],
        "codexMcpToolApprovals": []})
}

/// `settings` with some of its fields replaced.
fn settings_with(fields: Value) -> Value {
    let mut settings = settings();
    for (key, value) in fields.as_object().expect("the settings' fields") {
        settings[key] = value.clone();
    }
    settings
}

/// The servers of the agents' own configs.
fn found() -> Value {
    let source = |agent: &str, driver: &str, file: &str| {
        json!({"agent": agent, "driver": driver, "file": file, "project": null,
            "disabled": false})
    };
    let claude = source("Claude", "claudeAgent", "~/.claude.json");
    let codex = source("Codex", "codex", "~/.codex/config.toml");
    json!({"servers": [
        {"name": "Docs", "dropped": [], "transport":
            {"type": "http", "url": "https://docs.example.com/mcp", "headers": []},
            "sources": [claude]},
        {"name": "Weather Station", "dropped": ["cwd"], "transport":
            {"type": "stdio", "command": "uvx", "args": ["weather"], "env": [
                {"name": "TOKEN", "value": "", "sensitive": true}]},
            "sources": [claude, codex]},
        {"name": "events", "dropped": [], "unsupported": "sse", "sources": [codex]},
    ]})
}

/// The Tools page, before a server that answers what the test says.
struct Client {
    harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Client {
    /// The page as it opens, its first question not answered yet, in a window that holds it whole.
    fn new(settings: Value) -> Self {
        Self::with(Vec2::new(1440.0, 1400.0), settings, json!([]))
    }

    fn with(size: Vec2, settings: Value, providers: Value) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(size);
        load(harness.state_mut(), &settings, &providers);
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        harness.state_mut().use_connection_for_tests(connection);
        harness.state_mut().open_settings_page(TOOLS_PAGE);
        harness.run_steps(4);
        Self {
            harness,
            actions,
            events,
        }
    }

    /// The page with the state of its servers.
    fn answered(settings: Value) -> Self {
        let mut client = Self::new(settings);
        client.answer_list(states());
        client
    }

    fn answer_list(&mut self, states: Value) {
        let (key, _) = self.request(LIST);
        self.answer(&key, Ok(states));
    }

    /// The page's requests since the last look: method, key and payload.
    fn requests(&mut self) -> Vec<(&'static str, String, Value)> {
        let sent = self.actions.try_iter().filter_map(|action| match action {
            Action::Request {
                key,
                method,
                payload,
            } if key.starts_with(KEY) => Some((method, key, payload)),
            _ => None,
        });
        sent.collect()
    }

    /// The only one, of `method`: its key and payload.
    fn request(&mut self, method: &str) -> (String, Value) {
        let mut sent = self.requests();
        assert_eq!(sent.len(), 1, "{method}: {sent:?}");
        let (sent_method, key, payload) = sent.remove(0);
        assert_eq!(sent_method, method);
        (key, payload)
    }

    /// The patch of the only request, a write of the settings.
    fn patch(&mut self) -> (String, Value) {
        let (key, mut payload) = self.request(WRITE_SETTINGS);
        (key, payload["patch"].take())
    }

    fn answer(&mut self, key: &str, result: Result<Value, String>) {
        let route = Route::Rpc(key.to_owned());
        self.receive(match result {
            Ok(value) => Event::Data(route, value),
            Err(error) => Event::Failed(route, error),
        });
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.harness.run_steps(3);
    }

    /// The server's settings change, whoever wrote them.
    fn settings_become(&mut self, settings: &Value) {
        let changed = json!({"type": "settingsUpdated", "payload": {"settings": settings}});
        self.receive(Event::Data(Route::Config, changed));
    }

    fn lose_connection(&mut self) {
        self.receive(Event::Disconnected(
            "The server closed the connection".into(),
        ));
        assert!(!self.harness.state().connected());
    }

    fn reconnect(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.harness
            .state_mut()
            .use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
        self.harness.run_steps(3);
    }

    /// The text on screen, from the top down.
    fn texts(&self) -> Vec<(String, Rect)> {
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

    /// The layout of the text `wanted`, the last drawn.
    fn galley(&self, wanted: &str) -> std::sync::Arc<egui::Galley> {
        let shapes = &self.harness.output().shapes;
        let found = shapes
            .iter()
            .rev()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == wanted => {
                    Some(text.galley.clone())
                }
                _ => None,
            });
        found.unwrap_or_else(|| panic!("no {wanted}: {:?}", self.texts()))
    }

    fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text == wanted)
    }

    /// Whether `part` is anywhere in what is shown.
    fn mentions(&self, part: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(part))
    }

    fn find(&self, wanted: &str) -> Rect {
        let texts = self.texts();
        let found = texts.iter().find(|(text, _)| text == wanted);
        found.unwrap_or_else(|| panic!("no {wanted}: {texts:?}")).1
    }

    /// The words on the line of `name` in the list, from left to right.
    fn line(&self, name: &str) -> Vec<String> {
        let middle = self.find(name).center().y;
        let mut words = self.texts();
        words.retain(|(_, rect)| (rect.center().y - middle).abs() < 6.0 && rect.left() > 255.0);
        words.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        words.into_iter().map(|(text, _)| text).collect()
    }

    fn click_at(&mut self, pos: Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.run_steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        self.harness.run_steps(3);
    }

    /// Clicks the words `label`, the last drawn: a dialog's come after the page's.
    fn click(&mut self, label: &str) {
        let texts = self.texts();
        let found = texts.iter().rfind(|(text, _)| text == label);
        let (_, rect) = found.unwrap_or_else(|| panic!("no {label}: {texts:?}"));
        self.click_at(rect.center());
    }

    /// Clicks the words `label` on the line of `name`.
    fn click_on_line(&mut self, name: &str, label: &str) {
        let middle = self.find(name).center().y;
        let texts = self.texts();
        // In a narrow page the controls stand by the middle of a few lines.
        let found = texts
            .iter()
            .find(|(text, rect)| text == label && (rect.center().y - middle).abs() < 20.0);
        let (_, rect) = found.unwrap_or_else(|| panic!("no {label} by {name}: {texts:?}"));
        self.click_at(rect.center());
    }

    /// Clicks the icon that a screen reader calls `name`.
    fn click_icon(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.harness.run_steps(3);
    }

    fn has_icon(&self, name: &str) -> bool {
        self.harness.query_by_label(name).is_some()
    }

    /// Clicks the switch at the end of the line of `name`.
    fn click_switch(&mut self, name: &str) {
        let middle = self.find(name).center().y;
        let main = self.harness.ctx.content_rect().width() - theme::SIDEBAR_WIDTH;
        let card = 848.0_f32.min(main - 40.0);
        let right = theme::SIDEBAR_WIDTH + main / 2.0 + card / 2.0;
        self.click_at(Pos2::new(right - 16.0 - 15.0, middle));
    }

    /// Types `text` in the field under the label `name`, in place of what it holds.
    fn fill(&mut self, name: &str, text: &str) {
        let label = self.find(name);
        self.fill_at(Pos2::new(label.left() + 60.0, label.top() + 40.0), text);
    }

    /// Types `text` in the last field whose `hint` shows.
    fn fill_hint(&mut self, hint: &str, text: &str) {
        let texts = self.texts();
        let found = texts.iter().rfind(|(text, _)| text == hint);
        let (_, rect) = found.unwrap_or_else(|| panic!("no {hint}: {texts:?}"));
        self.fill_at(rect.center(), text);
    }

    /// Takes back the last typing in the field that has the keyboard.
    fn undo(&mut self) {
        self.harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        self.harness.run_steps(2);
    }

    fn fill_at(&mut self, pos: Pos2, text: &str) {
        self.click_at(pos);
        self.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.harness.run_steps(1);
        self.harness.key_press(Key::Backspace);
        if !text.is_empty() {
            self.harness.event(egui::Event::Text(text.to_owned()));
        }
        self.harness.run_steps(3);
    }

    fn toasts(&self) -> Vec<&str> {
        self.harness.state().toasts.titles()
    }

    fn dialog_open(&self) -> bool {
        self.harness.state().tools.dialog_open()
    }

    fn form(&self) -> &dialogs::ServerDialog {
        match &self.harness.state().tools.dialog {
            Some(Dialog::Server(form)) => form,
            _ => panic!("no form is open"),
        }
    }
}

/// The settings and the projects, as a server would send them.
fn load(app: &mut App, settings: &Value, providers: &Value) {
    let config = json!({"type": "snapshot", "config": {"settings": settings,
        "providers": providers, "environment": {"environmentId": "e", "label": "Workshop",
            "capabilities": {"agentMcpServerUpdates": true}}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": [{"id": "t", "projectId": "p", "title": "Review the notes",
            "createdAt": AT, "updatedAt": AT,
            "modelSelection": {"instanceId": "codex", "model": "gpt-5"}}]}});
    app.load_offline(&config, &shell).expect("the shell loads");
}

/// The pictures of the page and of a dialog, for whoever wants to look at them.
#[test]
fn the_page_and_its_dialogs_are_drawn_at_every_width() {
    let folder = std::env::var("PLUTO_TOOLS_SNAPSHOT_DIR").ok();
    let failing = json!([{"instanceId": "codex", "driver": "codex", "displayName": "Codex",
        "enabled": true, "status": "ready", "models": [], "mcpStartupFailures": [
            {"name": "linear", "definedBy": "settings", "canDisable": false,
                "signIn": {"threadId": "t", "providerThreadId": "pt"}}]}]);
    let settings = settings_with(json!({
        "disabledAgentMcpServers": ["old-notes"],
        "codexMcpToolApprovals": [{"instanceId": "codex", "projectId": "p",
            "tool": "schedule_task"}],
    }));
    for width in [1440.0, 900.0] {
        let save = |client: &mut Client, name: &str| {
            let Some(folder) = &folder else {
                return;
            };
            // The hover of the last click.
            client.harness.event(egui::Event::PointerGone);
            client.harness.run_steps(2);
            let picture = client.harness.render().expect("the picture");
            let file = std::path::Path::new(folder).join(format!("{name}-{width}.png"));
            picture.save(file).expect("the file");
        };
        let size = Vec2::new(width, 1700.0);
        let mut client = Client::with(size, settings.clone(), failing.clone());
        client.answer_list(states());
        client.click("Look");
        let (key, _) = client.request(FIND);
        client.answer(&key, Ok(found()));
        assert!(client.shows("Weather Station"), "{:?}", client.texts());
        // egui paints a warning over two widgets of one id: they would take each other's clicks.
        assert!(!client.mentions("widget ID"), "{:?}", client.texts());
        save(&mut client, "page");

        let size = Vec2::new(width, 900.0);
        let mut client = Client::with(size, settings.clone(), json!([]));
        client.answer_list(states());
        client.click_icon("Edit files");
        assert!(client.shows("Edit files"), "{:?}", client.texts());
        save(&mut client, "edit-command");
        client.click("Cancel");
        client.click("Add server");
        client.click("URL");
        client.click("Manual");
        client.click("Add header");
        client.click("Add server");
        assert!(
            client.mentions("Use lowercase letters"),
            "{:?}",
            client.texts()
        );
        assert!(!client.mentions("widget ID"), "{:?}", client.texts());
        save(&mut client, "add-address");
        client.click("Cancel");
        client.click_icon("Remove docs from Pluto");
        assert!(client.shows("Remove docs?"), "{:?}", client.texts());
        save(&mut client, "remove");
        client.click("Cancel");
        client.click_on_line("linear", "Sign in");
        let (key, _) = client.request(SIGN_IN);
        client.answer(
            &key,
            Ok(json!({"authorizationUrl": PAGE, "signedInAt": null})),
        );
        assert!(client.shows("Open sign-in page"), "{:?}", client.texts());
        save(&mut client, "sign-in");
        client.click("Cancel");

        // A long name, while its removal is under way.
        let owner = dialogs::Owner::Environment;
        let name = format!("team-{}-production", "x".repeat(32));
        client.harness.state_mut().ask_to_remove(name, owner);
        client.harness.run_steps(3);
        client.click("Remove");
        save(&mut client, "remove-long");
    }
}

// The list, its switches, and a project's.

#[test]
fn the_list_tells_the_state_of_every_server() {
    let mut client = Client::new(settings());
    // The settings give the servers at once, and the gateway says the rest.
    let docs = "https://docs.example.com/mcp";
    assert_eq!(client.line("docs"), ["docs", docs, "Checking\u{2026}"]);
    let (key, input) = client.request(LIST);
    assert_eq!(input, json!({}));
    client.answer(&key, Ok(states()));
    for (name, words) in [
        ("docs", &[docs, "Sign out"][..]),
        ("linear", &["https://mcp.linear.example/mcp", "Sign in"]),
        (
            "tracker",
            &[
                "https://tracker.example.com/mcp",
                "Unreachable",
                "Check again",
            ],
        ),
        ("beam", &["wss://beam.example/mcp", "Unknown transport"]),
        (
            "files",
            &["npx -y @example/files /srv/shared notes", "Local"],
        ),
        (
            "github",
            &["https://api.github.example/mcp", "Uses headers"],
        ),
        ("search", &["https://search.example.com/mcp", "Turned off"]),
    ] {
        assert_eq!(client.line(name)[1..], *words, "{name}");
    }
    let tops = [
        "Signed in",
        "docs",
        "Needs sign-in",
        "linear",
        "Other servers",
        "tracker",
    ]
    .map(|text| client.find(text).top());
    assert!(tops.is_sorted(), "{tops:?}");

    // Nothing asks again while nothing changes.
    client.harness.run_steps(40);
    assert_eq!(client.requests(), Vec::new());
    client.click("Check again");
    client.request(LIST);
}

#[test]
fn a_list_that_cannot_be_checked_still_lists_and_says_why() {
    let mut client = Client::new(settings());
    let (key, _) = client.request(LIST);
    client.answer(&key, Err("The gateway is not running.".into()));
    assert!(client.shows("Couldn't check your MCP servers"));
    assert!(client.shows("The gateway is not running."));
    assert!(client.line("docs").contains(&"Not checked".to_owned()));
    client.click("Try again");
    client.answer_list(states());
    assert!(!client.shows("Couldn't check your MCP servers"));

    // An answer of a later server, or a malformed one, takes nothing away.
    client.click("Check again");
    client.answer_list(json!({"servers": [{"name": "docs", "signIn": "expired"}, 3, {}]}));
    assert!(client.line("docs").contains(&"Unknown state".to_owned()));
    assert!(client.line("linear").contains(&"Not checked".to_owned()));
}

#[test]
fn settings_that_are_empty_or_malformed_are_listed_as_they_are() {
    let mut client = Client::new(settings_with(json!({"mcpServers": {}})));
    client.answer_list(json!({"servers": []}));
    assert!(client.shows("No MCP servers"), "{:?}", client.texts());

    let odd = json!({"bare": {}, "nothing": null, "number": 3, "half": {"transport": {}}});
    let mut client = Client::new(json!({"mcpServers": odd}));
    client.answer_list(json!({}));
    for name in ["bare", "nothing", "number", "half"] {
        assert_eq!(client.line(name), [name, "Unknown transport"]);
    }
}

#[test]
fn a_switch_writes_its_server_alone_and_a_refusal_leaves_it() {
    let mut client = Client::answered(settings());
    client.click_switch("files");
    let (key, patch) = client.patch();
    let mut files = servers()["files"].take();
    files["enabled"] = false.into();
    assert_eq!(patch, json!({"mcpServers": {"files": files}}));
    // One change at a time for a server.
    client.click_switch("files");
    assert_eq!(client.requests(), Vec::new());

    client.answer(&key, Err("The disk is full.".into()));
    assert_eq!(client.toasts(), ["Couldn't turn files off"]);
    assert!(client.shows("The disk is full."), "{:?}", client.texts());
    assert!(client.line("files").contains(&"Local".to_owned()));

    // Turned off by another client: the list follows, and asks for the states again.
    let mut changed = settings();
    changed["mcpServers"]["files"]["enabled"] = false.into();
    client.settings_become(&changed);
    assert!(client.line("files").contains(&"Turned off".to_owned()));
    client.request(LIST);
}

#[test]
fn what_it_does_not_know_goes_back_as_it_came() {
    let mut client = Client::answered(settings());
    // An unknown transport cannot be edited, only turned off or removed.
    assert!(client.has_icon("Edit docs") && !client.has_icon("Edit beam"));
    client.click_switch("beam");
    let (key, patch) = client.patch();
    let beam = json!({"enabled": false, "transport": {"type": "ws",
        "url": "wss://beam.example/mcp"}});
    assert_eq!(patch, json!({"mcpServers": {"beam": beam}}));
    client.answer(&key, Ok(json!({})));
    client.answer_list(states());
    client.click_icon("Remove beam from Pluto");
    client.click("Remove");
    let (_, patch) = client.patch();
    assert_eq!(patch, json!({"mcpServers": {"beam": null}}));

    // An unknown field is told in the list and in the form, and a save keeps it.
    let mut client = Client::answered(settings());
    let told = "Settings this version of Pluto doesn't know, kept as they are: timeout";
    assert!(client.shows(told));
    client.click_switch("tracker");
    let (key, patch) = client.patch();
    let mut off = servers()["tracker"].take();
    off["enabled"] = false.into();
    assert_eq!(patch, json!({"mcpServers": {"tracker": off}}));
    client.answer(&key, Err("Not now.".into()));
    client.click_icon("Edit tracker");
    assert!(client.mentions("saving leaves them as they are: timeout"));
    client.click("Add header");
    client.fill_hint("Authorization", "X-Team");
    client.fill_hint("Value", "blue");
    client.click("Secret");
    client.click("Save");
    let (_, patch) = client.patch();
    let mut tracker = servers()["tracker"].take();
    tracker["transport"]["headers"] =
        json!([{"name": "X-Team", "value": "blue", "sensitive": false}]);
    assert_eq!(patch, json!({"mcpServers": {"tracker": tracker}}));
}

/// A reference to a secret kept elsewhere, and lists of another shape than this version's.
#[test]
fn a_value_it_cannot_read_is_named_and_kept() {
    let reference = json!({"source": "op", "reference": "team/token"});
    let mut servers = servers();
    let variable = json!({"name": "TOKEN", "value": reference, "sensitive": true});
    servers["files"]["transport"]["env"] = json!([variable]);
    let mut client = Client::answered(settings_with(json!({"mcpServers": servers})));
    let told = "Settings this version of Pluto doesn't know, kept as they are: value of TOKEN";
    assert!(client.shows(told), "{:?}", client.texts());
    client.click_icon("Edit files");
    assert!(client.shows("Kept as it is. Type to replace it."));
    assert!(client.mentions("saving leaves them as they are: value of TOKEN"));
    // It stays a secret, and a rename does not lose it.
    client.click("Secret");
    client.fill_hint("TOKEN", "KEY");
    client.click("Save");
    let (_, patch) = client.patch();
    let mut files = servers["files"].clone();
    files["transport"]["env"][0]["name"] = "KEY".into();
    assert_eq!(patch, json!({"mcpServers": {"files": files}}));

    servers["files"]["transport"]["env"] = json!({"TOKEN": "a"});
    servers["files"]["transport"]["args"] = json!([{"from": "a"}]);
    let mut client = Client::answered(settings_with(json!({"mcpServers": servers})));
    client.click_icon("Edit files");
    client.click("Add variable");
    assert!(!client.shows("API_KEY"), "added to a list it cannot read");
    client.fill_hint("npx", "bunx");
    client.click("Save");
    let (_, patch) = client.patch();
    let mut files = servers["files"].clone();
    files["transport"]["command"] = "bunx".into();
    assert_eq!(patch, json!({"mcpServers": {"files": files}}));
}

#[test]
fn a_project_has_its_switches_and_servers_beside_the_environment_s() {
    let own = json!({"docs": http("https://wiki.example.com/docs"), "linear": {"enabled": false},
        "wiki": http("https://wiki.example.com/mcp")});
    let overrides = json!({"p": {"defaultAutoPull": true, "mcpServers": own}});
    let mut client = Client::answered(settings_with(
        json!({"projectSettingsOverrides": overrides}),
    ));
    assert!(!client.shows("This project's servers"));
    client.harness.state_mut().settings_scope.project = Some("p".into());
    client.harness.run_steps(3);
    let (key, input) = client.request(LIST);
    assert_eq!(input, json!({"projectId": "p"}));

    // An older server ignores the project, and answers with the environment's servers: that "docs"
    // is signed in there says nothing of the project's own.
    client.answer(&key, Ok(states()));
    assert!(client.shows("This project's servers"));
    assert!(client.line("wiki").contains(&"Not checked".to_owned()));
    let own_docs = client.line("https://wiki.example.com/docs");
    assert!(own_docs.contains(&"Not checked".to_owned()), "{own_docs:?}");
    assert!(!own_docs.contains(&"Sign out".to_owned()), "{own_docs:?}");
    client.click_icon("Remove wiki from Pluto");
    assert!(client.shows("/fixture/demo"));
    client.click("Cancel");
    client.harness.state_mut().tools.check_again();
    client.harness.run_steps(2);
    let keys: Vec<String> = client
        .requests()
        .into_iter()
        .map(|(_, key, _)| key)
        .collect();
    client.answer(&keys[0], Ok(states()));
    let states = json!({"projectId": "p", "servers": [{"name": "wiki", "signIn": "signed-out"}]});
    client.answer(&keys[1], Ok(states));

    // The environment's: a switch of the project's own, and one that the project replaces.
    assert!(client.line("linear").contains(&"Off here".to_owned()));
    assert!(client.mentions("Replaced"));
    assert!(client.mentions("These servers apply to the whole environment"));
    assert!(!client.has_icon("Edit linear"));
    client.click("Add server");
    assert!(!client.dialog_open());
    client.click_switch("files");
    let (key, patch) = client.patch();
    let mut written = overrides["p"].clone();
    written["mcpServers"]["files"] = json!({"enabled": false});
    assert_eq!(patch, json!({"projectSettingsOverrides": {"p": written}}));
    // A project's go together: a second one now would undo the first.
    client.click_switch("linear");
    assert_eq!(client.requests(), Vec::new());
    client.answer(&key, Ok(json!({})));
    // The project's own servers are now under other settings: their states are asked again.
    client.request(LIST);

    // Its own is signed in, turned off and removed as its own.
    client.click_on_line("wiki", "Sign in");
    let (_, input) = client.request(SIGN_IN);
    assert_eq!(input, json!({"server": "wiki", "projectId": "p"}));
    client.click("Cancel");
    client.click_switch("wiki");
    let (key, patch) = client.patch();
    // With the switch of the environment's that went before it.
    written["mcpServers"]["wiki"]["enabled"] = false.into();
    assert_eq!(patch, json!({"projectSettingsOverrides": {"p": written}}));
    client.answer(&key, Ok(json!({})));
    client.request(LIST);
    client.click_icon("Remove wiki from Pluto");
    client.click("Remove");
    let (key, input) = client.request(SIGN_OUT);
    assert_eq!(input, json!({"server": "wiki", "removingFrom": "p"}));
    client.answer(&key, Ok(Value::Null));
    let (key, patch) = client.patch();
    let removed = json!({"removeProjectMcpServer": {"projectId": "p", "name": "wiki"}});
    assert_eq!(patch, removed);
    client.answer(&key, Ok(json!({})));
    client.request(LIST);
    // Removed, it is not written back with the next switch.
    client.click_switch("github");
    let (_, patch) = client.patch();
    let own = written["mcpServers"].as_object_mut().expect("the servers");
    own.remove("wiki");
    own.insert("github".into(), json!({"enabled": false}));
    assert_eq!(patch, json!({"projectSettingsOverrides": {"p": written}}));
}

/// The settings' own event comes after the answer: a change made between the two goes over the one
/// that the server has just taken.
#[test]
fn a_change_goes_over_the_last_one_before_the_settings_say_it() {
    let overrides = json!({"p": {"mcpServers": {"linear": {"enabled": false}}}});
    let fields = json!({"projectSettingsOverrides": overrides});
    let mut client = Client::answered(settings_with(fields));
    client.harness.state_mut().settings_scope.project = Some("p".into());
    client.harness.run_steps(3);
    client.requests();
    let mut own = overrides["p"].clone();
    // A refused one is not kept.
    client.click_switch("docs");
    let (key, _) = client.patch();
    client.answer(&key, Err("Not now.".into()));
    for name in ["files", "github"] {
        client.click_switch(name);
        let (key, patch) = client.patch();
        own["mcpServers"][name] = json!({"enabled": false});
        assert_eq!(patch, json!({"projectSettingsOverrides": {"p": own}}));
        client.answer(&key, Ok(json!({})));
    }
    for name in ["linear", "files", "github"] {
        assert!(client.line(name).contains(&"Off here".to_owned()), "{name}");
    }

    // A server that was saved is switched as it was saved, from the answer: what was typed is not
    // kept here, and the answer has no secret.
    let mut client = Client::answered(settings());
    client.click_icon("Edit files");
    client.fill_hint("npx", "bunx");
    client.click("Save");
    let (key, _) = client.patch();
    let mut saved = settings();
    saved["mcpServers"]["files"]["transport"]["command"] = "bunx".into();
    client.answer(&key, Ok(saved.clone()));
    client.requests();
    client.click_switch("files");
    let (key, patch) = client.patch();
    let mut files = saved["mcpServers"]["files"].take();
    files["enabled"] = false.into();
    assert_eq!(patch, json!({"mcpServers": {"files": files}}));
    client.answer(&key, Ok(json!({})));
    assert!(client.line("files").contains(&"Turned off".to_owned()));
    client.requests();
    // One that was removed is not there to switch back.
    client.click_icon("Remove files from Pluto");
    client.click("Remove");
    let (key, _) = client.patch();
    client.answer(&key, Ok(json!({})));
    assert!(!client.shows("files"));
}

#[test]
fn servers_that_did_not_start_are_told_first() {
    let failing = json!([{"instanceId": "codex", "driver": "codex", "displayName": "Codex",
        "enabled": true, "status": "ready", "models": [], "mcpStartupFailures": [
            {"name": "linear", "definedBy": "settings", "canDisable": false,
                "signIn": {"threadId": "t", "providerThreadId": "pt"}},
            {"name": "notes", "definedBy": "agent", "canDisable": true, "signIn": null},
            {"name": "ghost", "definedBy": "moon"}, {}]}]);
    let mut client = Client::with(Vec2::new(1440.0, 1400.0), settings(), failing);
    client.answer_list(states());
    assert!(client.shows("Needs attention"));
    assert!(client.shows("Codex needs a sign-in"));
    assert!(client.shows("Failed to start in Codex"));

    // The agent's own session signs in.
    client.click_on_line("linear", "Sign in");
    let (_, input) = client.request("provider.mcpSignIn.start");
    let target = json!({"threadId": "t", "providerThreadId": "pt", "server": "linear"});
    assert_eq!(input, target);
    client.click("Cancel");

    // One of the agent's is left aside, its config untouched.
    client.click_on_line("notes", "Remove");
    assert!(client.mentions("The original config stays in place."));
    client.click("Remove");
    let (key, patch) = client.patch();
    assert_eq!(
        patch,
        json!({"setAgentMcpServerOff": {"name": "notes", "off": true}})
    );
    client.answer(&key, Ok(json!({})));

    client.click("Open thread");
    let app = client.harness.state();
    assert_eq!(app.settings_page, None);
    assert_eq!(app.selected_thread_id(), Some("t"));
}

// The form.

#[test]
fn a_command_is_added_and_its_secret_goes_to_the_server_alone() {
    let mut client = Client::answered(settings());
    client.click("Add server");
    client.fill("Name", "weather");
    client.fill_hint("npx", "uvx");
    client.fill("Arguments, one per line", "weather\n--units metric\n");
    client.click("Add variable");
    client.fill_hint("API_KEY", "TOKEN");
    client.fill_hint("Value", SECRET);
    assert!(!client.mentions(SECRET), "the field shows its secret");
    client.click("Add server");
    let (key, patch) = client.patch();
    let weather = json!({"enabled": true, "transport": {"type": "stdio", "command": "uvx",
        "args": ["weather", "--units metric"],
        "env": [{"name": "TOKEN", "value": SECRET, "sensitive": true}]}});
    assert_eq!(patch, json!({"mcpServers": {"weather": weather}}));
    // A second Enter or click sends nothing while the first is on its way.
    client.click("Add server");
    assert_eq!(client.requests(), Vec::new());

    // Refused, in words that quote the secret: they lose it, and the form nothing.
    client.answer(&key, Err(format!("\"{SECRET}\" is no value for TOKEN.")));
    let refusal = "\"\u{2022}\u{2022}\u{2022}\" is no value for TOKEN.";
    assert!(client.shows(refusal), "{:?}", client.texts());
    assert_eq!(*client.form().draft.variables[0].value, SECRET);
    client.click("Add server");
    let (key, again) = client.patch();
    assert_eq!(again, patch);
    client.answer(&key, Ok(json!({})));
    assert!(!client.dialog_open());
    assert_eq!(client.toasts(), ["Added weather"]);
    // Neither the client's copy of the settings nor what it shows has it.
    assert!(
        !client
            .harness
            .state()
            .state
            .config
            .to_string()
            .contains(SECRET)
    );
    assert!(!client.mentions(SECRET));
}

#[test]
fn a_typed_secret_enters_no_undo_history() {
    let mut client = Client::answered(settings());
    client.click("Add server");
    client.click("Add variable");
    // The other fields have one.
    client.fill_hint("npx", "uvx");
    client.fill_hint("uvx", "");
    client.undo();
    assert_eq!(client.form().draft.command, "uvx");

    let hint = client.find("Value").center();
    client.fill_at(hint, SECRET);
    client.fill_at(hint, "");
    client.undo();
    assert_eq!(*client.form().draft.variables[0].value, "");
}

/// The code in it works until it is used.
#[test]
fn a_pasted_address_enters_no_undo_history() {
    let mut client = Client::answered(settings());
    client.click_on_line("linear", "Sign in");
    let (key, _) = client.request(SIGN_IN);
    client.answer(&key, Ok(json!({"authorizationUrl": PAGE})));
    let field = "Address of the page your browser opened";
    client.fill(field, LANDED);
    client.fill(field, "");
    client.undo();
    client.click("Finish sign-in");
    assert_eq!(client.requests(), []);
}

#[test]
fn an_address_is_added_with_its_client_then_signs_in() {
    let mut client = Client::answered(settings());
    client.click("Add server");
    client.fill("Name", "calendar");
    client.click("URL");
    client.fill_hint("https://", "https://calendar.example.com/mcp");
    client.click("Manual");
    client.fill("Client ID", "pluto");
    client.fill("Client secret", SECRET);
    client.fill(
        "Issuer, if not the server's own",
        "https://accounts.example.com",
    );
    client.click("Add server");
    let (key, patch) = client.patch();
    let secret = json!({"value": SECRET, "sensitive": true});
    let mut calendar = json!({"enabled": true, "transport": {"type": "http",
        "url": "https://calendar.example.com/mcp", "headers": [], "oauth": {"clientId": "pluto",
            "issuer": "https://accounts.example.com", "clientSecret": secret}}});
    assert_eq!(patch, json!({"mcpServers": {"calendar": calendar}}));

    client.answer(&key, Ok(json!({})));
    calendar["transport"]["oauth"]["clientSecret"] =
        json!({"value": "", "sensitive": true, "valueRedacted": true});
    let mut added = settings();
    added["mcpServers"]["calendar"] = calendar;
    client.settings_become(&added);
    assert_eq!(client.toasts(), ["Added calendar"]);
    // Its sign-in begins once the gateway says that it takes one, and only once.
    let mut states = states();
    let calendar = json!({"name": "calendar", "signIn": "signed-out"});
    states["servers"]
        .as_array_mut()
        .expect("the servers")
        .push(calendar);
    client.answer_list(states);
    let (_, input) = client.request(SIGN_IN);
    assert_eq!(input, json!({"server": "calendar"}));
    assert!(client.shows("Sign in to calendar"));
    client.click("Cancel");
    client.harness.run_steps(3);
    assert!(!client.dialog_open());

    // The saved secret shows as saved.
    client.click_icon("Edit calendar");
    assert!(
        client.shows("Saved. Type to replace it."),
        "{:?}",
        client.texts()
    );
    client.click("Automatic");
    client.click("Save");
    let (_, patch) = client.patch();
    let plain = http("https://calendar.example.com/mcp");
    assert_eq!(patch, json!({"mcpServers": {"calendar": plain}}));
}

#[test]
fn what_stops_a_save_is_said_by_its_field() {
    let mut client = Client::answered(settings());
    client.click("Add server");
    let stopped = |client: &mut Client, words: &str| {
        client.click("Add server");
        assert!(client.shows(words), "{words}: {:?}", client.texts());
        assert_eq!(client.requests(), Vec::new(), "{words}");
    };
    let name = "Use lowercase letters, digits, - and _, starting with a letter.";
    stopped(&mut client, name);
    client.fill("Name", "My Files");
    stopped(&mut client, name);
    client.fill("Name", "files");
    stopped(&mut client, "Pluto already has a server with this name.");
    client.fill("Name", "files-2");
    stopped(&mut client, "Enter the command that starts the server.");
    client.fill_hint("npx", "uvx");
    client.click("Add variable");
    stopped(&mut client, "Give it a name without spaces.");
    client.fill_hint("API_KEY", "TOKEN");
    stopped(&mut client, "Enter a value, or remove it.");
    client.click("URL");
    stopped(&mut client, "Enter the server's URL.");
    client.fill_hint("https://", "file:///etc/passwd");
    stopped(&mut client, "Enter an http:// or https:// URL.");
}

#[test]
fn what_stops_a_save_comes_into_view() {
    let size = Vec2::new(900.0, 560.0);
    let mut client = Client::with(size, settings(), json!([]));
    client.answer_list(states());
    client.click("Add server");
    client.click("URL");
    client.click("Manual");
    // What the form shows is between its heading and its buttons.
    let shown = |client: &Client, text: &str| {
        let about = client.find("Every agent in this environment gets it.");
        let rect = client.find(text);
        rect.top() > about.bottom() && rect.bottom() < client.find("Cancel").top()
    };
    let scroll = |client: &mut Client, by: f32| {
        client
            .harness
            .event(egui::Event::PointerMoved(Pos2::new(450.0, 280.0)));
        client.harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, by),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        client.harness.run_steps(12);
    };
    scroll(&mut client, -2000.0);
    assert!(!shown(&client, "Name"), "{:?}", client.texts());
    client.click("Add server");
    client.harness.run_steps(12);
    assert!(shown(&client, "Name"), "{:?}", client.texts());

    // A refusal is told at the end of the form.
    client.fill("Name", "calendar");
    client.click("Automatic");
    client.fill_hint("https://", "https://calendar.example.com/mcp");
    client.click("Add header");
    client.click("Add header");
    client.fill_hint("Authorization", "X-Team");
    client.fill_hint("Value", "blue");
    client.fill_hint("Authorization", "X-Key");
    client.fill_hint("Value", SECRET);
    scroll(&mut client, 2000.0);
    client.click("Add server");
    let (key, _) = client.patch();
    client.answer(&key, Err("The disk is full.".into()));
    client.harness.run_steps(12);
    assert!(shown(&client, "The disk is full."), "{:?}", client.texts());
}

#[test]
fn a_name_taken_meanwhile_is_said_and_nothing_typed_is_lost() {
    let mut client = Client::answered(settings());
    client.click("Add server");
    client.fill("Name", "weather");
    client.fill_hint("npx", "uvx");
    let mut changed = settings();
    changed["mcpServers"]["weather"] = http("https://weather.example.com/mcp");
    client.settings_become(&changed);
    client.requests();
    client.click("Add server");
    assert!(client.shows("Pluto already has a server with this name."));
    assert_eq!(client.requests(), Vec::new());
    assert_eq!(client.form().draft.command, "uvx");
    client.fill("Name", "weather-2");
    client.click("Add server");
    let (_, patch) = client.patch();
    assert_eq!(
        patch["mcpServers"]["weather-2"]["transport"]["command"],
        "uvx"
    );
}

#[test]
fn an_edit_keeps_what_another_client_changed_meanwhile() {
    let mut client = Client::answered(settings());
    client.click_icon("Edit files");
    // The saved secret is told, never shown nor sent.
    assert!(client.shows("Saved. Type to replace it."));
    client.fill_hint("npx", "bunx");
    let mut changed = settings();
    let files = &mut changed["mcpServers"]["files"];
    files["transport"]["env"][1]["value"] = "trace".into();
    files["enabled"] = false.into();
    let mut wanted = files.take();
    changed["mcpServers"]["files"] = wanted.clone();
    client.settings_become(&changed);
    client.requests();
    assert!(client.mentions("Another client changed this server meanwhile."));
    client.click("Save");
    let (key, patch) = client.patch();
    wanted["transport"]["command"] = "bunx".into();
    assert_eq!(patch, json!({"mcpServers": {"files": wanted}}));
    client.answer(&key, Ok(json!({})));
    assert_eq!(client.toasts(), ["Saved files"]);
}

#[test]
fn an_edit_of_a_server_that_is_gone_or_replaced_is_not_saved() {
    let mut client = Client::answered(settings());
    client.click_icon("Edit files");
    client.fill_hint("npx", "bunx");
    let mut changed = settings();
    changed["mcpServers"]["files"] = http("https://files.example.com/mcp");
    client.settings_become(&changed);
    client.requests();
    assert!(client.mentions("Another client replaced this server meanwhile."));
    client.click("Save");
    assert_eq!(client.requests(), Vec::new());

    let servers = changed["mcpServers"].as_object_mut().expect("the servers");
    servers.remove("files");
    client.settings_become(&changed);
    assert!(client.shows("This MCP server no longer exists."));
    // One added since under its name is another server: a save would replace it.
    client.settings_become(&settings());
    client.requests();
    client.click("Save");
    assert_eq!(client.requests(), Vec::new());
    assert_eq!(client.form().draft.command, "bunx");
}

#[test]
fn a_new_address_leaves_the_old_sign_in_first() {
    let mut client = Client::answered(settings());
    client.click_icon("Edit docs");
    let field = client.texts();
    let field = field
        .iter()
        .rfind(|(text, _)| text == "https://docs.example.com/mcp");
    let field = field.expect("the address in the form").1.center();
    client.fill_at(field, "https://docs.example.org/mcp");
    client.click("Save");
    let (key, input) = client.request(SIGN_OUT);
    assert_eq!(input, json!({"server": "docs"}));
    // Refused: nothing is written.
    client.answer(&key, Err("The provider did not answer.".into()));
    assert!(client.shows("The provider did not answer."));
    assert_eq!(client.requests(), Vec::new());
    client.click("Save");
    let (key, _) = client.request(SIGN_OUT);
    client.answer(&key, Ok(Value::Null));
    let (_, patch) = client.patch();
    let docs = http("https://docs.example.org/mcp");
    assert_eq!(patch, json!({"mcpServers": {"docs": docs}}));
}

#[test]
fn a_server_is_removed_once_it_is_signed_out() {
    let mut client = Client::answered(settings());
    client.click_icon("Remove docs from Pluto");
    assert_eq!(client.requests(), Vec::new());
    client.click("Remove");
    let (key, input) = client.request(SIGN_OUT);
    assert_eq!(input, json!({"server": "docs", "removingFrom": null}));
    client.answer(&key, Ok(Value::Null));
    let (key, patch) = client.patch();
    assert_eq!(patch, json!({"mcpServers": {"docs": null}}));
    client.answer(&key, Err("The settings are read-only.".into()));
    assert!(!client.dialog_open());
    assert_eq!(client.toasts(), ["Couldn't remove docs"]);
    assert!(client.shows("The settings are read-only."));
    assert!(client.shows("docs"));
}

#[test]
fn a_removal_on_its_way_is_not_cancelled() {
    let mut client = Client::answered(settings());
    client.click_icon("Remove docs from Pluto");
    client.click("Remove");
    let (key, _) = client.request(SIGN_OUT);
    // It goes on whatever is clicked, so nothing says that it stopped.
    client.click("Cancel");
    assert!(client.dialog_open(), "Cancel closed it");
    client.click_icon("Close");
    assert!(client.dialog_open(), "the cross closed it");
    client.harness.key_press(Key::Escape);
    client.harness.run_steps(3);
    assert!(client.dialog_open(), "Escape closed it");
    assert_eq!(client.harness.state().settings_page, Some(TOOLS_PAGE));
    client.click("Remove");
    assert_eq!(client.requests(), Vec::new());
    client.answer(&key, Ok(Value::Null));
    let (key, _) = client.patch();
    client.answer(&key, Ok(json!({})));
    assert!(!client.dialog_open());
    assert_eq!(client.toasts(), ["Removed docs"]);

    // One that will not be answered closes.
    let mut client = Client::answered(settings());
    client.click_icon("Remove docs from Pluto");
    client.click("Remove");
    client.lose_connection();
    assert!(!client.dialog_open());
    assert_eq!(client.toasts(), ["Couldn't remove docs"]);
}

/// Two long names may differ by their end alone, and the one shown is the one that goes.
#[test]
fn a_dialog_shows_a_long_name_whole() {
    let name = format!("team-{}-production", "x".repeat(32));
    assert_eq!(name.len(), 48);
    let mut servers = servers();
    servers[&name] = servers["files"].clone();
    for width in [1440.0, 900.0, 400.0] {
        let size = Vec2::new(width, 1400.0);
        let fields = settings_with(json!({"mcpServers": servers}));
        let mut client = Client::with(size, fields, json!([]));
        client.answer_list(states());
        let owner = dialogs::Owner::Environment;
        client
            .harness
            .state_mut()
            .ask_to_remove(name.clone(), owner);
        client.harness.run_steps(3);
        let title = client.galley(&format!("Remove {name}?"));
        assert!(!title.elided, "cut at {width}");
        let (rect, what) = (
            client.find(&format!("Remove {name}?")),
            client.find("Agents stop getting it from Pluto."),
        );
        assert!(rect.bottom() <= what.top(), "{width}: {rect} {what}");
        assert!(rect.right() < what.left() + 400.0, "{width}: {rect}");
    }

    // Wherever its hyphens break it, in the widest letters; and one of an agent's, which has no
    // limit, leaves the buttons in the smallest window.
    let size = Vec2::new(400.0, 480.0);
    let mut client = Client::with(size, settings(), json!([]));
    client.answer_list(states());
    let mut ask = |name: String| {
        let title = format!("Remove {name}?");
        let owner = dialogs::Owner::Agent;
        client.harness.state_mut().ask_to_remove(name, owner);
        client.harness.run_steps(3);
        let texts = client.texts();
        let what = texts
            .iter()
            .find(|(text, _)| text.starts_with("Agents in Pluto will"));
        let (_, what) = what.unwrap_or_else(|| panic!("nothing said: {texts:?}"));
        assert!(client.find("Cancel").bottom() < size.y);
        client.find(&title).bottom() <= what.top()
    };
    for part in 1..48 {
        let name = format!("{}-", "w".repeat(part)).repeat(48);
        assert!(ask(name[..48].to_owned()), "cut in parts of {part}");
    }
    assert!(!ask("long ".repeat(2000)));
}

#[test]
fn leaving_the_page_forgets_what_was_typed() {
    // As a thread's notification does, then as a toast that leads to another page.
    let to_a_thread = |app: &mut App| {
        app.settings_page = None;
        app.select_thread(Some("t".into()));
    };
    let to_another_page = |app: &mut App| app.open_settings_page(0);
    for leave in [&to_a_thread as &dyn Fn(&mut App), &to_another_page] {
        let mut client = Client::answered(settings());
        client.click("Add server");
        client.click("Add variable");
        client.fill_hint("Value", SECRET);
        leave(client.harness.state_mut());
        client.harness.run_steps(2);
        assert!(!client.dialog_open(), "a secret is still held");

        // So is an address that signs in.
        client.harness.state_mut().open_settings_page(TOOLS_PAGE);
        client.harness.run_steps(3);
        assert!(!client.dialog_open());
        client.answer_list(states());
        client.click_on_line("linear", "Sign in");
        let (key, _) = client.request(SIGN_IN);
        client.answer(&key, Ok(json!({"authorizationUrl": PAGE})));
        client.fill("Address of the page your browser opened", LANDED);
        leave(client.harness.state_mut());
        client.harness.run_steps(2);
        assert!(!client.dialog_open(), "a pasted address is still held");
    }
}

#[test]
fn a_change_that_ends_late_leaves_another_dialog_open() {
    let mut client = Client::answered(settings());
    client.click_icon("Edit files");
    client.fill_hint("npx", "bunx");
    client.click("Save");
    let (key, _) = client.patch();
    client.harness.key_press(Key::Escape);
    client.harness.run_steps(3);
    client.click("Add server");
    client.fill("Name", "weather");
    client.answer(&key, Ok(settings()));
    assert_eq!(client.toasts(), ["Saved files"]);
    assert!(client.dialog_open(), "the other form was closed");
    assert_eq!(client.form().draft.name, "weather");
}

/// A form would be read from an entry that the change replaces, and a removal would cross it.
#[test]
fn a_server_is_not_edited_nor_removed_while_it_changes() {
    let mut client = Client::answered(settings());
    client.click_switch("docs");
    let (key, _) = client.patch();
    for icon in ["Edit docs", "Remove docs from Pluto"] {
        client.click_icon(icon);
        assert!(!client.dialog_open(), "{icon}");
    }
    // Another server can be.
    client.click_icon("Edit files");
    assert!(client.dialog_open());
    client.click("Cancel");
    client.answer(&key, Ok(json!({})));
    for icon in ["Edit docs", "Remove docs from Pluto"] {
        client.click_icon(icon);
        assert!(client.dialog_open(), "{icon}");
        client.click("Cancel");
    }
}

#[test]
fn escape_closes_the_dialog_before_the_page() {
    let mut client = Client::answered(settings());
    client.click("Add server");
    client.harness.key_press(Key::Escape);
    client.harness.run_steps(3);
    assert!(!client.dialog_open());
    assert_eq!(client.harness.state().settings_page, Some(TOOLS_PAGE));
}

// The servers of the agents' own configs.

#[test]
fn the_agents_configs_are_read_on_a_click_alone() {
    let mut client = Client::answered(settings());
    client.harness.run_steps(20);
    assert_eq!(client.requests(), Vec::new());
    client.click("Look");
    let (key, input) = client.request(FIND);
    assert_eq!(input, json!({}));
    client.answer(&key, Err("The home folder cannot be read.".into()));
    assert!(client.shows("Couldn't read your agents' configs"));
    assert!(client.shows("The home folder cannot be read."));
    client.click("Try again");
    let (key, _) = client.request(FIND);
    client.answer(&key, Ok(json!({"servers": 3})));
    assert!(client.shows("No MCP servers found"));
    // Opened again, it waits for a click again.
    client.harness.state_mut().open_settings_page(TOOLS_PAGE);
    client.harness.run_steps(4);
    assert!(client.shows("Look for servers"));
    assert!(client.requests().iter().all(|(method, ..)| *method != FIND));
}

#[test]
fn a_server_of_an_agent_is_added_from_its_config() {
    let mut client = Client::answered(settings());
    client.click("Look");
    let (key, _) = client.request(FIND);
    client.answer(&key, Ok(found()));
    let station = ["Weather Station", "uvx weather", "Claude, Codex", "Add"];
    assert_eq!(client.line("Weather Station"), station);
    let docs = "https://docs.example.com/mcp";
    assert_eq!(client.line("Docs"), ["Docs", docs, "Claude", "Added"]);
    let events = ["events", "SSE transport", "Codex", "Unsupported"];
    assert_eq!(client.line("events"), events);

    client.click_on_line("Weather Station", "Add");
    assert!(client.shows("Add weather-station to Pluto"));
    assert!(client.shows("Pluto doesn't keep these settings: cwd."));
    // The server left the secret where it was: it is typed again.
    client.click("Add server");
    assert!(client.shows("Enter a value, or remove it."));
    client.fill_hint("Value", SECRET);
    client.click("Add server");
    let (_, patch) = client.patch();
    let station = json!({"enabled": true, "transport": {"type": "stdio", "command": "uvx",
        "args": ["weather"], "env": [{"name": "TOKEN", "value": SECRET, "sensitive": true}]}});
    assert_eq!(patch, json!({"mcpServers": {"weather-station": station}}));
}

#[test]
fn the_agents_servers_are_listed_by_agent() {
    let mut client = Client::answered(settings());
    client.click("Look");
    let (key, _) = client.request(FIND);
    client.answer(&key, Ok(found()));
    client.click("All agents");
    client.click("Codex");
    assert!(client.shows("events") && client.shows("Weather Station"));
    assert!(!client.shows("Docs"), "{:?}", client.texts());
}

// The sign-ins.

#[test]
fn a_server_signs_in_with_the_pasted_address() {
    let mut client = Client::answered(settings());
    client.click_on_line("linear", "Sign in");
    let (key, input) = client.request(SIGN_IN);
    assert_eq!(input, json!({"server": "linear"}));
    client.answer(&key, Ok(json!({"authorizationUrl": PAGE})));
    let field = "Address of the page your browser opened";
    client.fill(field, LANDED);
    client.click("Finish sign-in");
    let (key, input) = client.request(COMPLETE);
    assert_eq!(input, json!({"server": "linear", "callbackUrl": LANDED}));

    // The refusal quotes the address, whose code still works.
    client.answer(&key, Err(format!("{LANDED} did not match.")));
    assert!(
        client.shows("\u{2022}\u{2022}\u{2022} did not match."),
        "{:?}",
        client.texts()
    );
    client.click("Finish sign-in");
    let (key, _) = client.request(COMPLETE);
    client.answer(&key, Ok(json!({"signedInAt": AT})));
    assert!(!client.dialog_open());
    assert_eq!(client.toasts(), ["Signed in to linear"]);
    client.request(LIST);
}

/// The client with "calendar" just added at an address, and the request for its state.
fn calendar_added() -> (Client, String) {
    let mut client = Client::answered(settings());
    client.click("Add server");
    client.fill("Name", "calendar");
    client.click("URL");
    client.fill_hint("https://", "https://calendar.example.com/mcp");
    client.click("Add server");
    let (key, _) = client.patch();
    client.answer(&key, Ok(json!({})));
    let mut added = settings();
    added["mcpServers"]["calendar"] = http("https://calendar.example.com/mcp");
    client.settings_become(&added);
    let (key, _) = client.request(LIST);
    (client, key)
}

fn states_with_calendar() -> Value {
    let mut states = states();
    let servers = states["servers"].as_array_mut().expect("the servers");
    servers.push(json!({"name": "calendar", "signIn": "signed-out"}));
    states
}

#[test]
fn a_sign_in_that_could_not_begin_does_not_begin_later() {
    // Its state could not be told: later, the user checks for another server.
    let (mut client, key) = calendar_added();
    client.answer(&key, Err("Busy.".into()));
    client.click("Try again");
    client.answer_list(states_with_calendar());
    assert_eq!(client.requests(), []);
    assert!(!client.dialog_open());

    // The answer says nothing of it.
    let (mut client, key) = calendar_added();
    client.answer(&key, Ok(states()));
    client.click_on_line("tracker", "Check again");
    client.answer_list(states_with_calendar());
    assert_eq!(client.requests(), []);

    // The connection dropped.
    let (mut client, _) = calendar_added();
    client.lose_connection();
    client.reconnect();
    client.answer_list(states_with_calendar());
    assert_eq!(client.requests(), []);
    assert!(!client.dialog_open());
}

#[test]
fn a_sign_in_does_not_begin_over_an_open_dialog() {
    let (mut client, key) = calendar_added();
    client.click("Add server");
    client.fill("Name", "weather");
    client.answer(&key, Ok(states_with_calendar()));
    assert_eq!(client.requests(), [], "a sign-in began");
    assert_eq!(client.form().draft.name, "weather");
    // Nor once it is closed: its row offers it.
    client.click("Cancel");
    client.harness.run_steps(3);
    assert_eq!(client.requests(), []);
    client.click_on_line("calendar", "Sign in");
    client.request(SIGN_IN);
}

#[test]
fn an_answer_to_a_sign_in_given_up_changes_nothing_in_the_next() {
    let mut client = Client::answered(settings());
    client.click_on_line("linear", "Sign in");
    let (first, _) = client.request(SIGN_IN);
    client.click("Cancel");
    client.click_on_line("linear", "Sign in");
    let (second, _) = client.request(SIGN_IN);
    client.answer(&first, Ok(json!({"authorizationUrl": PAGE})));
    assert!(!client.shows("Open sign-in page"), "the first one's page");
    client.answer(&second, Ok(json!({"authorizationUrl": PAGE})));
    client.fill("Address of the page your browser opened", LANDED);
    client.click("Finish sign-in");
    let (second, _) = client.request(COMPLETE);
    client.click("Cancel");

    // It ended after all: the list is asked again, and the next one goes on.
    client.click_on_line("linear", "Sign in");
    let (third, _) = client.request(SIGN_IN);
    client.answer(&second, Ok(json!({"signedInAt": AT})));
    assert!(client.dialog_open(), "the next one was closed");
    assert!(client.toasts().is_empty());
    client.request(LIST);
    client.answer(&third, Ok(json!({"authorizationUrl": PAGE})));
    assert!(client.shows("Open sign-in page"));
}

#[test]
fn a_sign_in_that_loses_the_connection_is_tried_again() {
    let mut client = Client::answered(settings());
    client.click_on_line("linear", "Sign in");
    client.request(SIGN_IN);
    client.lose_connection();
    assert!(client.shows(LOST), "{:?}", client.texts());
    client.reconnect();
    client.answer_list(states());
    client.click("Try again");
    let (key, _) = client.request(SIGN_IN);

    // At its end, the pasted address is kept: its code works until it is used.
    client.answer(&key, Ok(json!({"authorizationUrl": PAGE})));
    client.fill("Address of the page your browser opened", LANDED);
    client.click("Finish sign-in");
    client.request(COMPLETE);
    client.lose_connection();
    assert!(client.shows(LOST), "{:?}", client.texts());
    client.reconnect();
    client.answer_list(states());
    client.click("Finish sign-in");
    let (_, input) = client.request(COMPLETE);
    assert_eq!(input, json!({"server": "linear", "callbackUrl": LANDED}));
}

#[test]
fn only_a_web_page_is_offered_to_sign_in_on() {
    for page in ["javascript:alert(1)", "file:///etc/passwd", ""] {
        let mut client = Client::answered(settings());
        client.click_on_line("linear", "Sign in");
        let (key, _) = client.request(SIGN_IN);
        client.answer(&key, Ok(json!({"authorizationUrl": page})));
        assert!(!client.shows("Open sign-in page"), "{page}");
        client.click("Try again");
        client.request(SIGN_IN);
    }
}

#[test]
fn a_server_signs_out() {
    let mut client = Client::answered(settings());
    client.click_on_line("docs", "Sign out");
    let (key, input) = client.request(SIGN_OUT);
    assert_eq!(input, json!({"server": "docs"}));
    assert!(client.shows("Signing out\u{2026}"));
    client.answer(&key, Ok(Value::Null));
    assert_eq!(client.toasts(), ["Signed out of docs"]);
    client.request(LIST);
}

#[test]
fn a_gateway_that_is_off_is_said_and_turned_on() {
    let mut client = Client::new(settings_with(json!({"mcpGatewayEnabled": false})));
    let mut states = states();
    for at in [0, 1] {
        states["servers"][at]["unavailable"] = "labs-off".into();
    }
    client.answer_list(states);
    assert!(client.shows("The MCP gateway is off. Turn it on to use sign-ins here."));
    client.click_on_line("linear", "Sign in");
    assert_eq!(client.requests(), Vec::new());
    // Its switch is in the middle of its row, under the title.
    let title = client.find("MCP gateway");
    client.click_at(Pos2::new(1240.5, title.top() + 28.0));
    let (_, patch) = client.patch();
    assert_eq!(patch, json!({"mcpGatewayEnabled": true}));
}

// What agents keep from, and what they may always use.

#[test]
fn a_server_that_is_off_is_turned_on_again() {
    let off = settings_with(json!({"disabledAgentMcpServers": ["old-notes", "plug"]}));
    let mut client = Client::answered(off.clone());
    // They are in the settings: no file is read to list them.
    client.click_on_line("old-notes", "Turn on");
    let (_, patch) = client.patch();
    assert_eq!(
        patch,
        json!({"setAgentMcpServerOff": {"name": "old-notes", "off": false}})
    );

    // A server without that patch takes the whole list.
    let mut client = Client::answered(off);
    let environment = &mut client.harness.state_mut().state.config["environment"];
    environment["capabilities"] = json!({});
    client.click_on_line("old-notes", "Turn on");
    let (key, patch) = client.patch();
    assert_eq!(patch, json!({"disabledAgentMcpServers": ["plug"]}));
    // The next one, before the settings say it, does not turn the first off again.
    client.answer(&key, Ok(json!({})));
    assert!(!client.shows("old-notes"));
    client.click_on_line("plug", "Turn on");
    let (_, patch) = client.patch();
    assert_eq!(patch, json!({"disabledAgentMcpServers": []}));
}

/// An older server takes the whole list: two at once, and the second turns the first off again.
#[test]
fn one_server_of_an_agent_is_turned_on_at_a_time() {
    let off = settings_with(json!({"disabledAgentMcpServers": ["old-notes", "plug"]}));
    let mut client = Client::answered(off);
    client.click_on_line("old-notes", "Turn on");
    let (key, _) = client.patch();
    client.click_on_line("plug", "Turn on");
    assert_eq!(client.requests(), [], "the second went with the first");
    client.answer(&key, Ok(json!({})));
    client.click_on_line("plug", "Turn on");
    client.patch();
}

#[test]
fn the_tools_always_allowed_are_revoked() {
    let approval = |instance: &str, tool: &str| json!({"instanceId": instance, "projectId": "p", "server": "t3-code", "tool": tool});
    let kept = json!([
        approval("codex", "schedule_task"),
        approval("work", "open_preview")
    ]);
    let names = json!({"work": {"driver": "codex", "displayName": "Codex at work"}});
    let both = settings_with(json!({"codexMcpToolApprovals": kept, "providerInstances": names}));
    let mut client = Client::answered(both.clone());
    assert!(client.shows("2 always allowed") && !client.shows("schedule_task"));
    client.click("Show");
    assert!(client.shows("Demo \u{b7} Codex") && client.shows("Demo \u{b7} Codex at work"));
    client.click("Revoke");
    let (key, patch) = client.patch();
    assert_eq!(patch, json!({"revokeCodexMcpToolApprovals": [kept[1]]}));
    // What it took is not listed any more, nor revoked twice.
    client.answer(&key, Ok(json!({})));
    assert!(client.shows("1 always allowed") && !client.shows("Demo \u{b7} Codex at work"));
    client.settings_become(&both);
    client.click("Reset all");
    let (_, patch) = client.patch();
    assert_eq!(patch, json!({"revokeCodexMcpToolApprovals": kept}));
}

// What the server lacks, refuses, or never answers.

#[test]
fn an_older_server_has_no_such_page() {
    let mut client = Client::new(json!({}));
    assert!(client.mentions("This server has no MCP servers to manage here"));
    assert_eq!(client.requests(), Vec::new());
    let entry = |client: &mut Client| {
        client.harness.state_mut().open_settings_page(0);
        client.harness.run_steps(2);
        client.shows("Tools")
    };
    assert!(!entry(&mut client));
    assert!(entry(&mut Client::new(settings())));

    // One that has the setting and not the gateway's methods says so, and still lists.
    let mut client = Client::new(settings());
    let (key, _) = client.request(LIST);
    client.answer(&key, Err("Unknown request tag: mcpGateway.servers".into()));
    assert!(client.shows("Unknown request tag: mcpGateway.servers"));
    assert!(client.shows("docs"));
}

#[test]
fn a_connection_changes_only_what_it_may() {
    let session = |client: &mut Client, permissions: Value| {
        let session = json!({"authenticated": true, "permissions": permissions});
        client.answer("auth-session", Ok(session));
    };
    let mut client = Client::answered(settings());
    session(&mut client, json!(["orchestration:read"]));
    assert_eq!(
        client.line("docs"),
        ["docs", "https://docs.example.com/mcp"]
    );
    assert!(!client.has_icon("Edit docs"));
    for absent in ["Add server", "MCP gateway", "Found in your agents"] {
        assert!(!client.shows(absent), "{absent}");
    }

    session(
        &mut client,
        json!(["orchestration:read", "providers:manage"]),
    );
    assert!(client.mentions("This connection lacks permission to change settings"));
    client.click("Add server");
    client.click_switch("files");
    client.click_icon("Edit files");
    assert!(!client.dialog_open());
    assert_eq!(client.requests(), Vec::new());
}

#[test]
fn a_dropped_connection_fails_what_was_on_its_way_and_keeps_the_rest() {
    let mut client = Client::answered(settings());
    client.click_switch("files");
    client.requests();
    client.click("Look");
    client.requests();
    client.click("Add server");
    client.fill("Name", "weather");
    client.fill_hint("npx", "uvx");
    client.click("Add variable");
    client.fill_hint("API_KEY", "TOKEN");
    client.fill_hint("Value", SECRET);
    client.click("Add server");
    client.requests();
    client.lose_connection();
    assert!(client.toasts().contains(&"Couldn't turn files off"));
    assert!(client.shows("Couldn't read your agents' configs"));
    assert!(client.shows(LOST), "{:?}", client.texts());
    assert_eq!(*client.form().draft.variables[0].value, SECRET);

    // Back, it asks for the states again, and the save is tried again.
    client.reconnect();
    client.answer_list(states());
    client.click("Add server");
    let (_, patch) = client.patch();
    let value = &patch["mcpServers"]["weather"]["transport"]["env"][0]["value"];
    assert_eq!(value, SECRET);
}

#[test]
fn another_server_gets_nothing_typed_for_the_last_one() {
    let mut client = Client::answered(settings());
    client.click("Look");
    client.click("Add server");
    client.click("Add variable");
    client.fill_hint("Value", SECRET);
    let sent = client.requests();
    let app = client.harness.state_mut();
    app.forget_server();
    load(app, &settings(), &json!([]));
    client.harness.run_steps(3);
    assert!(!client.dialog_open());
    assert!(client.shows("Look for servers"));
    // An answer of the last server's changes nothing.
    client.answer(&sent[0].1, Ok(found()));
    assert!(client.shows("Look for servers"));
}

#[test]
fn a_search_of_the_settings_leads_to_the_page() {
    let results = crate::ui::settings_search::search("mcp", true);
    let pages: Vec<(&str, usize)> = results.iter().map(|r| (&*r.title, r.page)).collect();
    let expected = [
        ("MCP servers", TOOLS_PAGE),
        ("Found in your agents", TOOLS_PAGE),
    ];
    assert_eq!(pages, expected);
    let mut client = Client::answered(settings());
    let target = results[0].target.clone();
    client
        .harness
        .state_mut()
        .open_settings_result(TOOLS_PAGE, target);
    client.harness.run_steps(12);
    // The row was found, and its pulse has ended.
    assert!(client.harness.state().settings_target.is_none());
}
