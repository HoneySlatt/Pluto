//! The installation of a provider's program, against a server that says what each test tells it.
use eframe::egui::{Key, Modifiers};
use serde_json::{Value, json};

use crate::protocol::Action;
use crate::ui::providers::testing::Client;

const SCRIPT: &str = "curl -fsSL https://claude.ai/install.sh | bash";

fn provider(driver: &str, installed: bool) -> Value {
    json!({"instanceId": "agent", "driver": driver, "enabled": true, "installed": installed,
        "status": "error", "auth": {"status": "unknown"}, "models": [],
        "setup": {"canAuthenticate": false, "canInstall": true}})
}

fn state(changes: Value) -> Value {
    let mut state = json!({"instanceId": "agent", "driver": "claudeAgent", "operationId": null,
        "phase": "idle", "downloadedBytes": 0, "totalBytes": null, "version": null,
        "installedVersion": null, "source": null, "canRemove": false, "message": null});
    for (key, change) in changes.as_object().expect("changes") {
        state[key] = change.clone();
    }
    state
}

/// What the page asked about programs since the last look; the end of the subscription is "stop".
fn asked(client: &mut Client) -> Vec<(String, &'static str, Value)> {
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
        } => (method.starts_with("provider.install.") || method == "server.refreshProviders")
            .then_some((key, method, payload)),
        Action::StopStream(key) => {
            key.starts_with(super::KEY)
                .then_some((key, "stop", Value::Null))
        }
        _ => None,
    });
    sent.collect()
}

#[track_caller]
fn one(client: &mut Client, wanted: &str, payload: Value) -> String {
    let mut asked = asked(client);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, method, sent) = asked.remove(0);
    assert_eq!((method, sent), (wanted, payload));
    key
}

/// The page of `live` on a server of `version`, and the key of what it follows.
#[track_caller]
fn followed(live: Value, version: &str, config: Value) -> (Client, String) {
    let settings = json!({"providerInstances": {
        "agent": {"driver": live["driver"], "enabled": true, "config": config}}});
    let mut client = Client::new(settings, json!([live]), "codex");
    let app = client.harness.state_mut();
    app.state.config["environment"] = json!({"serverVersion": version, "label": "Workshop",
        "platform": {"os": "linux", "arch": "x64"}});
    client.open_page("agent");
    let subscribed = json!({"instanceId": "agent"});
    let key = one(&mut client, "provider.install.subscribe", subscribed);
    (client, key)
}

fn missing() -> (Client, String) {
    let (mut client, stream) = followed(provider("claudeAgent", false), "0.1.16", json!({}));
    client.answer(&stream, Ok(state(json!({}))));
    (client, stream)
}

#[test]
fn what_will_run_is_said_before_the_press_and_nothing_runs_without_one() {
    let (mut client, _) = missing();
    client.assert_shows("Setup");
    client.assert_shows("Not installed.");
    client.assert_shows("The server runs this script of its maker on Workshop:");
    client.assert_shows(SCRIPT);
    assert!(asked(&mut client).is_empty(), "nobody asked for it");
    client.click("Install Claude");
    let key = one(
        &mut client,
        "provider.install.start",
        json!({"instanceId": "agent"}),
    );
    // One at a time.
    client.click("Install Claude");
    assert!(asked(&mut client).is_empty());
    client.answer(&key, Ok(state(json!({"phase": "downloading"}))));
}

#[test]
fn an_installation_says_how_far_it_is_and_can_be_cancelled() {
    let (mut client, stream) = missing();
    let running = json!({"phase": "downloading", "operationId": "op"});
    client.answer(&stream, Ok(state(running)));
    client.assert_shows("Installing Claude.");
    client.assert_shows(SCRIPT);
    client.assert_hides("Install Claude");
    let further = json!({"phase": "downloading", "operationId": "op", "downloadedBytes": 1_500_000,
        "totalBytes": 80_000_000});
    client.answer(&stream, Ok(state(further)));
    client.assert_shows("Downloading 1.5 MB of 80.0 MB.");
    client.click("Cancel installation");
    let cancel = json!({"instanceId": "agent", "operationId": "op"});
    let key = one(&mut client, "provider.install.cancel", cancel);
    client.answer(&key, Ok(state(json!({"phase": "cancelled"}))));
    client.answer(&stream, Ok(state(json!({"phase": "cancelled"}))));
    client.assert_shows("Retry installation");
}

#[test]
fn a_failure_keeps_how_far_it_was_and_the_provider_is_read_again() {
    let (mut client, stream) = missing();
    let running = json!({"phase": "downloading", "operationId": "op",
        "downloadedBytes": 1_500_000, "totalBytes": 80_000_000});
    client.answer(&stream, Ok(state(running)));
    asked(&mut client);
    let failed = json!({"phase": "failed", "message": "The checksum did not match."});
    client.answer(&stream, Ok(state(failed)));
    client.assert_shows("The checksum did not match.");
    client.assert_shows("It stopped at: Downloading 1.5 MB of 80.0 MB.");
    client.assert_shows("Retry installation");
    // Once, when it ends: nothing looks again by itself.
    let read = json!({"instanceId": "agent"});
    one(&mut client, "server.refreshProviders", read);
    client.harness.run_steps(20);
    assert!(asked(&mut client).is_empty());
}

#[test]
fn a_refusal_says_why_and_leaves_the_offer() {
    let (mut client, _) = missing();
    client.click("Install Claude");
    let key = asked(&mut client).remove(0).0;
    client.fail(
        &key,
        json!({"_tag": "Fail", "error": {"_tag": "ProviderSetupError",
            "detail": "Another installation is running."}}),
    );
    client.assert_shows("Another installation is running.");
    client.click("Install Claude");
    let key = asked(&mut client).remove(0).0;
    client.assert_hides("Another installation is running.");
    let unnamed = json!({"_tag": "Fail", "error": {"_tag": "EnvironmentScopeRequiredError"}});
    client.fail(&key, unnamed);
    client.assert_shows(super::FAILED);
}

#[test]
fn an_older_server_without_installations_shows_nothing_and_is_asked_once() {
    let (mut client, stream) = followed(provider("claudeAgent", false), "0.0.45", json!({}));
    let unknown = json!({"_tag": "Die",
        "defect": "Unknown request tag: provider.install.subscribe"});
    client.fail(&stream, unknown);
    client.assert_hides("Setup");
    client.harness.run_steps(20);
    assert!(asked(&mut client).is_empty());
}

#[test]
fn a_source_this_client_does_not_know_is_not_offered() {
    let (mut client, stream) = followed(provider("claudeAgent", false), "0.0.45", json!({}));
    client.answer(&stream, Ok(state(json!({}))));
    client.assert_hides("Install Claude");
    client.assert_hides(SCRIPT);
    client.assert_shows(
        "The server can install this program, but this client does not know from where, so it does \
         not offer it.",
    );
}

#[test]
fn a_state_this_client_does_not_know_is_said_and_one_it_cannot_read_too() {
    let (mut client, stream) = missing();
    let later = json!({"phase": "notarizing", "operationId": "op"});
    client.answer(&stream, Ok(state(later)));
    client.assert_shows("The installation is in a state this client does not know (`notarizing`).");
    client.assert_shows("Cancel installation");
    client.answer(&stream, Ok(json!({"phase": 4})));
    client.assert_shows("The state of this installation could not be read.");
    client.click("Try again");
    let sent = asked(&mut client);
    let methods: Vec<_> = sent.iter().map(|(_, method, _)| *method).collect();
    assert_eq!(methods, ["stop", "provider.install.subscribe"]);
}

#[test]
fn a_program_the_server_downloaded_is_removed_once_confirmed() {
    let (mut client, stream) = followed(provider("antigravity", true), "0.1.16", json!({}));
    let here = json!({"driver": "antigravity", "installedVersion": "1.2.0", "version": "1.2.0",
        "source": "managed", "canRemove": true});
    client.answer(&stream, Ok(state(here)));
    client.assert_shows("Installed.");
    client.click("Remove");
    assert!(asked(&mut client).is_empty(), "it was not confirmed");
    client.assert_shows("Remove the downloaded Antigravity runtime from Workshop?");
    client.press(Modifiers::NONE, Key::Escape);
    assert!(asked(&mut client).is_empty());
    client.click("Remove");
    let question = client.find("Remove the downloaded Antigravity runtime from Workshop?");
    let below = question.expect("the question").bottom();
    let texts = client.texts().into_iter();
    let mut buttons = texts.filter(|(text, at)| text == "Remove" && at.top() > below);
    let (_, button) = buttons.next().expect("the button of the question");
    client.click_at(button.center());
    one(
        &mut client,
        "provider.install.remove",
        json!({"instanceId": "agent"}),
    );
}

#[test]
fn a_program_of_the_user_s_own_is_left_alone() {
    let own = json!({"binaryPath": "/opt/agy"});
    let (mut client, stream) = followed(provider("antigravity", false), "0.1.16", own);
    client.answer(&stream, Ok(state(json!({"driver": "antigravity"}))));
    client.assert_shows("The configured Antigravity binary is unavailable.");
    client.assert_hides("Install Antigravity");
}

#[test]
fn a_page_left_stops_listening_and_a_late_answer_changes_nothing() {
    let (mut client, stream) = missing();
    client.click("Install Claude");
    let key = asked(&mut client).remove(0).0;
    client.open_page("nothing");
    let (stopped, method, _) = asked(&mut client).remove(0);
    assert_eq!((stopped, method), (stream.clone(), "stop"));
    client.open_page("agent");
    let again = one(
        &mut client,
        "provider.install.subscribe",
        json!({"instanceId": "agent"}),
    );
    assert_ne!(again, stream);
    client.answer(&key, Err("Too late.".into()));
    client.answer(&stream, Ok(state(json!({"phase": "downloading"}))));
    client.assert_hides("Too late.");
    client.assert_shows("Checking Claude.");
}

#[test]
fn another_server_is_asked_for_its_own_installation() {
    let (mut client, stream) = missing();
    client.change_server();
    client.open_page("agent");
    let subscribed = json!({"instanceId": "agent"});
    let again = one(&mut client, "provider.install.subscribe", subscribed);
    assert_ne!(again, stream);
    client.answer(&stream, Ok(state(json!({"phase": "downloading"}))));
    client.assert_hides("Installing Claude.");
}

#[test]
fn a_broken_program_of_the_server_s_own_is_downloaded_again_and_runs_no_script() {
    let (mut client, stream) = followed(provider("antigravity", false), "0.1.16", json!({}));
    let broken = json!({"driver": "antigravity", "version": "1.2.0", "canRemove": true});
    client.answer(&stream, Ok(state(broken)));
    client.assert_shows("Install Antigravity");
    client.assert_shows(
        "The server downloads Antigravity 1.2.0 from storage.googleapis.com/antigravity-public to \
         Workshop, for its own use.",
    );
    client.assert_hides("curl -fsSL https://antigravity.google/cli/install.sh | bash");
}

#[test]
fn a_refusal_goes_once_the_installation_succeeds() {
    let (mut client, stream) = missing();
    let running = json!({"phase": "downloading", "operationId": "op"});
    client.answer(&stream, Ok(state(running)));
    client.click("Cancel installation");
    let key = asked(&mut client).remove(0).0;
    client.answer(&key, Err("It is too late to cancel.".into()));
    client.assert_shows("It is too late to cancel.");
    let done = json!({"phase": "succeeded", "installedVersion": "2.0.0"});
    client.answer(&stream, Ok(state(done)));
    client.assert_hides("It is too late to cancel.");
}
