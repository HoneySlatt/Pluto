//! The sign-in on a provider's page, against a server that says what each test tells it.
use eframe::egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, RepaintCause, Vec2};
use serde_json::{Value, json};

use super::super::testing::Client;
use super::FAILED;
use crate::protocol::Action;

const PAGE: &str = "https://accounts.example/authorize?state=a1";
const PASTE_ADDRESS: &str = "If the final localhost page does not load, paste its full URL here.";

pub(super) fn provider(instance: &str, driver: &str, auth: Value) -> Value {
    json!({"instanceId": instance, "driver": driver, "enabled": true, "installed": true,
        "status": "ready", "auth": auth, "models": [],
        "setup": {"canAuthenticate": true, "canInstall": false}})
}

pub(super) fn grok_build() -> Value {
    provider("cursor", "cursor", json!({"status": "unauthenticated"}))
}

/// `value` with the keys of `changes` in place of its own.
pub(super) fn with(mut value: Value, changes: Value) -> Value {
    for (key, change) in changes.as_object().expect("changes") {
        value[key] = change.clone();
    }
    value
}

pub(super) fn idle(instance: &str) -> Value {
    json!({"instanceId": instance, "phase": "idle", "flowId": null, "authorizationUrl": null,
        "expiresAt": null, "message": null, "interaction": null})
}

/// The cause of a refused request, `ProviderSetupError` as the server encodes it.
pub(super) fn refusal(detail: &str) -> Value {
    json!({"_tag": "Fail", "error": {"_tag": "ProviderSetupError", "instanceId": "cursor",
        "operation": "respond", "detail": detail}})
}

/// The cause of a refusal that says nothing: its message is made by T3's own client.
pub(super) fn unnamed() -> Value {
    json!({"_tag": "Fail", "error": {"_tag": "EnvironmentScopeRequiredError"}})
}

/// The cause that ends a request the server does not know (`RpcServer`).
pub(super) fn unknown_request(method: &str) -> Value {
    json!({"_tag": "Die", "defect": format!("Unknown request tag: {method}")})
}

/// Flow `flow` waits for `interaction`.
pub(super) fn waiting(flow: &str, interaction: Value) -> Value {
    let changes = json!({"phase": "waiting", "flowId": flow, "interaction": interaction});
    with(idle("cursor"), changes)
}

pub(super) fn browser(changes: Value) -> Value {
    let page = json!({"type": "browser", "id": "step", "url": PAGE, "requiresConsent": false});
    with(page, changes)
}

/// Flow `flow` waits for the address the browser ends on.
fn pasting(flow: &str) -> Value {
    waiting(flow, browser(json!({"acceptsCallback": true})))
}

/// What the page asked of the sign-in since the last look: key, method and payload; the end of
/// the subscription is "stop".
pub(super) fn asked(client: &mut Client) -> Vec<(String, &'static str, Value)> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            key,
            method,
            payload,
        }
        | Action::Stream {
            key,
            method,
            payload,
        } => method
            .starts_with("provider.auth.")
            .then_some((key, method, payload)),
        Action::StopStream(key) => {
            key.starts_with(super::KEY)
                .then_some((key, "stop", Value::Null))
        }
        _ => None,
    });
    sent.collect()
}

/// The one thing asked since the last look: its key and payload.
#[track_caller]
pub(super) fn one(client: &mut Client, wanted: &str) -> (String, Value) {
    let mut asked = asked(client);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, method, payload) = asked.remove(0);
    assert_eq!(method, wanted);
    (key, payload)
}

/// The page of `live`, whose sign-in is in `state`, and the subscription's key.
#[track_caller]
pub(super) fn opened(live: Value, state: Value) -> (Client, String) {
    let instance = live["instanceId"].as_str().expect("an id").to_owned();
    let settings = json!({"providerInstances": {
        instance.as_str(): {"driver": live["driver"], "enabled": true}}});
    let mut client = Client::new(settings, json!([live]), "codex");
    client.open_page(&instance);
    let (key, payload) = one(&mut client, "provider.auth.subscribe");
    assert_eq!(payload, json!({"instanceId": instance}));
    client.answer(&key, Ok(state));
    (client, key)
}

pub(super) fn pages(client: &Client) -> &[String] {
    &client.harness.state().provider_sign_in.opened
}

pub(super) fn copied(client: &Client) -> Option<String> {
    let commands = &client.harness.output().platform_output.commands;
    commands.iter().find_map(|command| match command {
        OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    })
}

/// Clicks the copy icon after the text `label`, and returns what it copied.
#[track_caller]
fn copy_after(client: &mut Client, label: &str, gap: f32) -> Option<String> {
    let label = client.find(label).expect("the text before the icon");
    let icon = Pos2::new(label.right() + gap + 14.0, label.center().y);
    press(client, icon);
    copied(client)
}

/// A click whose frame is the last drawn, for what a frame hands over once.
fn press(client: &mut Client, at: Pos2) {
    client.harness.event(Event::PointerMoved(at));
    client.harness.run_steps(1);
    for pressed in [true, false] {
        client.harness.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    client.harness.run_steps(1);
}

/// Types `text` in the field under `label`.
#[track_caller]
fn fill(client: &mut Client, label: &str, text: &str) {
    let label = client.find(label).expect("the field's label");
    client.click_at(label.left_bottom() + Vec2::new(30.0, 18.0));
    client.paste(text);
}

fn enter(client: &mut Client) {
    client
        .harness
        .key_press_modifiers(Modifiers::NONE, Key::Enter);
    client.harness.run_steps(3);
}

/// Whether `text` is on screen, or kept with the sign-in or the settings.
fn holds(client: &Client, text: &str) -> bool {
    let app = client.harness.state();
    let followed = app.provider_sign_in.followed.as_ref();
    let typed = followed.is_some_and(|f| f.typed.values.values().any(|v| v.contains(text)));
    typed
        || app.settings_edits.values().any(|edit| edit.contains(text))
        || app.secret_fields.holds(text)
        || app.state.config.to_string().contains(text)
        || client.texts().iter().any(|(shown, _)| shown.contains(text))
}

#[test]
fn from_the_click_to_the_signed_in_state() {
    let (mut client, stream) = opened(grok_build(), idle("cursor"));
    client.assert_shows("Setup");
    client.assert_shows("Account");
    client.assert_shows("Sign in on Workshop.");
    client.assert_hides("Cancel");

    client.click("Sign in");
    let (start, payload) = one(&mut client, "provider.auth.start");
    let wanted = json!({"instanceId": "cursor", "callbackMode": "server"});
    assert_eq!(payload, wanted);
    // Clicked again before the answer: one sign-in is enough.
    client.click("Sign in");
    assert_eq!(asked(&mut client), []);

    let starting = with(idle("cursor"), json!({"phase": "starting", "flowId": "f"}));
    client.answer(&stream, Ok(starting));
    client.assert_shows("Starting sign-in\u{2026}");
    let state = waiting("f", browser(json!({})));
    client.answer(&stream, Ok(state.clone()));
    client.answer(&start, Ok(state));
    client.assert_shows("Finish signing in in your browser.");
    client.assert_hides(PASTE_ADDRESS);
    // Nothing opens by itself.
    assert_eq!(pages(&client), [""; 0]);
    client.click("Open browser");
    assert_eq!(pages(&client), [PAGE]);
    assert_eq!(asked(&mut client), []);

    let verifying = json!({"phase": "verifying", "interaction": null});
    client.answer(&stream, Ok(with(waiting("f", Value::Null), verifying)));
    client.assert_shows("Checking your account\u{2026}");
    client.assert_hides("Open browser");
    client.answer(
        &stream,
        Ok(with(idle("cursor"), json!({"phase": "succeeded"}))),
    );
    let auth = json!({"status": "authenticated", "email": "someone@example.org"});
    client.providers(json!([provider("cursor", "cursor", auth)]));
    client.assert_shows("Signed in as");
    client.assert_shows("Change account");
    client.assert_shows("Sign out");
    // Blurred until it is asked for.
    client.assert_hides("someone@example.org");
}

#[test]
fn a_server_elsewhere_leaves_the_callback_to_the_client() {
    let (mut client, _) = opened(grok_build(), idle("cursor"));
    client.harness.state_mut().connect.server = "https://server.example".into();
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["callbackMode"], "client");
}

#[test]
fn a_page_that_needs_consent_opens_once_the_server_has_it() {
    let state = waiting("f", browser(json!({"requiresConsent": true})));
    let (mut client, stream) = opened(grok_build(), state.clone());
    let accept = json!({"instanceId": "cursor", "flowId": "f", "interactionId": "step",
        "response": {"type": "browser", "action": "accept"}});
    client.click("Open browser");
    let (consent, payload) = one(&mut client, "provider.auth.respond");
    assert_eq!(payload, accept);
    assert_eq!(pages(&client), [""; 0]);
    client.answer(&consent, Ok(state.clone()));
    assert_eq!(pages(&client), [PAGE]);

    // Refused, it stays closed.
    client.click("Open browser");
    let (consent, _) = one(&mut client, "provider.auth.respond");
    let over = "This sign-in is no longer active in this client.";
    client.fail(&consent, refusal(over));
    client.assert_shows(over);
    assert_eq!(pages(&client).len(), 1);

    // Copied, it is accepted too.
    assert_eq!(
        copy_after(&mut client, "Open browser", 18.0).as_deref(),
        Some(PAGE)
    );
    let (consent, payload) = one(&mut client, "provider.auth.respond");
    assert_eq!(payload, accept);

    // Accepted only after the flow gave way to another, it opens nothing.
    client.answer(&consent, Ok(state));
    client.click("Open browser");
    let (consent, _) = one(&mut client, "provider.auth.respond");
    let next = waiting("g", browser(json!({"url": "https://other.example/"})));
    client.answer(&stream, Ok(next));
    client.answer(&consent, Ok(Value::Null));
    assert_eq!(pages(&client).len(), 1);
}

#[test]
fn only_a_web_address_is_opened_or_copied() {
    let addresses = [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "xdg-thing:run",
        "",
    ];
    for address in addresses {
        // Asked for consent, the server does not get it either.
        let changes = json!({"url": address, "requiresConsent": true});
        let (mut client, _) = opened(grok_build(), waiting("f", browser(changes)));
        client.click("Open browser");
        client.assert_shows("This sign-in link is not a web address, so it was not opened.");
        // "Cancel" follows at once: there is no copy button between them.
        let place = |label: &str| client.find(label).expect("the button");
        let gap = place("Cancel").left() - place("Open browser").right();
        assert!((29.0..32.0).contains(&gap), "{gap}");
        assert_eq!(pages(&client), [""; 0], "{address}");
        assert_eq!(asked(&mut client), []);
    }
}

#[test]
fn a_device_code_is_shown_and_copied() {
    let code = json!({"type": "deviceCode", "id": "step", "url": PAGE, "userCode": "WDJB-MJHT"});
    let (mut client, _) = opened(grok_build(), waiting("f", code));
    let copied = copy_after(&mut client, "Enter code WDJB-MJHT in your browser.", 5.0);
    assert_eq!(copied.as_deref(), Some("WDJB-MJHT"));
    client.click("Open browser");
    assert_eq!(pages(&client), [PAGE]);
    client.assert_hides(PASTE_ADDRESS);
}

#[test]
fn the_address_the_browser_ended_on_is_sent_once_and_forgotten() {
    let address = "http://127.0.0.1:4000/callback?code=one-time";
    let (mut client, stream) = opened(grok_build(), pasting("f"));
    // Nothing to send yet.
    client.click("Continue");
    assert_eq!(asked(&mut client), []);
    fill(&mut client, PASTE_ADDRESS, &format!("  {address} "));
    assert!(holds(&client, "one-time"));
    client.click("Continue");
    let (complete, payload) = one(&mut client, "provider.auth.complete");
    let wanted = json!({"instanceId": "cursor", "flowId": "f", "callbackUrl": address});
    assert_eq!(payload, wanted);
    client.fail(&complete, unnamed());
    client.assert_shows(FAILED);
    assert!(!holds(&client, "one-time"));
    // The field does not bring it back either.
    fill(&mut client, PASTE_ADDRESS, "");
    let undo = Modifiers::COMMAND;
    client.harness.key_press_modifiers(undo, Key::Z);
    client.harness.run_steps(2);
    assert!(!holds(&client, "one-time"));

    // Typed for one step, it serves no other: the next flow's field is empty.
    fill(&mut client, PASTE_ADDRESS, address);
    client.answer(&stream, Ok(pasting("g")));
    client.assert_shows(PASTE_ADDRESS);
    client.assert_hides(FAILED);
    assert!(!holds(&client, "one-time"));
    client.answer(&stream, Ok(pasting("f")));
    assert!(!holds(&client, "one-time"));

    // Nor does it outlive the page.
    fill(&mut client, PASTE_ADDRESS, address);
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(2);
    asked(&mut client);
    client.open_page("cursor");
    let (stream, _) = one(&mut client, "provider.auth.subscribe");
    client.answer(&stream, Ok(pasting("f")));
    client.assert_shows(PASTE_ADDRESS);
    assert!(!holds(&client, "one-time"));
}

#[test]
fn a_connection_that_drops_forgets_the_step_and_asks_again() {
    let address = "http://127.0.0.1:4000/callback?code=one-time";
    let (mut client, _) = opened(grok_build(), pasting("f"));
    fill(&mut client, PASTE_ADDRESS, address);
    client.click("Cancel");
    one(&mut client, "provider.auth.cancel");
    assert!(holds(&client, "one-time"));
    client.disconnect();
    // Nothing is known of the sign-in until the server is back.
    client.assert_hides(PASTE_ADDRESS);
    client.click("Sign in");
    client.reconnect();
    let (stream, _) = one(&mut client, "provider.auth.subscribe");
    client.answer(&stream, Ok(pasting("f")));
    assert!(!holds(&client, "one-time"));
    // The request the old connection took with it holds nothing back.
    client.click("Cancel");
    one(&mut client, "provider.auth.cancel");
}

#[test]
fn a_plain_page_takes_the_code_claude_ends_on() {
    let live = provider("claudeAgent", "claudeAgent", json!({"status": "unknown"}));
    // As an older server says it: an address, and no interaction.
    let state = json!({"instanceId": "claudeAgent", "phase": "waiting", "flowId": "f",
        "authorizationUrl": PAGE, "expiresAt": null, "message": null});
    let (mut client, _) = opened(live, state);
    client.assert_hides(PASTE_ADDRESS);
    fill(&mut client, "Paste the code", "s3cret-code");
    // Masked while it is typed.
    assert!(
        !client
            .texts()
            .iter()
            .any(|(text, _)| text.contains("s3cret"))
    );
    client.click("Open browser");
    assert_eq!(pages(&client), [PAGE]);
    assert_eq!(asked(&mut client), []);
    fill(&mut client, "Paste the code", "");
    enter(&mut client);
    let (_, payload) = one(&mut client, "provider.auth.complete");
    assert_eq!(payload["callbackUrl"], "s3cret-code");
    assert!(!holds(&client, "s3cret-code"));
}

#[test]
fn credentials_are_sent_once_and_forgotten() {
    let live = provider(
        "antigravity",
        "antigravity",
        json!({"status": "unauthenticated", "type": "agent-platform"}),
    );
    let fields = json!([{"name": "project", "label": "Project", "secret": false},
        {"name": "key", "label": "API key", "secret": true}]);
    let state = with(
        waiting(
            "f",
            json!({"type": "credentials", "id": "step", "fields": fields}),
        ),
        json!({"instanceId": "antigravity"}),
    );
    let (mut client, stream) = opened(live, idle("antigravity"));
    client.assert_shows("Connect on Workshop to load models.");
    client.answer(&stream, Ok(state.clone()));
    client.assert_shows("Enter your credentials below.");
    fill(&mut client, "Project", "workshop-42");
    client.assert_shows("workshop-42");
    fill(&mut client, "API key", "k3y-value");
    assert!(
        !client
            .texts()
            .iter()
            .any(|(text, _)| text.contains("k3y-value"))
    );
    client.click("Connect");
    let (sent, payload) = one(&mut client, "provider.auth.respond");
    let values = json!({"project": "workshop-42", "key": "k3y-value"});
    let wanted = json!({"instanceId": "antigravity", "flowId": "f", "interactionId": "step",
        "response": {"type": "credentials", "values": values}});
    assert_eq!(payload, wanted);
    client.answer(&sent, Ok(state));
    assert!(!holds(&client, "k3y-value"));
    assert!(!holds(&client, "workshop-42"));

    let failed = json!({"phase": "failed", "message": "The key was refused."});
    client.answer(&stream, Ok(with(idle("antigravity"), failed)));
    client.assert_shows("The key was refused.");
    client.assert_shows("Retry connection");
    client.assert_hides("API key");
}

#[test]
fn a_sign_in_can_be_cancelled_and_begun_again() {
    let (mut client, stream) = opened(grok_build(), waiting("f", browser(json!({}))));
    client.click("Cancel");
    let (cancel, payload) = one(&mut client, "provider.auth.cancel");
    assert_eq!(payload, json!({"instanceId": "cursor", "flowId": "f"}));
    let cancelled = with(idle("cursor"), json!({"phase": "cancelled"}));
    client.answer(&stream, Ok(cancelled.clone()));
    client.assert_hides("Open browser");
    client.click("Retry sign-in");
    one(&mut client, "provider.auth.start");
    // The answer to the first flow's request does not free, nor fail, the second's.
    client.answer(&cancel, Err("Too late.".into()));
    client.assert_hides("Too late.");
    client.click("Retry sign-in");
    assert_eq!(asked(&mut client), []);
}

#[test]
fn signing_out_asks_first() {
    let auth = json!({"status": "authenticated"});
    let live = with(
        provider("cursor", "cursor", auth),
        json!({"displayName": "Grok Build"}),
    );
    let (mut client, stream) = opened(live, idle("cursor"));
    client.assert_shows("Signed in.");
    client.click("Sign out");
    client.assert_shows("Sign out of Grok Build on Workshop?");
    client.assert_shows(
        "This stops running threads that share this sign-in. Thread history is kept.",
    );
    client.click("Cancel");
    client.assert_hides("Sign out of Grok Build on Workshop?");
    assert_eq!(asked(&mut client), []);

    client.click("Sign out");
    enter(&mut client);
    let (logout, payload) = one(&mut client, "provider.auth.logout");
    assert_eq!(payload, json!({"instanceId": "cursor"}));
    client.answer(&logout, Ok(idle("cursor")));
    client.answer(&stream, Ok(idle("cursor")));
    client.providers(json!([grok_build()]));
    client.assert_shows("Sign in on Workshop.");
    client.assert_hides("Sign out");
}

#[test]
fn a_provider_that_cannot_sign_out_does_not_offer_it() {
    let auth = json!({"status": "authenticated", "canLogout": false});
    let (client, _) = opened(provider("cursor", "cursor", auth), idle("cursor"));
    client.assert_shows("Change account");
    client.assert_hides("Sign out");
}

#[test]
fn what_is_about_another_instance_or_an_earlier_page_changes_nothing() {
    let instances = json!({"cursor": {"driver": "cursor", "enabled": true},
        "cursor_work": {"driver": "cursor", "enabled": true, "displayName": "Work"}});
    let work = provider(
        "cursor_work",
        "cursor",
        json!({"status": "unauthenticated"}),
    );
    let settings = json!({"providerInstances": instances});
    let mut client = Client::new(settings, json!([grok_build(), work]), "codex");
    client.open_page("cursor");
    let (first, _) = one(&mut client, "provider.auth.subscribe");
    client.answer(&first, Ok(idle("cursor")));
    client.click("Sign in");
    let (start, _) = one(&mut client, "provider.auth.start");

    client.open_page("cursor_work");
    let mut switched = asked(&mut client);
    let (second, method, payload) = switched.pop().expect("a subscription");
    assert_eq!(
        (method, payload),
        (
            "provider.auth.subscribe",
            json!({"instanceId": "cursor_work"})
        )
    );
    assert_eq!(switched, [(first.clone(), "stop", Value::Null)]);

    client.answer(&start, Err("Too late.".into()));
    client.answer(&first, Ok(waiting("f", browser(json!({})))));
    client.answer(&first, Err("Too late.".into()));
    client.assert_hides("Too late.");
    client.assert_hides("Open browser");
    // Even on its own subscription, another instance's state is not taken.
    client.answer(&second, Ok(waiting("f", browser(json!({})))));
    client.assert_hides("Open browser");
    client.assert_shows("Sign in on Workshop.");
    // The first page's request, still without an answer, holds nothing back here.
    client.answer(&second, Ok(idle("cursor_work")));
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["instanceId"], "cursor_work");
}

#[test]
fn the_subscription_lasts_as_long_as_the_page() {
    let (mut client, stream) = opened(grok_build(), idle("cursor"));
    client.harness.run_steps(5);
    assert_eq!(asked(&mut client), []);
    // While it lasts, the page has nothing drawn again.
    let causes = client.harness.ctx.repaint_causes();
    let of_the_page = |cause: &RepaintCause| cause.file.contains("providers");
    assert!(!causes.iter().any(of_the_page), "{causes:?}");
    let stop = |key: &str| [(key.to_owned(), "stop", Value::Null)];

    client.harness.state_mut().settings_page = Some(0);
    client.harness.run_steps(3);
    assert_eq!(asked(&mut client), stop(&stream));

    client.open_page("cursor");
    let (stream, _) = one(&mut client, "provider.auth.subscribe");
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(3);
    assert_eq!(asked(&mut client), stop(&stream));

    // The provider lost what makes it one that signs in.
    client.open_page("cursor");
    let (stream, _) = one(&mut client, "provider.auth.subscribe");
    client.providers(json!([with(
        grok_build(),
        json!({"setup": {"canAuthenticate": false}})
    )]));
    assert_eq!(asked(&mut client), stop(&stream));
    client.assert_hides("Account");
}

#[test]
fn what_a_later_server_asks_is_left_to_t3_s_client() {
    let ends = "it must be finished in T3's web client. Cancel it here, then sign in from there.";
    let steps = [
        (
            json!({"type": "passkey", "id": "step"}),
            "a step this client does not know (`passkey`)",
        ),
        // Known kinds without what they need.
        (
            json!({"type": "deviceCode", "id": "step", "url": PAGE}),
            "a step this client does not know (`deviceCode`)",
        ),
        (
            json!({"type": "credentials", "id": "step", "fields": [{"name": "key"}]}),
            "a step this client does not know (`credentials`)",
        ),
        (
            json!({"type": "browser", "url": PAGE}),
            "a step this client does not know (`browser`)",
        ),
        (json!("odd"), "a step this client does not know"),
    ];
    for (step, needs) in steps {
        let (mut client, _) = opened(grok_build(), waiting("f", step));
        client.assert_shows(&format!("This sign-in needs {needs}: {ends}"));
        client.assert_hides("Open browser");
        client.click("Cancel");
        one(&mut client, "provider.auth.cancel");
    }
}

#[test]
fn a_state_this_client_cannot_read_is_said_and_blocks_nothing_later() {
    let (mut client, stream) = opened(grok_build(), idle("cursor"));
    let later = json!({"phase": "awaitingMoon", "flowId": "f"});
    client.answer(&stream, Ok(with(idle("cursor"), later)));
    client.assert_shows("This sign-in is in a state this client does not know (`awaitingMoon`).");
    client.assert_shows("Cancel");
    client.assert_hides("Sign in");

    let unreadable = [
        json!({"instanceId": "cursor"}),
        json!({"phase": "idle"}),
        json!([1]),
    ];
    for state in unreadable {
        client.answer(&stream, Ok(state));
        client.assert_shows("The state of this sign-in could not be read.");
        client.click("Sign in");
        assert_eq!(asked(&mut client), []);
    }
    // With no more than what must be there.
    client.answer(
        &stream,
        Ok(json!({"instanceId": "cursor", "phase": "idle"})),
    );
    client.assert_hides("The state of this sign-in could not be read.");
    client.click("Sign in");
    one(&mut client, "provider.auth.start");
}

#[test]
fn another_client_s_sign_in_is_said_and_left_alone() {
    let message = "Sign-in is in progress in another client.";
    let changes = json!({"phase": "waiting", "message": message});
    let (client, _) = opened(grok_build(), with(idle("cursor"), changes));
    client.assert_shows(message);
    for button in ["Sign in", "Cancel", "Open browser", "Continue"] {
        client.assert_hides(button);
    }
}

#[test]
fn an_older_server_shows_the_page_it_had() {
    // Its providers say nothing of a sign-in: nothing is asked.
    let mut old = grok_build();
    old.as_object_mut().expect("a provider").remove("setup");
    let settings = json!({"providerInstances": {"cursor": {"driver": "cursor"}}});
    let mut client = Client::new(settings, json!([old]), "codex");
    client.open_page("cursor");
    client.assert_hides("Account");
    assert_eq!(asked(&mut client), []);

    // One that does not know the method: asked once, and no more until the provider changes.
    client.providers(json!([grok_build()]));
    let (stream, _) = one(&mut client, "provider.auth.subscribe");
    client.fail(&stream, unknown_request("provider.auth.subscribe"));
    client.assert_hides("Account");
    client.assert_hides("Sign in");
    client.harness.run_steps(5);
    assert_eq!(asked(&mut client), []);
    client.providers(json!([with(
        grok_build(),
        json!({"status": "disabled", "enabled": false})
    )]));
    let again = asked(&mut client);
    assert_eq!(again.last().expect("asked").1, "provider.auth.subscribe");
}

#[test]
fn a_subscription_that_ends_says_so_and_holds_the_buttons() {
    for (end, said) in [
        (
            Err("You may not manage providers.".to_owned()),
            "You may not manage providers.",
        ),
        (
            Ok(Value::Null),
            "The server stopped following this provider's sign-in.",
        ),
    ] {
        let (mut client, stream) = opened(grok_build(), idle("cursor"));
        client.answer(&stream, end);
        client.assert_shows(said);
        client.click("Sign in");
        assert_eq!(asked(&mut client), []);
    }
}

#[test]
fn a_refused_subscription_says_why_and_can_be_asked_again() {
    let gone = "This provider instance is no longer available.";
    for (cause, said) in [
        (refusal(gone), gone),
        // Said by T3's client alone, for lack of a permission: still not an older server.
        (unnamed(), "The server rejected the request"),
        (
            json!({"_tag": "Die", "defect": "a bug"}),
            "The server rejected the request",
        ),
    ] {
        let (mut client, stream) = opened(grok_build(), idle("cursor"));
        client.fail(&stream, cause.clone());
        client.assert_shows("Account");
        client.assert_shows(said);
        // Not asked again by itself.
        client.harness.run_steps(5);
        assert_eq!(asked(&mut client), []);
        client.click("Try again");
        let mut again = asked(&mut client);
        let (stream, method, payload) = again.pop().expect("a subscription");
        assert_eq!(method, "provider.auth.subscribe");
        assert_eq!(payload, json!({"instanceId": "cursor"}));
        client.assert_hides(said);
        client.fail(&stream, cause);
        client.assert_shows(said);
        client.click("Try again");
        let (stream, ..) = asked(&mut client).pop().expect("a subscription");
        client.answer(&stream, Ok(idle("cursor")));
        client.assert_hides("Try again");
        client.click("Sign in");
        one(&mut client, "provider.auth.start");
    }
}

/// The server follows an agent anew once it looked at it again, which a sign-in that fails has it do.
#[test]
fn the_method_chosen_outlives_the_subscription() {
    let method = |id: &str| json!({"id": id, "name": format!("By {id}"), "type": "agent"});
    let offered = with(
        idle("cursor"),
        json!({"methods": [method("browser"), method("terminal")]}),
    );
    let (mut client, stream) = opened(grok_build(), offered.clone());
    client.click("Provider default");
    client.click("By terminal");
    client.answer(&stream, Ok(Value::Null));
    client.click("Try again");
    let (stream, ..) = asked(&mut client).pop().expect("a subscription");
    client.answer(&stream, Ok(offered));
    client.assert_shows("By terminal");
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["methodId"], "terminal");
}

fn codex() -> Value {
    provider("codex", "codex", json!({"status": "unauthenticated"}))
}

/// Codex waits for a page that only a browser on the server's own machine can end.
fn local_page(flow: &str) -> Value {
    let page = browser(json!({"acceptsCallback": false}));
    with(waiting(flow, page), json!({"instanceId": "codex"}))
}

#[test]
fn a_server_behind_a_tunnel_leaves_the_callback_to_the_client() {
    // Its address is this machine's; its name is not.
    let (mut client, stream) = opened(codex(), idle("codex"));
    let config = &mut client.harness.state_mut().state.config;
    config["hostname"] = "a-server-elsewhere".into();
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["callbackMode"], "client");
    let code = json!({"type": "deviceCode", "id": "step", "url": PAGE, "userCode": "WDJB-MJHT"});
    let state = with(waiting("f", code), json!({"instanceId": "codex"}));
    client.answer(&stream, Ok(state));
    client.assert_shows("Enter code WDJB-MJHT in your browser.");

    // This machine's own name: the server catches the page's answer.
    let (mut client, _) = opened(codex(), idle("codex"));
    let own = std::fs::read_to_string("/proc/sys/kernel/hostname").expect("a name");
    let config = &mut client.harness.state_mut().state.config;
    config["hostname"] = own.trim().into();
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["callbackMode"], "server");
}

#[test]
fn a_page_that_cannot_end_the_sign_in_gives_way_to_a_code() {
    let (mut client, stream) = opened(codex(), local_page("f"));
    client.assert_shows("Finish signing in in your browser.");
    client.assert_hides(PASTE_ADDRESS);
    client.click("Use a code instead");
    let (cancel, payload) = one(&mut client, "provider.auth.cancel");
    assert_eq!(payload, json!({"instanceId": "codex", "flowId": "f"}));
    // The server takes no other sign-in before it has stopped this one.
    let cancelled = json!({"instanceId": "codex", "phase": "cancelled", "flowId": "f"});
    let cancelled = with(idle("codex"), cancelled);
    client.answer(&stream, Ok(cancelled.clone()));
    assert_eq!(asked(&mut client), []);
    client.answer(&cancel, Ok(cancelled));
    let (_, payload) = one(&mut client, "provider.auth.start");
    let wanted = json!({"instanceId": "codex", "callbackMode": "client"});
    assert_eq!(payload, wanted);
    // That way is kept while the page is, and not offered twice.
    client.answer(&stream, Ok(local_page("g")));
    client.assert_hides("Use a code instead");

    // Refused, the first sign-in goes on.
    let (mut client, _) = opened(codex(), local_page("f"));
    client.click("Use a code instead");
    let (cancel, _) = one(&mut client, "provider.auth.cancel");
    client.fail(&cancel, refusal("Not now."));
    client.assert_shows("Not now.");
    client.assert_shows("Use a code instead");
    assert_eq!(asked(&mut client), []);

    // A page that takes an answer needs no other way, nor does one that ends anywhere, as Grok
    // Build's: it says nothing of a callback.
    for state in [pasting("f"), waiting("f", browser(json!({})))] {
        let (client, _) = opened(grok_build(), state);
        client.assert_shows("Cancel");
        client.assert_hides("Use a code instead");
    }
}

#[test]
fn an_unknown_step_with_a_page_is_done_there_and_nowhere_else() {
    let elsewhere = "T3's web client";
    let says_elsewhere = |client: &Client| {
        let texts = client.texts();
        texts.iter().any(|(text, _)| text.contains(elsewhere))
    };
    let page = json!({"authorizationUrl": PAGE});
    let later = waiting("f", json!({"type": "passkey", "id": "step"}));
    // T3's client reads the step as none, and leaves the page and the field.
    let (mut client, _) = opened(grok_build(), with(later, page.clone()));
    client.assert_shows("Finish signing in in your browser.");
    assert!(!says_elsewhere(&client));
    client.assert_shows(PASTE_ADDRESS);
    client.click("Open browser");
    assert_eq!(pages(&client), [PAGE]);

    // A terminal is needed whatever the page.
    let terminal = json!({"type": "terminal", "id": "step", "output": "Pick one"});
    let (client, _) = opened(grok_build(), with(waiting("f", terminal), page));
    client.assert_shows("Complete sign-in in the terminal below.");
    client.assert_hides("Open browser");
    client.assert_hides(PASTE_ADDRESS);
}

#[test]
fn a_provider_off_or_not_installed_cannot_be_signed_in() {
    for changes in [json!({"enabled": false}), json!({"installed": false})] {
        let (mut client, _) = opened(with(grok_build(), changes), idle("cursor"));
        client.click("Sign in");
        assert_eq!(asked(&mut client), []);
    }
}

#[test]
fn the_method_chosen_is_the_one_asked_for() {
    let methods = json!([{"id": "work", "name": "Company account", "type": "agent"},
        {"id": "home", "name": "Personal account", "type": "agent"}, {"name": "no id"}]);
    let state = with(idle("cursor"), json!({"methods": methods}));
    let (mut client, stream) = opened(grok_build(), state);
    client.assert_shows("Sign-in method");
    client.click("Provider default");
    client.click("Personal account");
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["methodId"], "home");

    // One alone is no choice; the one chosen before is no longer offered, nor sent.
    let one_left = json!({"methods": [{"id": "work", "name": "Company account"}]});
    client.answer(&stream, Ok(with(idle("cursor"), one_left)));
    client.assert_hides("Sign-in method");
}

#[test]
fn a_method_that_has_just_gone_is_asked_for_again() {
    let method = |id: &str| json!({"id": id, "name": format!("By {id}"), "type": "agent"});
    let methods =
        |ids: &[&str]| -> Value { ids.iter().copied().map(method).collect::<Vec<_>>().into() };
    let state = |ids: &[&str]| with(idle("cursor"), json!({"methods": methods(ids)}));
    let (mut client, stream) = opened(grok_build(), state(&["work", "home", "lab"]));
    client.click("Provider default");
    client.click("By home");
    client.answer(&stream, Ok(state(&["work", "lab"])));
    client.click("Sign in");
    assert_eq!(asked(&mut client), [], "another one was asked for");
    let gone = "What was chosen to sign in with is no longer offered. Choose again.";
    client.assert_shows(gone);
    // What shows as chosen now is what the next press asks for.
    client.assert_shows("Provider default");
    client.click("Sign in");
    let (_, payload) = one(&mut client, "provider.auth.start");
    assert_eq!(payload["methodId"], Value::Null);
    client.assert_hides(gone);
}

#[test]
fn a_refusal_goes_once_the_sign_in_succeeds() {
    let done = with(idle("cursor"), json!({"phase": "succeeded", "flowId": "f"}));
    let (mut client, stream) = opened(grok_build(), pasting("f"));
    fill(&mut client, PASTE_ADDRESS, "http://localhost/?code=1");
    client.click("Continue");
    let (key, _) = one(&mut client, "provider.auth.complete");
    client.fail(&key, refusal("That is not the address."));
    client.assert_shows("That is not the address.");
    client.answer(&stream, Ok(done.clone()));
    client.assert_hides("That is not the address.");

    // Nor does one come after it.
    let (mut client, stream) = opened(grok_build(), pasting("f"));
    fill(&mut client, PASTE_ADDRESS, "http://localhost/?code=1");
    client.click("Continue");
    let (key, _) = one(&mut client, "provider.auth.complete");
    client.answer(&stream, Ok(done));
    client.fail(&key, refusal("This sign-in is over."));
    client.assert_hides("This sign-in is over.");
}

#[test]
fn an_agent_s_hidden_characters_are_named_where_it_signs_in() {
    let methods = json!([{"id": "a", "name": "Wo\u{202e}rk", "type": "agent"},
        {"id": "b", "name": "Home", "type": "agent"}]);
    let failed = json!({"phase": "failed", "flowId": "f", "methods": methods,
        "message": "Denied\u{202e}."});
    let (mut client, stream) = opened(grok_build(), with(idle("cursor"), failed));
    client.assert_shows("DeniedU+202E.");
    client.click("Provider default");
    client.assert_shows("WoU+202Erk");
    client.press(Modifiers::NONE, Key::Escape);

    let fields = json!([{"name": "KEY", "label": "Ke\u{202e}y", "secret": true}]);
    let form = json!({"type": "credentials", "id": "form", "fields": fields});
    client.answer(&stream, Ok(waiting("g", form)));
    client.assert_shows("KeU+202Ey");
    client.click("Connect");
    let (key, _) = one(&mut client, "provider.auth.respond");
    client.fail(&key, refusal("No\u{202e}pe."));
    client.assert_shows("NoU+202Epe.");

    let code = json!({"type": "deviceCode", "id": "code", "url": PAGE, "userCode": "AB\u{202e}CD"});
    client.answer(&stream, Ok(waiting("h", code)));
    client.assert_shows("Enter code ABU+202ECD in your browser.");

    client.answer(&stream, Ok(idle("cursor")));
    let named = json!({"displayName": "Sa\u{202e}ge", "auth": {"status": "authenticated"}});
    client.providers(json!([with(grok_build(), named)]));
    client.click("Sign out");
    client.assert_shows("Sign out of SaU+202Ege on Workshop?");
}
