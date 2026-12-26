//! The page with webhook tasks, before a server that answers what a test says.

mod elsewhere;
mod form;

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Key, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use super::*;
use crate::protocol::UNKNOWN_REQUEST;
use crate::theme;
use crate::ui::settings_parts::testing::{Client, Sent};

const WIDE: Vec2 = Vec2::new(1440.0, 900.0);
/// High enough for the whole form.
const TALL: Vec2 = Vec2::new(1440.0, 2400.0);
const URL: &str = "http://127.0.0.1:3773/api/hooks/issues/first-token";
const LIST: &str = "scheduledTasks.listWebhookDeliveries";
const DETAIL: &str = "scheduledTasks.getWebhookDelivery";
const SAVE: &str = "scheduledTasks.upsert";
const ROTATE: &str = "scheduledTasks.rotateWebhookToken";

fn task(id: &str, title: &str, schedule: Value) -> Value {
    json!({"id": id, "title": title, "prompt": "Triage {{body.issue.title}}", "enabled": true,
        "schedule": schedule, "projectId": "p", "threadId": null, "threadMode": "new_thread",
        "sendMode": "queue", "workspaceStrategy": {"type": "root"},
        "modelSelection": {"instanceId": "codex", "model": "gpt-6", "options": null},
        "runtimeMode": "full-access", "interactionMode": "default",
        "nextRunAt": null, "lastRunAt": null, "lastRunStatus": "never", "lastRunError": null,
        "runCount": 0})
}

fn endpoint(token: &str) -> Value {
    json!({"path": format!("/api/hooks/issues/{token}"), "url": null, "hasSecret": true})
}

fn issues() -> Value {
    let mut issues = task(
        "issues",
        "Triage new issues",
        json!({"type": "webhook",
            "signature": {"header": "x-hub-signature-256", "encoding": "hex", "prefix": "sha256="},
            "maxDeliveryAgeMinutes": null,
            "filters": [{"path": "body.action", "op": "in", "value": ["opened", "reopened"]},
                {"path": "headers.x-github-event", "op": "equals", "value": "issues"}],
            "dedupe": {"replayKey": "{{headers.x-github-delivery}}"}}),
    );
    issues["webhook"] = endpoint("first-token");
    issues
}

/// A webhook task saved by a later version.
fn strange() -> Value {
    let mut strange = issues();
    let schedule = &mut strange["schedule"];
    schedule["filters"] = json!([{"path": "body.a", "op": "matches", "value": "^x"},
        {"path": "body.b", "op": "exists"}]);
    schedule["dedupe"] = json!("always");
    schedule["signature"] = json!({"scheme": "ed25519"});
    schedule["maxDeliveryAgeMinutes"] = json!(5000);
    strange
}

fn daily() -> Value {
    let schedule = json!({"type": "fixed_time", "timeOfDay": "09:00"});
    let mut daily = task("daily", "Check the logs", schedule);
    daily["prompt"] = json!("Read last night's logs.");
    daily
}

/// The client in a window of `size`, on the page, which lists `tasks`.
fn page_of(size: Vec2, permissions: Option<&[&str]>, tasks: &[Value]) -> Client {
    let mut client = Client::new("scheduled", size, permissions);
    client.app().connect.server = "http://127.0.0.1:3773".into();
    configure(&mut client, json!({"oneTimeSchedules": true}), Value::Null);
    client.open(SCHEDULED_TASKS_PAGE);
    assert_eq!(client.sent(), [stream()]);
    list(&mut client, tasks);
    client
}

fn stream() -> Sent {
    Sent::Stream("scheduledTasks.subscribe", STREAM.into(), json!({}))
}

fn configure(client: &mut Client, capabilities: Value, policy: Value) {
    let config = json!({"type": "snapshot", "config": {"settings": {}, "managedPolicy": policy,
        "providers": [{"instanceId": "codex", "driver": "codex", "enabled": true,
            "status": "ready", "models": [{"slug": "gpt-6", "name": "GPT-6"}]}],
        "environment": {"environmentId": "e", "label": "Workshop",
            "capabilities": capabilities}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "threads": [],
        "projects": [{"id": "p", "title": "Pluto"}, {"id": "q", "title": "Yuna"}]}});
    let app = client.app();
    app.load_offline(&config, &shell).expect("the shell loads");
    client.steps(2);
}

/// The page, in a window where the whole form shows.
fn page() -> Client {
    page_of(TALL, None, &[issues(), daily()])
}

fn list(client: &mut Client, tasks: &[Value]) {
    client.answer(STREAM, Ok(json!({"tasks": tasks})));
}

fn edit(client: &mut Client, id: &str) {
    client.app().edit_scheduled_task(id);
    client.steps(3);
}

/// What was asked under `method` since the last look, alone: its key and its input.
fn asked(client: &mut Client, method: &str) -> (String, Value) {
    match &client.sent()[..] {
        [Sent::Request(sent, key, input)] if *sent == method => (key.clone(), input.clone()),
        sent => panic!("{method} alone was wanted: {sent:?}"),
    }
}

/// The text field that a screen reader calls `name` holds `text`, and nothing else.
fn fill(client: &mut Client, name: &str, text: &str) {
    client.click_named(name);
    client
        .harness
        .key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    client.steps(1);
    client.press(Key::Backspace);
    if !text.is_empty() {
        client.type_text(text);
    }
}

fn undo(client: &mut Client) {
    let command = egui::Modifiers::COMMAND;
    client.harness.key_press_modifiers(command, Key::Z);
    client.steps(2);
}

/// Whether the button that a screen reader calls `name` can be pressed.
fn usable(client: &Client, name: &str) -> bool {
    let button = client.named(name);
    !button.accesskit_node().is_disabled()
}

fn draft(client: &mut Client) -> &mut Draft {
    client
        .app()
        .scheduled
        .editor
        .as_mut()
        .expect("the editor is open")
}

fn editing(client: &mut Client) -> bool {
    client.app().scheduled.editor.is_some()
}

/// Opens the deliveries. Returns the key of their request.
fn ask_deliveries(client: &mut Client) -> String {
    client.app().open_scheduled_deliveries("issues");
    client.steps(2);
    let (key, input) = asked(client, LIST);
    assert_eq!(input, json!({"id": "issues", "acceptAnyOutcome": true}));
    key
}

fn deliveries(client: &mut Client) {
    let key = ask_deliveries(client);
    client.answer(&key, Ok(received()));
}

fn delivery(id: &str, outcome: &str, more: Value) -> Value {
    let at = chrono::Utc::now() - chrono::Duration::minutes(5);
    let mut delivery = json!({"id": id, "taskId": "issues", "receivedAt": at.to_rfc3339(),
        "method": "POST", "contentType": "application/json", "bodyBytes": 300, "outcome": outcome,
        "signatureVerified": true, "missingFields": [], "error": null});
    let fields = delivery.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    delivery
}

fn received() -> Value {
    json!({"deliveries": [
        delivery("d1", "accepted", json!({"missingFields": ["body.issue.milestone"]})),
        delivery("d2", "filtered", json!({"error": "body.action is \"closed\"."})),
        delivery("d3", "rejected_signature", json!({"error": "The signature does not match.",
            "signatureVerified": false})),
        delivery("d4", "accepted", json!({"pendingWindow": true, "method": "PUT"})),
        delivery("d5", "waiting_for_quota", json!({})),
        {"id": 6},
    ]})
}

fn whole(id: &str, more: Value) -> Value {
    let mut whole = json!({
        "missingFields": ["body.issue.milestone"], "bodyBytes": 90_000, "bodyTruncated": true,
        "query": "token=[redacted]", "body": "{\"action\": \"opened\", \"issue\"",
        "headers": {"authorization": "[redacted]", "x-github-event": "issues"},
        "renderedPrompt": "Triage <webhook-data-1>The window flickers</webhook-data-1>"});
    let fields = whole.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    json!({"delivery": delivery(id, "accepted", whole)})
}

/// Where a text is drawn, or would be were it not scrolled away.
fn place(client: &Client, text: &str) -> Rect {
    let texts = client.texts();
    texts.iter().find(|(shown, _)| shown == text).expect(text).1
}

fn scroll(client: &mut Client, by: f32) {
    let middle = client.harness.ctx.content_rect().center();
    client.harness.event(egui::Event::PointerMoved(middle));
    client.steps(1);
    client.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    client.steps(30);
}

/// Presses where no name nor words can be asked for.
fn click_at(client: &mut Client, pos: egui::Pos2) {
    client.harness.event(egui::Event::PointerMoved(pos));
    client.steps(1);
    for pressed in [true, false] {
        client.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    client.steps(3);
}

/// Whether a screen reader is given `part`.
fn spoken(client: &Client, part: &str) -> bool {
    let has = |text: Option<String>| text.is_some_and(|text| text.contains(part));
    let mut found = client
        .harness
        .query_all_by(|node| has(node.label()) || has(node.value()));
    found.next().is_some()
}

/// The colour that `text` begins in.
fn color(client: &Client, text: &str) -> egui::Color32 {
    let shapes = &client.harness.output().shapes;
    let drawn = shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(shape) if shape.galley.text() == text => Some(shape),
        _ => None,
    });
    drawn.expect(text).galley.job.sections[0].format.color
}

/// All that is in view of the dialog called `title` stays in its `width`, and nothing it says
/// covers something else it says.
fn laid_out(client: &Client, title: &str, width: f32) {
    let window = client.harness.ctx.content_rect();
    let size = Vec2::new(width.min(window.width() - 32.0), window.height());
    let frame = Rect::from_center_size(window.center(), size);
    let shapes = &client.harness.output().shapes;
    let texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
        egui::Shape::Text(shape) => {
            let rect = shape.galley.rect.translate(shape.pos.to_vec2());
            let seen = rect.intersect(clipped.clip_rect);
            Some((shape.galley.text(), rect, seen.shrink(1.0)))
        }
        _ => None,
    });
    let texts: Vec<_> = texts.collect();
    let start = texts.iter().rposition(|(text, ..)| *text == title);
    let texts = texts[start.expect(title)..].iter();
    let texts: Vec<_> = texts
        .filter(|(text, _, seen)| !text.is_empty() && seen.is_positive())
        .collect();
    for (index, (text, rect, seen)) in texts.iter().enumerate() {
        let inside = frame.left() <= rect.left() && rect.right() <= frame.right();
        assert!(inside, "{text:?} at {rect:?} leaves {frame:?}");
        for (other, _, covered) in &texts[..index] {
            assert!(!seen.intersects(*covered), "{text:?} is over {other:?}");
        }
    }
}

#[test]
fn the_page_and_its_dialogs_draw_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let size = Vec2::new(width, 900.0);
        let mut client = page_of(size, None, &[issues(), daily()]);
        client.picture("webhook-page");
        reaches(&mut client, "remote-reachable", others());
        edit(&mut client, "issues");
        client.picture("webhook-editor");
        laid_out(&client, "Edit task", 576.0);
        for part in 1..6 {
            scroll(&mut client, -450.0);
            client.picture(&format!("webhook-editor-{part}"));
            laid_out(&client, "Edit task", 576.0);
        }
        draft(&mut client).rotation = Some(Rotation::Asked);
        client.steps(3);
        client.picture("webhook-rotate");
        laid_out(&client, "Rotate this webhook URL?", 448.0);
        client.press(Key::Escape);
        client.press(Key::Escape);
        edit(&mut client, "daily");
        client.picture("webhook-daily");
        laid_out(&client, "Edit task", 576.0);
        client.press(Key::Escape);
        deliveries(&mut client);
        client.picture("webhook-deliveries");
        laid_out(&client, "Deliveries \u{b7} Triage new issues", 672.0);
        client.click("Accepted");
        let (key, _) = asked(&mut client, DETAIL);
        client.answer(&key, Ok(whole("d1", json!({}))));
        client.picture("webhook-delivery");
        laid_out(&client, "Deliveries \u{b7} Triage new issues", 672.0);
    }
}

#[test]
fn the_rarer_states_draw_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let size = Vec2::new(width, 1800.0);
        let mut client = page_of(size, None, &[issues(), daily()]);
        // The page's own "New task" is out of the narrowest window.
        client.app().new_scheduled_task();
        client.steps(3);
        client.type_text("Deploys");
        client.click("On webhook");
        client.picture("webhook-new");
        laid_out(&client, "New task", 576.0);
        client.press(Key::Escape);

        edit(&mut client, "issues");
        client.click_named("Filter 1 test");
        client.picture("webhook-menu");
        client.press(Key::Escape);
        // Changed on both sides, then refused: both are said over the buttons.
        fill(&mut client, "Name", "Triage");
        fill(&mut client, "Prompt", "Triage it");
        let mut renamed = issues();
        renamed["title"] = json!("Sort new issues");
        renamed["prompt"] = json!("Sort them");
        list(&mut client, &[renamed, daily()]);
        client.click("Save task");
        client.picture("webhook-saving");
        let (key, _) = asked(&mut client, SAVE);
        client.answer(&key, Err("Unknown project."));
        client.click("Every interval");
        client.picture("webhook-leaving");
        laid_out(&client, "Edit task", 576.0);
        client.press(Key::Escape);
        list(&mut client, &[issues(), daily()]);
        client.app().scheduled.deleting = Some("issues".into());
        client.steps(3);
        client.picture("webhook-delete");
        laid_out(&client, "Delete \"Triage new issues\"?", 448.0);
        client.press(Key::Escape);
        let key = ask_deliveries(&mut client);
        client.answer(&key, Err(UNKNOWN_REQUEST));
        client.picture("webhook-deliveries-refused");
        client.press(Key::Escape);

        configure(&mut client, json!({}), Value::Null);
        let mut failed = strange();
        failed["lastRunStatus"] = json!("failed");
        failed["lastRunError"] = json!("The workspace could not be prepared. ".repeat(20));
        failed["lastRunAt"] = json!(chrono::Utc::now().to_rfc3339());
        list(&mut client, &[failed, daily()]);
        client.picture("webhook-page-failed");
        deliveries(&mut client);
        client.picture("webhook-deliveries-failed");
        laid_out(&client, "Deliveries \u{b7} Triage new issues", 672.0);
        client.press(Key::Escape);
        edit(&mut client, "issues");
        client.picture("webhook-strange");
        laid_out(&client, "Edit task", 576.0);
        client.press(Key::Escape);
        let policy = json!({"organization": "Acme", "limits": {"webhookTasks": false}});
        configure(&mut client, json!({}), policy);
        let mut blocked = issues();
        blocked["blockedByPolicy"] = json!("Acme's policy does not allow webhook tasks.");
        list(&mut client, &[blocked]);
        client.picture("webhook-page-policy");
        edit(&mut client, "issues");
        client.picture("webhook-policy");
        client.press(Key::Escape);
        client.app().new_scheduled_task();
        client.steps(3);
        client.picture("webhook-policy-new");
    }
}

#[test]
fn the_url_is_masked_until_asked_for_and_copied_whole() {
    let mut client = page();
    edit(&mut client, "issues");
    let masked = "http://127.0.0.1:3773/api/hooks/issues/\u{2022}";
    assert!(client.mentions(masked) && !client.mentions("first-token"));
    let copied = client.click_named("Copy the webhook URL");
    assert_eq!(copied.as_deref(), Some(URL));
    assert!(client.shows("Copied") && !client.mentions("first-token"));
    client.pass(2.5);
    assert!(client.shows("Copy") && !client.shows("Copied"));
    client.click_named("Show the webhook URL");
    assert!(client.shows(URL));
    client.click_named("Hide the webhook URL");
    assert!(!client.mentions("first-token"));
    // Another opening starts masked again.
    client.click_named("Show the webhook URL");
    client.press(Key::Escape);
    edit(&mut client, "issues");
    assert!(!client.mentions("first-token"));
    assert_eq!(client.sent(), []);
}

#[test]
fn an_address_that_stays_private_says_so_and_never_sends_to_t3_connect() {
    let mut client = page();
    reaches(&mut client, "loopback-browser", json!([]));
    edit(&mut client, "issues");
    assert!(client.shows("Only this computer can call this address."));
    assert!(client.mentions("your own proxy or Tailscale Funnel"));
    assert!(!client.mentions("T3 Connect"));
    // Another client linked the environment to it: its address is shown for what it is.
    let mut relayed = issues();
    relayed["webhook"]["url"] = json!("https://relay.example/h/relay-token");
    list(&mut client, &[relayed]);
    assert!(client.mentions("https://relay.example/h/\u{2022}"));
    assert!(client.mentions("which another client set up"));
    assert!(!client.mentions("Funnel"));
    let copied = client.click_named("Copy the webhook URL");
    assert_eq!(
        copied.as_deref(),
        Some("https://relay.example/h/relay-token")
    );
}

/// What the server says of who reaches it: how it was started, and its other addresses.
fn reaches(client: &mut Client, policy: &str, addresses: Value) {
    let config = &mut client.app().state.config;
    config["auth"] = json!({"policy": policy});
    config["directEndpoints"] = addresses;
    client.steps(2);
}

fn others() -> Value {
    json!([{"kind": "lan", "httpBaseUrl": "http://192.168.1.20:3773/"},
        {"kind": "tailnet", "httpBaseUrl": "http://100.90.1.2:3773/"}])
}

#[test]
fn who_can_call_the_task_is_said_of_the_whole_server() {
    let only = "Only this computer can call this address.";
    let maybe = "This computer can call this address. The server may answer others at another one.";
    let mut client = page();
    edit(&mut client, "issues");
    assert!(client.shows(maybe) && !client.shows(only));
    let tailnet = json!([{"kind": "tailnet", "httpBaseUrl": "https://box.tail1.ts.net/"}]);
    for (policy, addresses, alone) in [
        ("loopback-browser", json!([]), true),
        ("desktop-managed-local", json!([]), true),
        ("remote-reachable", json!([]), false),
        // A server that does not say its addresses may have others.
        ("loopback-browser", Value::Null, false),
        ("loopback-browser", tailnet, false),
    ] {
        reaches(&mut client, policy, addresses.clone());
        assert_eq!(client.shows(only), alone, "{policy}, {addresses}");
        assert_eq!(client.shows(maybe), !alone, "{policy}, {addresses}");
    }
    reaches(&mut client, "remote-reachable", others());
    assert!(client.shows("The devices of this private network can call this address."));
    assert!(client.mentions("The devices of your Tailscale network can call this address"));
    let texts = client.texts();
    let advice = texts
        .iter()
        .filter(|(text, _)| text.contains("your own proxy"));
    assert_eq!(advice.count(), 1);
    // Each is masked, shown and copied like the first.
    let masked = "http://192.168.1.20:3773/api/hooks/issues/\u{2022}";
    assert!(client.mentions(masked) && !client.mentions("first-token"));
    for host in ["192.168.1.20:3773", "100.90.1.2:3773"] {
        let copied = client.click_named(&format!("Copy the webhook URL at {host}"));
        let whole = format!("http://{host}/api/hooks/issues/first-token");
        assert_eq!(copied, Some(whole.clone()));
        assert!(client.shows("Copy"), "another address says it was copied");
        client.click_named("Show the webhook URL");
        assert!(client.shows(&whole));
        client.click_named("Hide the webhook URL");
    }
    client.click_named("Rotate the webhook URL");
    client.click("Rotate");
    asked(&mut client, ROTATE);
    let dead = client.click_named("Copy the webhook URL at 192.168.1.20:3773");
    assert_eq!(dead, None);
}

/// Whether a screen reader is told of `text` as it comes.
fn announced(client: &Client, text: &str) -> bool {
    let mut said = client
        .harness
        .query_all_by(|node| node.value().as_deref() == Some(text));
    let node = said.next().expect(text).accesskit_node();
    node.live() == egui::accesskit::Live::Polite
}

#[test]
fn an_older_server_does_not_have_the_agent_distrust_a_request() {
    let distrusts = "The agent is told not to trust what came with a request.";
    let mut client = page();
    edit(&mut client, "issues");
    assert!(client.shows(distrusts));
    client.press(Key::Escape);
    configure(&mut client, json!({}), Value::Null);
    edit(&mut client, "daily");
    client.click("On webhook");
    assert!(!client.mentions("told not to trust"));
    assert!(client.mentions("as if you had written it: the agent is not told to distrust it."));
}

#[test]
fn the_access_said_is_the_one_a_run_has() {
    let unasked = "the agent acts without asking";
    let mut client = page();
    let warned = |client: &mut Client, more: Value| {
        let mut task = issues();
        let fields = task.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        client.press(Key::Escape);
        list(client, &[task]);
        edit(client, "issues");
        let texts = client.texts();
        let said = texts
            .iter()
            .find(|(text, _)| text.contains("nobody watching"));
        said.expect("the warning").0.clone()
    };
    edit(&mut client, "issues");
    let asks = json!({"runtimeMode": "approval-required"});
    assert!(!warned(&mut client, asks).contains(unasked));
    // A task tied to a thread runs with the thread's access, not its own.
    let tied = json!({"threadId": "t", "threadMode": "continue",
        "runtimeMode": "approval-required"});
    let said = warned(&mut client, tied.clone());
    assert!(said.starts_with("An accepted request runs the agent in this task's thread"));
    assert!(said.contains("with that thread's own access"), "{said}");
    for (mode, acts) in [("full-access", true), ("approval-required", false)] {
        let thread = crate::model::Thread {
            id: "t".into(),
            runtime_mode: mode.into(),
            ..Default::default()
        };
        client.app().state.threads = vec![Arc::new(thread)].into();
        let said = warned(&mut client, tied.clone());
        assert_eq!(said.contains(unasked), acts, "{mode}: {said}");
        assert!(!said.contains("own access"), "{said}");
    }
    // A task that moves to another project leaves its thread behind.
    client.click_named("Project");
    client.click("Yuna");
    assert!(client.mentions("The first accepted request starts a thread"));
    // One thread for every run, which the first will start.
    for mode in ["continue", "fresh_session"] {
        let said = warned(&mut client, json!({"threadMode": mode}));
        assert!(said.starts_with("The first accepted request starts a thread, and the others go"));
        assert!(said.contains(unasked), "{said}");
    }
    // A server that does not say it: a new thread each time.
    let said = warned(&mut client, json!({"threadMode": null}));
    assert!(said.starts_with("An accepted request starts a thread with nobody watching, and"));
}

#[test]
fn a_gate_script_that_requests_do_not_go_through_is_said() {
    let gate = "This task's gate script does not check requests";
    let mut client = page();
    edit(&mut client, "issues");
    assert!(!client.mentions(gate));
    client.press(Key::Escape);
    let mut gated = daily();
    gated["gateScript"] = json!("test -f ready");
    list(&mut client, &[gated]);
    edit(&mut client, "daily");
    assert!(!client.mentions(gate), "a daily run goes through it");
    client.click("On webhook");
    assert!(client.mentions(gate));
}

#[test]
fn a_screen_reader_has_the_warnings_the_notes_and_the_errors() {
    let mut client = page();
    edit(&mut client, "issues");
    for part in [
        "nobody watching",
        "The server may answer others",
        "Run only when every filter matches.",
        "Reject requests without a valid HMAC-SHA256 signature",
        "The secret is stored on the server",
        "Edit task",
        "Run a prompt automatically",
    ] {
        assert!(client.mentions(part) && spoken(&client, part), "{part}");
    }
    // The address, but its token only once it is shown.
    assert!(spoken(&client, "http://127.0.0.1:3773/api/hooks/issues/"));
    assert!(!spoken(&client, "first-token"));
    client.click_named("Show the webhook URL");
    assert!(spoken(&client, URL));
    client.click_named("Hide the webhook URL");
    assert!(!spoken(&client, "first-token"));
    fill(&mut client, "Signature secret", "hunter2");
    assert!(!spoken(&client, "hunter2"));
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    client.answer(&key, Err("Unknown project."));
    assert!(announced(
        &client,
        "Could not save scheduled task: Unknown project."
    ));
    assert!(!announced(&client, "Edit task"));
    client.click_named("Rotate the webhook URL");
    assert!(spoken(&client, "Rotate this webhook URL?"));
    assert!(spoken(&client, "The current URL stops working at once."));
    client.press(Key::Escape);
    client.press(Key::Escape);
    let key = ask_deliveries(&mut client);
    client.answer(&key, Ok(received()));
    // On the button that opens the request, where the same words may stand on another.
    let reason = "body.action is \"closed\".";
    let opens = client.harness.get_by(|node| {
        let name = node.label().unwrap_or_default();
        name.starts_with("Filtered, POST")
    });
    assert!(opens.accesskit_node().label().unwrap().ends_with(reason));
}

#[test]
fn a_rotation_is_confirmed_and_shows_the_new_url() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click_named("Copy the webhook URL");
    client.click_named("Rotate the webhook URL");
    assert!(client.shows("Rotate this webhook URL?"));
    assert!(client.mentions("The current URL stops working at once."));
    // The key that opened it does not answer it, and Escape gives up this dialog alone.
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    client.press(Key::Escape);
    assert!(!client.shows("Rotate this webhook URL?") && editing(&mut client));
    assert_eq!(client.focused().as_deref(), Some("Rotate the webhook URL"));
    assert_eq!(client.sent(), []);

    client.press(Key::Enter);
    assert!(client.shows("Rotate this webhook URL?"));
    client.press(Key::Tab);
    client.press(Key::Enter);
    let (key, input) = asked(&mut client, ROTATE);
    assert_eq!(input, json!({"id": "issues"}));
    // The address on its way out is not copied, nor replaced twice.
    assert!(client.shows("Rotating\u{2026}"));
    client.press(Key::Enter);
    assert!(!client.shows("Rotate this webhook URL?"));
    assert_eq!(client.click_named("Copy the webhook URL"), None);
    let mut rotated = issues();
    rotated["webhook"] = endpoint("second-token");
    client.answer(&key, Ok(json!({"task": rotated})));
    assert!(client.shows("Rotate") && !client.shows("Copied"));
    assert_eq!(client.focused().as_deref(), Some("Rotate the webhook URL"));
    let copied = client.click_named("Copy the webhook URL");
    assert_eq!(
        copied.as_deref(),
        Some("http://127.0.0.1:3773/api/hooks/issues/second-token")
    );
}

#[test]
fn a_rotation_that_fails_says_so_where_it_was_asked() {
    let mut client = page();
    let rotate = |client: &mut Client| {
        edit(client, "issues");
        client.click_named("Rotate the webhook URL");
        client.click("Rotate");
        asked(client, ROTATE).0
    };
    let key = rotate(&mut client);
    client.answer(&key, Err("The database is locked."));
    assert!(client.shows("Could not rotate webhook URL: The database is locked."));
    assert_eq!(client.toasts(), Vec::<String>::new());
    let copied = client.click_named("Copy the webhook URL");
    assert_eq!(copied.as_deref(), Some(URL));
    // The editor closed, and opened again on the same task: the answer is not its own.
    let key = rotate(&mut client);
    client.press(Key::Escape);
    edit(&mut client, "issues");
    client.answer(&key, Err(NO_RECEIPT));
    assert_eq!(client.toasts(), ["Could not rotate webhook URL"]);
    assert_eq!(draft(&mut client).error, None);
    // The connection dropped before the answer, which will not come.
    client.press(Key::Escape);
    rotate(&mut client);
    client.lose_connection();
    assert!(client.mentions("What you asked may have been done"));
    client.reconnect();
    list(&mut client, &[issues()]);
    for name in ["Copy the webhook URL", "Rotate the webhook URL"] {
        assert!(usable(&client, name), "{name}");
    }
}

#[test]
fn an_edit_sends_only_what_it_changed_of_the_webhook() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    let mut expected = json!({"id": "issues", "requireExisting": true,
        "title": "Triage new issues", "prompt": "Triage {{body.issue.title}}", "enabled": true,
        "schedule": {"type": "webhook", "maxDeliveryAgeMinutes": null,
            "signature": {"header": "x-hub-signature-256", "encoding": "hex", "prefix": "sha256="}},
        "projectId": "p", "threadId": null, "workspaceStrategy": {"type": "root"},
        "modelSelection": {"instanceId": "codex", "model": "gpt-6", "options": null},
        "runtimeMode": "full-access", "interactionMode": "default", "creationSource": "web"});
    assert_eq!(input, expected);
    assert!(client.shows("Saving\u{2026}"));

    client.press(Key::Escape);
    assert!(editing(&mut client), "a save on its way was left");
    let mut client = page();
    edit(&mut client, "issues");
    client.click_named("Remove filter 1");
    fill(&mut client, "Filter 1 value", "pull_request");
    client.click("Add filter");
    client.type_text("query.dry-run");
    fill(&mut client, "Coalesce key", "{{body.issue.id}}");
    fill(&mut client, "Coalesce window", "60");
    fill(&mut client, "Signature prefix", "");
    fill(&mut client, "Signature secret", "hunter2");
    client.click_named("Filter 2 test");
    client.click("exists");
    client.click_named("Signature encoding");
    client.click("base64");
    client.click("Save task");
    let (key, input) = asked(&mut client, SAVE);
    expected["schedule"] = json!({"type": "webhook", "maxDeliveryAgeMinutes": null,
        "signature": {"header": "x-hub-signature-256", "encoding": "base64", "prefix": "",
            "secret": "hunter2"},
        "filters": [
            {"path": "headers.x-github-event", "op": "equals", "value": "pull_request"},
            {"path": "query.dry-run", "op": "exists"}],
        "dedupe": {"replayKey": "{{headers.x-github-delivery}}",
            "coalesceKey": "{{body.issue.id}}", "coalesceWindowSeconds": 60}});
    assert_eq!(input, expected);
    client.answer(&key, Ok(json!({"task": issues()})));
    assert!(!editing(&mut client));
    assert_eq!(client.toasts(), Vec::<String>::new());
}

#[test]
fn a_form_that_would_be_refused_is_not_sent() {
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Filter 2 path", "header.x");
    client.click("Save task");
    assert!(client.shows("Filter 2 needs a path under body, headers or query, and a value."));
    fill(&mut client, "Filter 2 path", "headers.x");
    fill(&mut client, "Duplicate request key", "delivery");
    client.click("Save task");
    assert!(client.shows("Duplicate request key must contain a valid request placeholder."));
    fill(&mut client, "Duplicate request key", "");
    fill(&mut client, "Signature header", "");
    client.click("Save task");
    assert!(client.shows("Enter the signature header and secret."));
    assert_eq!(client.sent(), []);
}

#[test]
fn a_refusal_stays_in_the_form_with_what_was_typed() {
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Name", "Triage");
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    client.answer(&key, Err("Unknown project."));
    assert!(client.shows("Could not save scheduled task: Unknown project."));
    assert_eq!(draft(&mut client).title, "Triage");
    // One that may have been done says so, in the page's own words.
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    client.click("Saving\u{2026}");
    assert_eq!(client.sent(), [], "saved twice");
    client.answer(&key, Err(NO_RECEIPT));
    assert!(client.mentions("What you asked may have been done: look at the task"));
    // Saved again, and answered once its page is closed.
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    client.app().settings_page = None;
    client.steps(2);
    client.answer(&key, Err("Unknown project."));
    assert_eq!(client.toasts(), ["Could not save scheduled task"]);
}

#[test]
fn a_late_answer_does_not_close_a_form_opened_since() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    client.app().settings_page = None;
    client.steps(2);
    client.open(SCHEDULED_TASKS_PAGE);
    edit(&mut client, "daily");
    client.answer(&key, Ok(json!({"task": issues()})));
    assert_eq!(draft(&mut client).title, "Check the logs");
}

#[test]
fn the_secret_goes_one_way() {
    let mut client = page();
    edit(&mut client, "issues");
    assert!(client.shows("Unchanged"));
    fill(&mut client, "Signature secret", "hunter2");
    assert!(!client.mentions("hunter2"));
    assert_eq!(draft(&mut client).webhook.secret.as_str(), "hunter2");
    client.press(Key::Escape);
    edit(&mut client, "issues");
    assert!(draft(&mut client).webhook.secret.is_empty());
    // Undo does not bring back what an earlier form was told.
    client.click_named("Signature secret");
    undo(&mut client);
    assert!(draft(&mut client).webhook.secret.is_empty());
    // A connection that drops takes it too, and says so.
    client.type_text("hunter2");
    // Long enough for a text field to remember it.
    client.pass(2.0);
    client.lose_connection();
    assert!(draft(&mut client).webhook.secret.is_empty());
    let again = "The connection dropped, and took the secret you typed. Type it again before you \
                 save.";
    assert!(client.shows(again));
    client.reconnect();
    client.click_named("Signature secret");
    undo(&mut client);
    assert!(draft(&mut client).webhook.secret.is_empty());
    // Another device ended the secret: the stored one is no longer there to be kept.
    let mut client = page();
    edit(&mut client, "issues");
    let mut unsigned = issues();
    unsigned["webhook"]["hasSecret"] = json!(false);
    list(&mut client, &[unsigned]);
    assert!(client.shows("Shared secret"));
    client.click("Save task");
    assert!(client.shows("Enter the signature header and secret."));
    // Turned off, it is forgotten by the server: said before it is done.
    list(&mut client, &[issues()]);
    client.click_named("Require signature");
    assert!(client.shows("Saving forgets the stored secret."));
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    assert_eq!(input["schedule"]["signature"], Value::Null);
}

#[test]
fn a_new_webhook_says_what_it_does_and_when_its_url_comes() {
    let mut client = page();
    client.click("New task");
    assert_eq!(client.focused().as_deref(), Some("Name"));
    client.type_text("Deploys");
    assert!(!client.mentions("nobody watching"));
    client.click("On webhook");
    assert!(client.mentions("An accepted request starts a thread with nobody watching"));
    assert!(client.mentions("the agent acts without asking"));
    assert!(client.mentions("{{body.issue.title}} becomes the title of the issue"));
    assert!(client.shows("The URL appears after you save. Edit the task again to copy it."));
    assert!(!client.has_named("Copy the webhook URL"));
    draft(&mut client).model = serde_json::from_value(issues()["modelSelection"].clone()).ok();
    client.steps(1);
    client.click("Create task");
    let (key, input) = asked(&mut client, SAVE);
    assert_eq!(input["prompt"], "Handle this webhook:\n{{body}}");
    let schedule = json!({"type": "webhook", "signature": null, "maxDeliveryAgeMinutes": null});
    assert_eq!(input["schedule"], schedule);
    assert!(input.get("id").is_none() && input.get("requireExisting").is_none());
    client.answer(&key, Ok(json!({"task": issues()})));
    assert!(!editing(&mut client));
}

#[test]
fn a_task_becomes_a_webhook_and_back() {
    let mut client = page();
    edit(&mut client, "daily");
    client.click("On webhook");
    assert!(client.mentions("nobody watching"));
    // What the task says already stays.
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    assert_eq!(input["prompt"], "Read last night's logs.");
    assert_eq!(
        input["schedule"],
        json!({"type": "webhook", "signature": null, "maxDeliveryAgeMinutes": null,
            "filters": [], "dedupe": {}})
    );

    let mut client = page();
    edit(&mut client, "issues");
    client.click("Every interval");
    assert!(client.mentions("Saving ends this task's webhook URL, its secret and its filters."));
    assert!(!client.has_named("Copy the webhook URL"));
    // Changed one's mind: the webhook is as it was.
    client.click("On webhook");
    assert!(!client.mentions("Saving ends"));
    assert!(client.has_named("Copy the webhook URL"));
    assert_eq!(draft(&mut client).webhook.filters.len(), 2);
    client.click("Every interval");
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    let schedule = json!({"type": "interval", "everyMs": 900_000});
    assert_eq!(input["schedule"], schedule);
}

#[test]
fn what_this_version_cannot_read_is_said_and_kept() {
    let strange = strange();
    let mut client = page_of(TALL, None, std::slice::from_ref(&strange));
    edit(&mut client, "issues");
    assert!(client.shows("Unknown filter, kept as it is: body.a, matches"));
    assert!(client.mentions("cannot read what this task does of repeated requests"));
    assert!(client.mentions("cannot read how this task checks signatures"));
    // Its age limit counts for T3 Connect's relay alone, which is not here: kept, never shown.
    assert!(!client.mentions("older than") && !client.mentions("5000"));
    client.click("Save task");
    let (key, input) = asked(&mut client, SAVE);
    let schedule = &strange["schedule"];
    assert_eq!(input["schedule"]["signature"], schedule["signature"]);
    assert_eq!(input["schedule"]["maxDeliveryAgeMinutes"], 5000);
    assert!(input["schedule"].get("dedupe").is_none());
    client.answer(&key, Err("Try again."));
    // Beside a filter that changed, it goes back as it was.
    fill(&mut client, "Filter 2 path", "body.c");
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    let mut filters = schedule["filters"].clone();
    filters[1]["path"] = json!("body.c");
    assert_eq!(input["schedule"]["filters"], filters);
}

#[test]
fn an_older_server_has_no_filters_nor_keys() {
    let mut plain = issues();
    let schedule = plain["schedule"].as_object_mut().unwrap();
    schedule.remove("filters");
    schedule.remove("dedupe");
    let mut client = page_of(TALL, None, &[plain]);
    configure(&mut client, json!({}), Value::Null);
    edit(&mut client, "issues");
    let missing = "Filters and keys against repeated requests need a newer server.";
    assert!(client.shows(missing));
    assert!(!client.shows("Add filter") && !client.has_named("Coalesce key"));
    assert!(!client.has_named("Once"));
    client.click("Save task");
    let (key, input) = asked(&mut client, SAVE);
    assert!(input["schedule"].get("filters").is_none());
    assert!(input["schedule"].get("dedupe").is_none());
    client.answer(&key, Err("Try again."));
    // Typed before the server was replaced by an older one, which would drop it without a word.
    draft(&mut client).webhook.coalesce_key = "{{body.id}}".into();
    client.steps(2);
    client.click("Save task");
    assert!(client.mentions("need a newer server. Remove them, or update it."));
    assert_eq!(client.sent(), []);
    fill(&mut client, "Coalesce key", "");
    client.click("Save task");
    asked(&mut client, SAVE);

    // A task that has them shows them: its server takes them, whatever it says of itself.
    let mut client = page();
    configure(&mut client, json!({}), Value::Null);
    edit(&mut client, "issues");
    client.click_named("Remove filter 2");
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    assert_eq!(input["schedule"]["filters"].as_array().unwrap().len(), 1);
}

#[test]
fn a_policy_that_refuses_webhooks_leaves_a_way_out() {
    let mut blocked = issues();
    let words = "Acme's policy does not allow webhook tasks.";
    blocked["blockedByPolicy"] = json!(words);
    let mut client = page_of(TALL, None, &[blocked, daily()]);
    let policy = json!({"organization": "Acme", "limits": {"webhookTasks": false}});
    configure(&mut client, json!({"oneTimeSchedules": true}), policy);
    assert!(client.shows(&format!("On webhook \u{b7} {words}")));
    edit(&mut client, "daily");
    assert!(client.shows(words));
    client.click("On webhook");
    assert!(client.has_named("Run at"), "a webhook was chosen");
    client.press(Key::Escape);

    edit(&mut client, "issues");
    assert!(client.mentions("or turn it off, to save it."));
    assert!(!client.has_named("Copy the webhook URL"));
    client.click("Save task");
    assert_eq!(client.sent(), []);
    client.click_named("Enabled");
    assert!(client.has_named("Copy the webhook URL"));
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    assert_eq!(input["enabled"], false);
}

#[test]
fn a_connection_that_only_reads_is_told_what_it_cannot_do() {
    // The server keeps the address from it.
    let mut hidden = issues();
    hidden.as_object_mut().unwrap().remove("webhook");
    let mut client = page_of(TALL, Some(&["orchestration:read"]), &[hidden]);
    edit(&mut client, "issues");
    assert!(client.mentions("shows the URL only to a connection with the orchestration:operate"));
    assert!(client.shows("This connection does not have the orchestration:operate scope."));
    client.click("Save task");
    assert_eq!(client.sent(), []);
    assert!(editing(&mut client));
}

#[test]
fn a_task_that_is_gone_is_not_saved() {
    let mut client = page();
    edit(&mut client, "issues");
    list(&mut client, &[daily()]);
    assert!(client.shows("This scheduled task no longer exists."));
    client.click("Save task");
    assert_eq!(client.sent(), []);
    assert!(editing(&mut client));
}

#[test]
fn the_deliveries_say_what_became_of_each_request() {
    let mut client = page();
    client.click_named("Actions for Triage new issues");
    client.click("Deliveries");
    let (key, input) = asked(&mut client, LIST);
    assert_eq!(input, json!({"id": "issues", "acceptAnyOutcome": true}));
    assert!(client.shows("Deliveries \u{b7} Triage new issues"));
    assert!(client.shows("Loading deliveries\u{2026}"));
    client.answer(&key, Ok(received()));
    for said in [
        "Accepted",
        "1 empty placeholder",
        "Filtered",
        "body.action is \"closed\".",
        "Bad signature",
        "The signature does not match.",
        "Opened window",
        "waiting for quota",
        "1 more request, which this version cannot read.",
    ] {
        assert!(client.shows(said), "{said}: {:?}", client.texts());
    }
    client.click("Refresh");
    let (key, _) = asked(&mut client, LIST);
    assert!(
        client.shows("Accepted"),
        "the list went as it was asked again"
    );
    client.answer(&key, Ok(json!({"deliveries": []})));
    assert!(client.shows("No requests yet."));
}

#[test]
fn a_delivery_shows_what_the_server_kept() {
    let mut client = page();
    deliveries(&mut client);
    client.click("Accepted");
    let (key, input) = asked(&mut client, DETAIL);
    let wanted = json!({"id": "issues", "deliveryId": "d1", "acceptAnyOutcome": true});
    assert_eq!(input, wanted);
    assert!(client.shows("Loading delivery\u{2026}"));
    client.answer(&key, Ok(whole("d1", json!({}))));
    for said in [
        "Signature verified",
        "Prompt for the agent",
        "Triage <webhook-data-1>The window flickers</webhook-data-1>",
        "Empty placeholders: body.issue.milestone",
        "authorization: [redacted]\nx-github-event: issues",
        "token=[redacted]",
        "Body (truncated)",
        "The server kept the first 28 B of 87.9 KB.",
    ] {
        assert!(client.shows(said), "{said}: {:?}", client.texts());
    }
    client.click("Back");
    client.click("Opened window");
    let (key, _) = asked(&mut client, DETAIL);
    let waiting = json!({"pendingWindow": true, "renderedPrompt": null, "query": "", "body": "",
        "bodyTruncated": false, "bodyBytes": 0, "missingFields": []});
    client.answer(&key, Ok(whole("d4", waiting)));
    assert!(client.shows("Run scheduled when the window closes; no run started yet."));
    assert!(client.shows("(empty)") && !client.shows("Query"));
    client.click("Done");
    assert!(client.app().scheduled.deliveries.is_none());
}

#[test]
fn a_delivery_that_does_not_come_says_why() {
    let open = |client: &mut Client| {
        client.click("Accepted");
        asked(client, DETAIL).0
    };
    let dropped = "The connection dropped before the answer came.";
    let mut client = page();
    deliveries(&mut client);
    let key = open(&mut client);
    client.answer(&key, Err("Webhook delivery not found."));
    assert!(client.shows("Webhook delivery not found."));
    assert!(!client.mentions("Loading delivery"));
    client.click("Back");
    assert!(!client.mentions("not found"));
    let key = open(&mut client);
    client.answer(&key, Err(NO_RECEIPT));
    assert!(client.mentions(dropped));
    client.click("Back");
    open(&mut client);
    client.lose_connection();
    assert!(client.mentions(dropped) && !client.mentions("Loading delivery"));
    // The list was there already: it stays.
    client.click("Back");
    assert!(client.shows("Accepted") && !client.mentions(dropped));
}

#[test]
fn an_error_is_red_and_the_reason_of_a_filter_is_not() {
    let mut client = page();
    deliveries(&mut client);
    let (red, muted) = (theme::error_foreground(), theme::muted_foreground());
    let refused = "The signature does not match.";
    let filtered = "body.action is \"closed\".";
    assert_eq!(color(&client, refused), red);
    assert_eq!(color(&client, filtered), muted);
    for (label, outcome, error, wanted) in [
        ("Bad signature", "rejected_signature", refused, red),
        ("Filtered", "filtered", filtered, muted),
    ] {
        client.click(label);
        let (key, _) = asked(&mut client, DETAIL);
        let more = json!({"error": error, "outcome": outcome, "renderedPrompt": null});
        client.answer(&key, Ok(whole("d", more)));
        assert_eq!(color(&client, error), wanted, "{label}");
        assert!(client.shows("No run was started for this request."));
        client.click("Back");
    }
}

#[test]
fn a_prompt_that_the_log_cut_is_said_to_be() {
    let cut = "The log keeps only the first 65,536 characters of a prompt: the agent may have \
               been given more.";
    let mut client = page();
    deliveries(&mut client);
    for (length, said) in [(65_534, false), (65_535, true), (65_536, true)] {
        client.click("Accepted");
        let (key, _) = asked(&mut client, DETAIL);
        let more = json!({"renderedPrompt": "p".repeat(length)});
        client.answer(&key, Ok(whole("d1", more)));
        assert_eq!(client.shows(cut), said, "{length}");
        client.click("Back");
    }
}

#[test]
fn a_run_that_failed_is_said_on_the_request_that_started_it() {
    let at = |minutes: i64| {
        let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
        json!(at.to_rfc3339())
    };
    let mut failed = issues();
    failed["lastRunStatus"] = json!("failed");
    failed["lastRunError"] = json!("The workspace could not be prepared.");
    failed["lastRunAt"] = at(8);
    let mut client = page_of(TALL, None, &[failed.clone()]);
    let answer = json!({"deliveries": [
        delivery("window", "accepted", json!({"receivedAt": at(3), "pendingWindow": true})),
        // It waits for its turn.
        delivery("next", "accepted", json!({"receivedAt": at(5), "method": "PUT"})),
        delivery("filtered", "filtered", json!({"receivedAt": at(8)})),
        delivery("ran", "accepted", json!({"receivedAt": at(9), "method": "POST"})),
        delivery("before", "accepted", json!({"receivedAt": at(20), "method": "PATCH"})),
    ]});
    let key = ask_deliveries(&mut client);
    client.answer(&key, Ok(answer));
    let said = "The task's last run, which began after this request, failed: The workspace could \
                not be prepared.";
    let texts = client.texts();
    let found: Vec<_> = texts.iter().filter(|(text, _)| text == said).collect();
    let [(_, rect)] = found[..] else {
        panic!("{texts:?}")
    };
    assert_eq!(color(&client, said), theme::error_foreground());
    // Between the method of its own request and that of the one before.
    assert!(place(&client, "POST").bottom() <= rect.top());
    assert!(rect.bottom() <= place(&client, "PATCH").top());
    let mut open = |method: &str, id: &str| {
        client.click(method);
        let (key, _) = asked(&mut client, DETAIL);
        client.answer(&key, Ok(whole(id, json!({}))));
        let shown = client.shows(said);
        client.click("Back");
        shown
    };
    assert!(open("POST", "ran"));
    assert!(!open("PATCH", "before") && !open("PUT", "next"));
    // The run that follows it worked.
    failed["lastRunStatus"] = json!("succeeded");
    list(&mut client, &[failed]);
    assert!(!client.shows(said));
}

/// The server says that a run succeeded as soon as its message left: the agent may be yet to read
/// it, or at work.
#[test]
fn a_run_succeeded_only_once_its_agent_is_done() {
    for (fields, said) in [
        (json!({"lastRunStatus": "succeeded"}), "succeeded"),
        (
            json!({"lastRunStatus": "succeeded", "lastRunQueued": true}),
            "queued",
        ),
        (
            json!({"lastRunStatus": "succeeded", "lastRunInProgress": true}),
            "running",
        ),
        // Its message still waits: it is not the run that goes.
        (
            json!({"lastRunStatus": "succeeded", "lastRunQueued": true, "lastRunInProgress": true}),
            "queued",
        ),
        (json!({"lastRunStatus": "running"}), "running"),
        (
            json!({"lastRunStatus": "failed", "lastRunInProgress": true}),
            "failed",
        ),
        (
            json!({"lastRunStatus": "succeeded", "lastRunQueued": false, "lastRunInProgress": null}),
            "succeeded",
        ),
    ] {
        let mut ran = daily();
        for (key, value) in fields.as_object().expect("fields") {
            ran[key] = value.clone();
        }
        let client = page_of(TALL, None, &[ran]);
        let texts = client.texts();
        let ends = |(text, _): &(String, Rect)| text.ends_with(&format!(" \u{b7} {said}"));
        assert!(texts.iter().any(ends), "{fields}: {texts:?}");
    }
}

#[test]
fn a_late_delivery_does_not_replace_the_one_opened_since() {
    let mut client = page();
    deliveries(&mut client);
    client.click("Accepted");
    let (late, _) = asked(&mut client, DETAIL);
    client.click("Back");
    client.answer(&late, Ok(whole("d1", json!({}))));
    assert!(client.shows("Refresh"), "a late answer opened a request");
    client.click("Filtered");
    let (key, _) = asked(&mut client, DETAIL);
    client.answer(&late, Ok(whole("d1", json!({"body": "the first"}))));
    assert!(client.shows("Loading delivery\u{2026}"));
    client.answer(&key, Ok(whole("d2", json!({"body": "the second"}))));
    assert!(client.shows("the second"));
}

#[test]
fn deliveries_that_do_not_come_say_why() {
    let mut client = page();
    let key = ask_deliveries(&mut client);
    client.answer(&key, Err(UNKNOWN_REQUEST));
    assert!(client.mentions("This server is too old to show the requests it received."));
    client.click("Refresh");
    let (key, _) = asked(&mut client, LIST);
    client.answer(&key, Ok(json!({"unexpected": true})));
    assert!(client.shows("The server's answer could not be read."));
    client.click("Refresh");
    asked(&mut client, LIST);
    client.lose_connection();
    assert!(client.mentions("The connection dropped before the answer came."));
    // Nothing can be asked until it is back.
    assert!(!usable(&client, "Refresh"));
    client.reconnect();
    assert!(usable(&client, "Refresh"));
    client.click("Refresh");
    let (key, _) = asked(&mut client, LIST);
    client.answer(&key, Ok(received()));
    assert!(client.shows("Accepted") && !client.mentions("dropped"));
}

#[test]
fn a_connection_that_drops_ends_what_was_on_its_way() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("Save task");
    asked(&mut client, SAVE);
    client.lose_connection();
    assert!(client.mentions("What you asked may have been done"));
    assert!(client.shows("Save task") && !client.shows("Saving\u{2026}"));
    assert!(!usable(&client, "Save task"));
    client.press(Key::Escape);
    assert!(!editing(&mut client));
}

#[test]
fn the_list_is_followed_while_something_shows_it() {
    let mut client = page();
    client.app().settings_page = None;
    client.steps(2);
    assert_eq!(client.sent(), [Sent::Stop(STREAM.into())]);
    // One value was on its way.
    list(&mut client, &[]);
    client.open(SCHEDULED_TASKS_PAGE);
    assert_eq!(client.sent(), [stream()]);
    assert!(client.shows("Triage new issues"));
    // A server that refuses is not asked at every frame, but is as the page opens again.
    client.answer(STREAM, Err(UNKNOWN_REQUEST));
    assert!(client.shows("Could not load scheduled tasks"));
    client.steps(5);
    assert_eq!(client.sent(), []);
    client.app().settings_page = None;
    client.steps(2);
    client.open(SCHEDULED_TASKS_PAGE);
    assert_eq!(client.sent(), [stream()]);
}

#[test]
fn another_server_starts_everything_anew() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    client.lose_connection();
    client.app().forget_server();
    client.app().connect.server = "https://pluto.example.org".into();
    client.reconnect();
    assert_eq!(client.sent(), [stream()]);
    assert!(!editing(&mut client));
    assert!(client.shows("Loading scheduled tasks\u{2026}"));
    configure(&mut client, json!({}), Value::Null);
    list(&mut client, &[issues()]);
    edit(&mut client, "issues");
    let reach = "Works wherever this environment's address is reachable";
    assert!(client.mentions(reach) && !client.mentions("Funnel"));
    client.click("Save task");
    asked(&mut client, SAVE);
    client.answer(&key, Ok(json!({"task": issues()})));
    assert!(
        editing(&mut client),
        "an answer from the last server closed it"
    );
}

#[test]
fn an_escape_closes_one_thing_at_a_time() {
    let mut client = page();
    client.click_named("Actions for Triage new issues");
    client.press(Key::Escape);
    assert!(client.app().scheduled.menu.is_none());
    assert_eq!(client.app().settings_page, Some(SCHEDULED_TASKS_PAGE));
    edit(&mut client, "issues");
    client.click_named("Filter 1 test");
    assert!(client.shows("does not equal"));
    client.press(Key::Escape);
    assert!(!client.shows("does not equal") && editing(&mut client));
    client.press(Key::Escape);
    assert!(!editing(&mut client));
    assert_eq!(client.app().settings_page, Some(SCHEDULED_TASKS_PAGE));
    deliveries(&mut client);
    client.press(Key::Escape);
    assert!(client.app().scheduled.deliveries.is_none());
    assert_eq!(client.app().settings_page, Some(SCHEDULED_TASKS_PAGE));
    client.press(Key::Escape);
    assert_eq!(client.app().settings_page, None);
}

#[test]
fn a_click_beside_the_form_keeps_what_was_typed() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("New task");
    assert_eq!(draft(&mut client).title, "Triage new issues");
}

#[test]
fn the_form_is_filled_by_the_keyboard_alone() {
    let mut client = page_of(WIDE, None, &[issues(), daily()]);
    edit(&mut client, "issues");
    assert_eq!(client.focused().as_deref(), Some("Name"));
    let reached = client.tabs(28);
    assert_eq!(
        reached,
        [
            "Project",
            "Workspace",
            "Prompt",
            "Model",
            "At a time",
            "Once",
            "Every interval",
            "On webhook",
            "Show the webhook URL",
            "Copy the webhook URL",
            "Rotate the webhook URL",
            "Filter 1 path",
            "Filter 1 test",
            "Filter 1 value",
            "Remove filter 1",
            "Filter 2 path",
            "Filter 2 test",
            "Filter 2 value",
            "Remove filter 2",
            "Add filter",
            "Duplicate request key",
            "Coalesce key",
            "Coalesce window",
            "Require signature",
            "Signature header",
            "Signature prefix",
            "Signature encoding",
            "Signature secret",
        ]
    );
    assert_eq!(
        client.tabs(5),
        ["Enabled", "Cancel", "Save task", "Close", "Name"]
    );
}

#[test]
fn the_keyboard_comes_back_from_a_menu_and_from_a_request() {
    let mut client = page();
    edit(&mut client, "issues");
    let test = |client: &mut Client| draft(client).webhook.filters[0].test;
    let before = test(&mut client);
    while client.focused().as_deref() != Some("Filter 1 test") {
        client.press(Key::Tab);
    }
    client.press(Key::Enter);
    client.press(Key::Escape);
    client.steps(1);
    assert_eq!(client.focused().as_deref(), Some("Filter 1 test"));
    client.press(Key::Enter);
    assert!(client.shows("does not equal"));
    assert_eq!(
        test(&mut client),
        before,
        "one key opened the menu and chose"
    );
    client.press(Key::Tab);
    assert_eq!(client.focused().as_deref(), Some("equals"));
    client.steps(1);
    client.ring();
    client.press(Key::Enter);
    client.steps(2);
    assert!(!client.shows("does not equal"));
    assert_ne!(test(&mut client), before);
    assert_eq!(client.focused().as_deref(), Some("Filter 1 test"));
    client.press(Key::Escape);

    deliveries(&mut client);
    while !client
        .focused()
        .is_some_and(|name| name.starts_with("Filtered, POST"))
    {
        client.press(Key::Tab);
    }
    client.press(Key::Enter);
    let (key, _) = asked(&mut client, DETAIL);
    client.answer(&key, Ok(whole("d2", json!({}))));
    assert_eq!(client.focused().as_deref(), Some("Back"));
    client.press(Key::Enter);
    client.steps(2);
    let back = client.focused().unwrap_or_default();
    assert!(back.starts_with("Filtered, POST"), "{back}");
}

#[test]
fn a_press_of_the_pointer_leaves_the_form_where_it_is_scrolled() {
    let mut client = page_of(WIDE, None, &[issues()]);
    edit(&mut client, "issues");
    scroll(&mut client, -5000.0);
    let before = place(&client, "Enabled");
    client.click_named("Enabled");
    client.steps(3);
    assert_eq!(place(&client, "Enabled"), before);
    assert!(!draft(&mut client).enabled);
}

#[test]
fn a_dialog_begins_at_its_top_and_follows_the_keyboard() {
    let mut client = page_of(WIDE, None, &[issues(), daily()]);
    edit(&mut client, "issues");
    let top = place(&client, "Project");
    scroll(&mut client, -5000.0);
    assert!(place(&client, "Project").bottom() < 0.0);
    client.press(Key::Escape);
    edit(&mut client, "issues");
    client.ring();
    assert_eq!(place(&client, "Project"), top);
    // Given to a field drawn under the last one.
    while client.focused().as_deref() != Some("Add filter") {
        client.press(Key::Tab);
    }
    for number in 3..9 {
        client.press(Key::Enter);
        client.steps(2);
        let path = format!("Filter {number} path");
        assert_eq!(client.focused(), Some(path));
        client.ring();
        while client.focused().as_deref() != Some("Add filter") {
            client.press(Key::Tab);
        }
    }
    client.press(Key::Escape);

    let many: Vec<_> = (0..40)
        .map(|number| delivery(&format!("d{number}"), "filtered", json!({})))
        .collect();
    let key = ask_deliveries(&mut client);
    client.answer(&key, Ok(json!({"deliveries": many})));
    client
        .harness
        .key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
    client.steps(2);
    client
        .harness
        .key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
    client.steps(2);
    let last = client.focused().unwrap_or_default();
    assert!(last.starts_with("Filtered, POST"), "{last}");
    client.press(Key::Enter);
    let (key, input) = asked(&mut client, DETAIL);
    assert_eq!(input["deliveryId"], "d39");
    client.answer(&key, Ok(whole("d39", json!({}))));
    assert!(client.shows("Prompt for the agent"));
    client.press(Key::Enter);
    client.steps(3);
    assert_eq!(client.focused().as_deref(), Some(last.as_str()));
    client.ring();
}

#[test]
fn a_removed_filter_gives_nothing_to_the_one_that_takes_its_place() {
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Filter 1 path", "body.first");
    client.click_named("Remove filter 1");
    client.click_named("Filter 1 path");
    undo(&mut client);
    let filters = &draft(&mut client).webhook.filters;
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].path, "headers.x-github-event");
    client.press(Key::Escape);
    edit(&mut client, "issues");
    fill(&mut client, "Filter 1 value", "closed");
    client.click_named("Remove filter 1");
    client.click_named("Filter 1 value");
    undo(&mut client);
    assert_eq!(draft(&mut client).webhook.filters[0].value, "issues");
}

#[test]
fn an_undo_does_not_bring_back_the_text_of_another_task() {
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Name", "Triage");
    fill(&mut client, "Prompt", "Triage {{body}}");
    client.press(Key::Escape);
    edit(&mut client, "daily");
    for name in ["Name", "Prompt"] {
        client.click_named(name);
        undo(&mut client);
    }
    assert_eq!(draft(&mut client).title, "Check the logs");
    assert_eq!(draft(&mut client).prompt, "Read last night's logs.");
}

#[test]
fn a_task_takes_as_many_filters_as_its_server() {
    let mut client = page_of(Vec2::new(1440.0, 4000.0), None, &[issues()]);
    edit(&mut client, "issues");
    let filters = &mut draft(&mut client).webhook.filters;
    let first = filters[0].clone();
    filters.resize(15, first);
    client.steps(3);
    for _ in 0..2 {
        client.click("Add filter");
        assert_eq!(draft(&mut client).webhook.filters.len(), 16);
    }
}

#[test]
fn nothing_is_drawn_while_nothing_happens() {
    let mut client = page();
    let long = Duration::from_secs(1);
    assert!(client.rest() > long);
    deliveries(&mut client);
    assert!(client.rest() > long);
    client.press(Key::Escape);
    edit(&mut client, "issues");
    // The keyboard is in no field, whose cursor would blink.
    client.click_named("Copy the webhook URL");
    client.steps(5);
    assert!(client.shows("Copied"));
    // Drawn again only to take "Copied" away.
    let next = client.frame(0.0);
    assert!(next > long && next < 2 * long, "{next:?}");
    client.pass(3.0);
    assert!(client.rest() > long);
}

#[test]
fn the_page_is_found_by_what_it_does() {
    let mut client = page();
    for words in ["scheduled", "webhook", "deliveries", "signature"] {
        let app = client.app();
        app.settings_search = words.into();
        client.steps(2);
        assert!(client.shows("Scheduled tasks"), "{words}");
    }
}
