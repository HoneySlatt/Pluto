//! An agent of the ACP registry on its page: the address it asks to open, and its removal.
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::{EXPIRED, FAILED};
use crate::protocol::Action;
use crate::ui::providers::testing::Client;

const PAGE: &str = "https://login.vendor.example/device?code=1";
const TITLE: &str = "Provider deleted, but managed files remain";

fn agent(action: Value) -> Value {
    json!({"instanceId": "acpRegistry_sage", "driver": "acpRegistry", "enabled": true,
        "installed": true, "status": "ready", "displayName": "Sage", "models": [],
        "auth": {"status": "unauthenticated", "action": action}})
}

fn address(id: &str, url: &str) -> Value {
    json!({"type": "url", "elicitationId": id, "url": url,
        "message": "Sign in to Sage to go on."})
}

/// Two instances, of which the first runs an agent of the registry.
fn settings() -> Value {
    json!({"providerInstances": {
        "acpRegistry_sage": {"driver": "acpRegistry", "enabled": true, "displayName": "Sage",
            "config": {"agentId": "sage", "distribution": "auto"}},
        "claude_work": {"driver": "claudeAgent", "enabled": true, "displayName": "Work"}}})
}

#[track_caller]
fn page(action: Value) -> Client {
    let mut client = Client::new(settings(), json!([agent(action)]), "codex");
    client.open_page("acpRegistry_sage");
    asked(&mut client);
    client
}

/// What the page asked of the registry, and the changes of the instances, since the last look.
fn asked(client: &mut Client) -> Vec<(String, &'static str, Value)> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            key,
            method,
            payload,
        } => (method.contains("AcpRegistry") || method == "server.updateSettings")
            .then_some((key, method, payload)),
        _ => None,
    });
    sent.collect()
}

fn opened(client: &Client) -> &[String] {
    &client.harness.state().acp_agents.opened
}

/// The user goes to the address; the key of what was asked for it.
#[track_caller]
fn goes(client: &mut Client, id: &str) -> String {
    client.click("Continue authentication");
    let mut asked = asked(client);
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, method, payload) = asked.remove(0);
    assert_eq!(method, "server.acceptAcpRegistryUrlAuth");
    let named = json!({"instanceId": "acpRegistry_sage", "elicitationId": id});
    assert_eq!(payload, named);
    key
}

#[test]
fn an_address_says_its_site_and_opens_on_a_press_once_the_server_has_it() {
    let mut client = page(address("e1", PAGE));
    client.assert_shows("Agent sign-in");
    client.assert_shows("Sign in to Sage to go on.");
    client.assert_shows("It opens a page of login.vendor.example:");
    client.assert_shows(PAGE);
    client.harness.run_steps(20);
    assert!(opened(&client).is_empty() && asked(&mut client).is_empty());
    let key = goes(&mut client, "e1");
    // One at a time, and nothing before the server took it.
    client.click("Continue authentication");
    assert!(opened(&client).is_empty() && asked(&mut client).is_empty());
    client.answer(&key, Ok(json!({"accepted": true})));
    assert_eq!(opened(&client), [PAGE]);
    client.answer(&key, Ok(json!({"accepted": true})));
    assert_eq!(opened(&client).len(), 1);
}

#[test]
fn a_request_that_is_over_or_refused_opens_nothing_and_says_why() {
    let mut client = page(address("e1", PAGE));
    let key = goes(&mut client, "e1");
    client.answer(&key, Ok(json!({"accepted": false})));
    client.assert_shows(EXPIRED);
    let key = goes(&mut client, "e1");
    client.assert_hides(EXPIRED);
    client.answer(&key, Err("The agent stopped.".into()));
    client.assert_shows(&format!("{FAILED} The agent stopped."));
    let key = goes(&mut client, "e1");
    let unknown = json!({"_tag": "Die",
        "defect": "Unknown request tag: server.acceptAcpRegistryUrlAuth"});
    client.fail(&key, unknown);
    let old = "This server is too old for the ACP registry.";
    client.assert_shows(&format!("{FAILED} {old}"));
    assert!(opened(&client).is_empty());
}

/// The second click of a double click would accept the address that took the place of the first.
#[test]
fn an_address_that_just_came_is_not_accepted_unread() {
    let mut client = page(address("e1", PAGE));
    client.harness.run_steps(4);
    // The clock stands still, whatever is drawn.
    let now = client.harness.ctx.input(|i| i.time);
    client.harness.input_mut().time = Some(now);
    goes(&mut client, "e1");
    let other = address("e2", "https://elsewhere.example/");
    client.providers(json!([agent(other)]));
    client.click("Continue authentication");
    assert_eq!(asked(&mut client), []);
    client.harness.input_mut().time = Some(now + 1.0);
    client.harness.run_steps(1);
    goes(&mut client, "e2");
}

#[test]
fn an_address_that_changed_or_was_left_is_not_opened_by_a_late_answer() {
    // Another address took its place: the words of the first are not said of it.
    let mut client = page(address("e1", PAGE));
    let first = goes(&mut client, "e1");
    let other = "https://elsewhere.example/";
    client.providers(json!([agent(address("e2", other))]));
    client.assert_shows("It opens a page of elsewhere.example:");
    let second = goes(&mut client, "e2");
    client.answer(&first, Ok(json!({"accepted": true})));
    assert!(opened(&client).is_empty());
    client.answer(&second, Ok(json!({"accepted": true})));
    assert_eq!(opened(&client), [other]);
    // The page, the connection and the server are left meanwhile.
    let leave: [fn(&mut Client); 3] = [
        |client| client.open_page("claude_work"),
        |client| {
            client.disconnect();
            client.reconnect();
        },
        Client::change_server,
    ];
    for leave in leave {
        let mut client = page(address("e1", PAGE));
        let key = goes(&mut client, "e1");
        leave(&mut client);
        client.answer(&key, Ok(json!({"accepted": true})));
        assert!(opened(&client).is_empty());
    }
}

#[test]
fn what_is_not_a_web_address_is_not_offered() {
    let wrong = [
        address("e1", "file:///etc/passwd"),
        address("e1", "javascript:alert(1)"),
        address("e1", "not an address"),
        json!({"type": "url", "url": PAGE}),
        json!({"type": "somethingNew"}),
    ];
    for action in wrong {
        let client = page(action);
        client.assert_shows("Agent sign-in");
        client.assert_hides("Continue authentication");
    }
    let client = page(Value::Null);
    client.assert_hides("Agent sign-in");
}

/// Clicks the bin beside the title of the instance `name`.
#[track_caller]
fn bin(client: &mut Client, name: &str) {
    let label = format!("Delete {name}");
    let bin = client.harness.query_by_label(&label);
    let at = bin.expect("the bin").rect().center();
    client.click_at(at);
}

/// Clicks the bin, and what the question then offers.
#[track_caller]
fn deletes(client: &mut Client, name: &str) {
    bin(client, name);
    client.assert_shows(&format!("Remove the {name} provider instance?"));
    assert!(asked(client).is_empty(), "it was not confirmed");
    client.click("Remove");
}

#[test]
fn the_files_of_an_agent_go_after_its_instance() {
    let mut client = page(Value::Null);
    bin(&mut client, "Sage");
    client.press(Modifiers::NONE, Key::Escape);
    assert!(asked(&mut client).is_empty());
    deletes(&mut client, "Sage");
    let (key, method, payload) = asked(&mut client).remove(0);
    assert_eq!(method, "server.updateSettings");
    assert_eq!(payload["providerInstanceMutation"]["operation"], "remove");
    // The server keeps the files that an instance runs.
    assert!(asked(&mut client).is_empty());
    client.answer(&key, Ok(json!({"providerInstances": {}})));
    let mut sent = asked(&mut client);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (key, method, payload) = sent.remove(0);
    assert_eq!(method, "server.uninstallAcpRegistryManagedBinary");
    assert_eq!(payload, json!({"agentId": "sage"}));
    client.answer(&key, Err("Another instance runs it.".into()));
    assert_eq!(client.harness.state().toasts.titles(), [TITLE]);
    client.assert_shows("Another instance runs it.");
}

#[test]
fn a_removal_the_server_refuses_leaves_the_files() {
    let mut client = page(Value::Null);
    deletes(&mut client, "Sage");
    let key = asked(&mut client).remove(0).0;
    client.answer(&key, Err("The settings are read-only.".into()));
    assert!(asked(&mut client).is_empty());
    // Nor does a later change of it take them.
    let same = json!({"operation": "upsert", "instanceId": "acpRegistry_sage",
        "instance": settings()["providerInstances"]["acpRegistry_sage"]});
    client.harness.state_mut().mutate_provider_instance(same);
    let key = asked(&mut client).remove(0).0;
    client.answer(&key, Ok(settings()));
    assert!(asked(&mut client).is_empty());
}

#[test]
fn an_instance_of_another_driver_takes_no_files_with_it() {
    let mut client = page(Value::Null);
    client.open_page("claude_work");
    deletes(&mut client, "Work");
    let key = asked(&mut client).remove(0).0;
    client.answer(&key, Ok(json!({"providerInstances": {}})));
    assert!(asked(&mut client).is_empty());
}

#[test]
fn a_removal_that_a_lost_server_did_not_answer_asks_nothing_of_the_next() {
    let leave: [fn(&mut Client); 2] = [
        |client| {
            client.disconnect();
            client.reconnect();
        },
        Client::change_server,
    ];
    for leave in leave {
        let mut client = page(Value::Null);
        deletes(&mut client, "Sage");
        let key = asked(&mut client).remove(0).0;
        leave(&mut client);
        client.answer(&key, Ok(json!({"providerInstances": {}})));
        assert!(asked(&mut client).is_empty());
    }
}

#[test]
fn an_agent_that_tells_of_no_sign_in_leads_to_its_own_pages() {
    for (docs, offered) in [("https://sage.example/setup", true), ("file:///x", false)] {
        let mut live = agent(Value::Null);
        live["setup"] =
            json!({"canAuthenticate": true, "canInstall": false, "documentationUrl": docs});
        let mut client = Client::new(settings(), json!([live]), "codex");
        client.open_page("acpRegistry_sage");
        let stream = client.sent().into_iter().find_map(|action| match action {
            Action::Stream { key, method, .. } => {
                (method == "provider.auth.subscribe").then_some(key)
            }
            _ => None,
        });
        let state = json!({"instanceId": "acpRegistry_sage", "phase": "idle", "methods": []});
        client.answer(&stream.expect("a subscription"), Ok(state));
        client.assert_hides("Sign in");
        let words = "No in-app sign-in advertised. Follow the provider's docs to finish setup.";
        let texts = client.texts();
        let said = texts.iter().find(|(text, _)| text.starts_with(words));
        let (said, _) = said.expect("why there is no sign-in");
        assert_eq!(said.ends_with(" They are at sage.example."), offered);
        assert_eq!(client.shows("Open docs"), offered);
    }
}

#[test]
fn an_agent_s_hidden_characters_are_named() {
    let mut action = address("e1", PAGE);
    action["message"] = json!("Go to \u{202e}moc.elgoog\u{202c}");
    let mut live = agent(action);
    live["version"] = json!("2\u{200b}.0");
    live["auth"]["status"] = json!("authenticated");
    live["auth"]["label"] = json!("Team\u{202e}");
    live["models"] = json!([{"slug": "sage-1\u{2066}", "name": "Sage\u{202e} 1"}]);
    let mut settings = settings();
    settings["providerInstances"]["acpRegistry_sage"]["displayName"] = json!("Sa\u{202e}ge");
    let mut client = Client::new(settings, json!([live]), "codex");
    client.open_page("acpRegistry_sage");
    for shown in [
        "Go to U+202Emoc.elgoogU+202C",
        "v2U+200B.0",
        "Authenticated · TeamU+202E",
        "SageU+202E 1",
        "sage-1U+2066",
        "SaU+202Ege",
    ] {
        client.assert_shows(shown);
    }
    let named = ["Delete SaU+202Ege", "SageU+202E 1: Add to favorites"];
    for label in named {
        assert!(client.harness.query_by_label(label).is_some(), "{label}");
    }
    asked(&mut client);
    let key = goes(&mut client, "e1");
    client.answer(&key, Err("No \u{202e}way.".into()));
    client.assert_shows(&format!("{FAILED} No U+202Eway."));
    let raw = client.texts().into_iter().map(|(text, _)| text);
    let raw: Vec<_> = raw.filter(|text| text.contains('\u{202e}')).collect();
    // The field of the name holds it as it is saved.
    assert_eq!(raw, ["Sa\u{202e}ge"]);

    // The same label after an account's address.
    let mut live = agent(Value::Null);
    live["auth"] = json!({"status": "authenticated", "email": "ada@sage.example",
        "label": "Team\u{202e}"});
    client.providers(json!([live]));
    client.assert_shows("· TeamU+202E");
}

#[test]
fn a_question_goes_with_its_server() {
    let mut client = page(Value::Null);
    bin(&mut client, "Sage");
    client.assert_shows("Remove the Sage provider instance?");
    client.change_server();
    assert!(client.harness.state().confirm.is_none());
    client.assert_hides("Remove the Sage provider instance?");
    client.press(Modifiers::NONE, Key::Enter);
    assert!(asked(&mut client).is_empty());
}
