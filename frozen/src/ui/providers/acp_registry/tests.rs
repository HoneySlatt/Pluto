//! The ACP registry in the dialog that adds an instance.
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::LOST;
use crate::protocol::Action;
use crate::ui::providers::testing::Client;

fn agent(id: &str, name: &str, distribution: &str) -> Value {
    json!({"id": id, "name": name, "version": "2.1.0", "description": "Writes code.",
        "authors": ["Vendor"], "license": "MIT", "website": format!("https://{id}.example/"),
        "distribution": distribution, "integrity": "sha256"})
}

fn agents() -> Value {
    json!({"agents": [agent("sage", "Sage", "binary"), agent("rue", "Rue", "npx"),
        agent("codex-acp", "Codex", "npx")]})
}

fn asked(client: &mut Client) -> Vec<(String, &'static str, Value)> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            key,
            method,
            payload,
        } => (method.contains("AcpRegistry") || method == "server.updateSettings")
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
fn one(client: &mut Client, wanted: &str) -> (String, Value) {
    let mut asked = asked(client);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, method, payload) = asked.remove(0);
    assert_eq!(method, wanted);
    (key, payload)
}

/// The registry's view, and the key of the request for its agents.
#[track_caller]
fn registry(settings: Value) -> (Client, String) {
    let mut client = Client::new(settings, json!([]), "codex");
    client.open_page("codex");
    client.harness.state_mut().open_add_instance();
    client.harness.run_steps(3);
    asked(&mut client);
    client.click("ACP Registry");
    assert!(
        asked(&mut client).is_empty(),
        "nothing is asked for a choice"
    );
    client.click("Next");
    let (key, payload) = one(&mut client, "server.searchAcpRegistry");
    assert_eq!(payload, json!({"query": "", "limit": 512}));
    (client, key)
}

/// Clicks the button at the right of the agent `name`.
#[track_caller]
fn adds(client: &mut Client, name: &str) {
    let row = client.find(name).expect("the agent").center().y;
    let texts = client.texts().into_iter();
    let mut buttons = texts.filter(|(text, at)| text == "Add" && (at.center().y - row).abs() < 9.0);
    let (_, button) = buttons.next().expect("its button");
    client.click_at(button.center());
}

#[test]
fn an_agent_is_found_installed_named_and_added() {
    let (mut client, key) = registry(json!({}));
    client.assert_shows("Searching the registry\u{2026}");
    client.answer(&key, Ok(agents()));
    client.assert_shows("Sage 2.1.0");
    client.assert_shows("sage.example");
    // Those that the client runs by themselves are not offered a second time.
    client.assert_hides("Codex 2.1.0");
    // What is typed is looked for here: the server gave the whole registry.
    client.paste("ru");
    client.assert_hides("Sage 2.1.0");
    client.assert_shows("Rue 2.1.0");
    client.paste("zzz");
    client.assert_shows("No compatible agents found");
    assert!(asked(&mut client).is_empty());
    for _ in 0..3 {
        client.press(Modifiers::NONE, Key::Backspace);
    }
    adds(&mut client, "Rue 2.1.0");
    let (key, payload) = one(&mut client, "server.prepareAcpRegistryAgent");
    assert_eq!(payload, json!({"agentId": "rue"}));
    client.assert_shows("Installing\u{2026}");
    client.answer(&key, Ok(json!({"agentId": "rue", "prepared": true})));
    client.assert_shows("Instance ID");
    client.assert_shows("Rue");
    client.click("Add instance");
    let (_, payload) = one(&mut client, "server.updateSettings");
    let mutation = &payload["providerInstanceMutation"];
    assert_eq!(mutation["operation"], "create");
    assert_eq!(mutation["instanceId"], "acpRegistry_rue");
    assert_eq!(
        mutation["instance"],
        json!({"driver": "acpRegistry", "enabled": true, "displayName": "Rue",
            "config": {"agentId": "rue", "distribution": "auto"}})
    );
    let app = client.harness.state();
    assert!(app.add_instance.is_none());
    assert_eq!(app.providers_selected.as_deref(), Some("acpRegistry_rue"));
}

#[test]
fn an_agent_that_an_instance_runs_is_not_added_again() {
    let settings = json!({"providerInstances": {"mine": {"driver": "acpRegistry",
        "displayName": "Mine", "enabled": true, "config": {"agentId": "sage"}}}});
    let (mut client, key) = registry(settings);
    client.answer(&key, Ok(agents()));
    client.click("Added");
    assert!(asked(&mut client).is_empty());
}

#[test]
fn how_an_agent_is_installed_is_said_before_the_press() {
    let (mut client, key) = registry(json!({}));
    client.answer(&key, Ok(agents()));
    let said = pluto_core::provider_setup::RegistryAgent::list(&agents()).expect("agents");
    for agent in &said {
        client.assert_shows(&agent.installation());
    }
    assert_ne!(said[0].installation(), said[1].installation());
    assert!(asked(&mut client).is_empty());
}

#[test]
fn a_site_opens_on_a_press_only() {
    let (mut client, key) = registry(json!({}));
    client.answer(&key, Ok(agents()));
    assert!(client.harness.state().acp_agents.opened.is_empty());
    client.click("sage.example");
    let opened = &client.harness.state().acp_agents.opened;
    assert_eq!(opened, &["https://sage.example/"]);
}

#[test]
fn an_installation_that_fails_says_why_and_can_be_tried_again() {
    let (mut client, key) = registry(json!({}));
    client.answer(&key, Ok(agents()));
    adds(&mut client, "Sage 2.1.0");
    let key = one(&mut client, "server.prepareAcpRegistryAgent").0;
    // One at a time.
    adds(&mut client, "Rue 2.1.0");
    assert!(asked(&mut client).is_empty());
    client.answer(&key, Err("The archive has no program.".into()));
    client.assert_shows("Sage was not installed. The archive has no program.");
    adds(&mut client, "Sage 2.1.0");
    let key = one(&mut client, "server.prepareAcpRegistryAgent").0;
    client.assert_hides("Sage was not installed. The archive has no program.");
    client.answer(&key, Ok(json!({"prepared": false})));
    client.assert_shows("The agent could not be prepared.");
    client.assert_hides("Instance ID");
}

#[test]
fn an_older_server_and_a_list_that_cannot_be_read_are_said() {
    let (mut client, key) = registry(json!({}));
    let unknown = json!({"_tag": "Die", "defect": "Unknown request tag: server.searchAcpRegistry"});
    client.fail(&key, unknown);
    client.assert_shows("This server is too old for the ACP registry.");
    client.harness.run_steps(20);
    assert!(
        asked(&mut client).is_empty(),
        "it is asked again on a press"
    );
    client.click("Try again");
    let key = one(&mut client, "server.searchAcpRegistry").0;
    client.answer(&key, Ok(json!({"agents": "many"})));
    client.assert_shows("The registry's list could not be read.");
}

#[test]
fn a_dropped_connection_answers_what_was_asked() {
    let (mut client, _) = registry(json!({}));
    client.disconnect();
    client.assert_shows(LOST);
    client.reconnect();
    client.click("Try again");
    let key = one(&mut client, "server.searchAcpRegistry").0;
    client.answer(&key, Ok(agents()));
    client.assert_hides(LOST);
    adds(&mut client, "Sage 2.1.0");
    client.assert_shows("Installing\u{2026}");
    client.disconnect();
    client.assert_shows(LOST);
    client.assert_hides("Installing\u{2026}");
}

#[test]
fn a_dialog_closed_or_opened_since_is_not_changed_by_a_late_answer() {
    let (mut client, key) = registry(json!({}));
    client.press(Modifiers::NONE, Key::Escape);
    assert!(client.harness.state().add_instance.is_none());
    assert_eq!(asked(&mut client), [(key, "stop", Value::Null)]);

    let (mut client, key) = registry(json!({}));
    client.answer(&key, Ok(agents()));
    adds(&mut client, "Sage 2.1.0");
    let installing = one(&mut client, "server.prepareAcpRegistryAgent").0;
    client.press(Modifiers::NONE, Key::Escape);
    client.harness.state_mut().open_add_instance();
    client.harness.run_steps(3);
    client.answer(&installing, Ok(json!({"prepared": true})));
    client.assert_shows("ACP Registry");
    client.assert_hides("Instance ID");
    client.click("ACP Registry");
    client.click("Next");
    client.answer(&key, Ok(json!({"agents": []})));
    client.assert_shows("Searching the registry\u{2026}");
}

#[test]
fn another_server_closes_the_dialog() {
    let (mut client, key) = registry(json!({}));
    client.answer(&key, Ok(agents()));
    client.change_server();
    assert!(client.harness.state().add_instance.is_none());
}

#[test]
fn the_registry_is_left_for_the_choice_of_the_driver() {
    let (mut client, key) = registry(json!({}));
    let mut texts = client.texts().into_iter();
    // The settings behind have a "Back" too, drawn before.
    let back = texts.rfind(|(text, _)| text == "Back");
    let (_, back) = back.expect("the button");
    client.click_at(back.center());
    client.assert_shows("Driver");
    assert_eq!(asked(&mut client), [(key, "stop", Value::Null)]);
}

#[test]
fn a_stranger_s_hidden_characters_are_named_and_so_is_its_instance() {
    let (mut client, key) = registry(json!({}));
    let mut odd = agent("odd", "O\u{202e}dd", "npx");
    odd["version"] = json!("1\u{200b}");
    odd["description"] = json!("Writes\u{2066} code.");
    client.answer(&key, Ok(json!({"agents": [odd]})));
    client.assert_shows("OU+202Edd 1U+200B");
    client.assert_shows("WritesU+2066 code.");
    let site = client
        .harness
        .query_by_label("About OU+202Edd: odd.example");
    assert!(site.is_some());
    adds(&mut client, "OU+202Edd 1U+200B");
    let (key, _) = one(&mut client, "server.prepareAcpRegistryAgent");
    client.answer(&key, Ok(json!({"prepared": true})));
    client.click("Add instance");
    let (_, payload) = one(&mut client, "server.updateSettings");
    let instance = &payload["providerInstanceMutation"]["instance"];
    assert_eq!(instance["displayName"], "OU+202Edd");
    // The server knows it by its own id.
    assert_eq!(instance["config"]["agentId"], "odd");
}

#[test]
fn the_agents_are_looked_for_once_for_each_answer_and_each_word() {
    let (mut client, key) = registry(json!({}));
    let searches = |client: &mut Client| {
        let dialog = client.harness.state_mut().add_instance.as_mut();
        let registry = dialog.and_then(|dialog| dialog.registry_mut());
        registry.expect("the registry").searches
    };
    assert_eq!(searches(&mut client), 0);
    client.answer(&key, Ok(agents()));
    client.harness.run_steps(20);
    assert_eq!(searches(&mut client), 1);
    client.paste("ru");
    client.harness.run_steps(20);
    assert_eq!(searches(&mut client), 2);
    client.assert_hides("Sage 2.1.0");

    // One that another client adds meanwhile is not offered any more.
    client.settings(
        json!({"providerInstances": {"mine": {"driver": "acpRegistry",
        "enabled": true, "config": {"agentId": "rue"}}}}),
    );
    client.assert_shows("Added");
    client.assert_hides("Add");
    assert_eq!(searches(&mut client), 2);
}
