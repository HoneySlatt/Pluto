//! The ChatGPT accounts of a Codex that the server keeps.
use eframe::egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::super::tests::{asked, browser, idle, one, provider, waiting, with};
use crate::protocol::Action;
use crate::ui::providers::testing::Client;

fn codex(status: &str) -> Value {
    provider("codex_work", "codex", json!({"status": status}))
}

fn settings() -> Value {
    json!({"providerInstances": {"codex_work": {"driver": "codex", "enabled": true,
        "displayName": "ChatGPT - Work", "config": {"enabled": true, "setupMode": "managed"}}}})
}

/// The methods the server offers, with an account for each of `accounts`: its id, its name and
/// whether it may be removed.
fn methods(accounts: &[(&str, &str, bool)]) -> Value {
    let own = [
        json!({"id": "chatgpt", "name": "Sign in with ChatGPT", "type": "agent"}),
        json!({"id": "chatgpt-change-account", "name": "Use a different ChatGPT account",
            "type": "agent"}),
    ];
    let kept = accounts.iter().map(|(id, name, can_remove)| {
        json!({"id": format!("chatgpt-profile:{id}"), "name": format!("{name} · T3 Code"),
            "accountEmail": name, "canRemove": can_remove, "type": "agent"})
    });
    own.into_iter().chain(kept).collect()
}

const TWO: [(&str, &str, bool); 2] = [
    ("a", "ada@work.example", false),
    ("b", "ada@home.example", true),
];

fn state(accounts: &[(&str, &str, bool)]) -> Value {
    with(idle("codex_work"), json!({"methods": methods(accounts)}))
}

/// The page of `live`, whose sign-in is in `state`, and the subscription's key.
#[track_caller]
fn opened(live: Value, state: Value) -> (Client, String) {
    let mut client = Client::new(settings(), json!([live]), "codex");
    client.open_page("codex_work");
    let (key, _) = one(&mut client, "provider.auth.subscribe");
    client.answer(&key, Ok(state));
    (client, key)
}

/// The sign-in asked for since the last look: its key and its method.
#[track_caller]
fn started(client: &mut Client) -> (String, String) {
    let (key, payload) = one(client, "provider.auth.start");
    assert_eq!(payload["instanceId"], "codex_work");
    assert!(payload["callbackMode"].is_string());
    let method = payload["methodId"].as_str().expect("a method");
    (key, method.to_owned())
}

/// What the page asked the server to look at again since the last look.
fn read_again(client: &mut Client) -> Vec<String> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            key,
            method: "server.refreshProviders",
            payload,
        } if key.starts_with(super::super::KEY) => {
            assert_eq!(payload, json!({"instanceId": "codex_work"}));
            Some(key)
        }
        _ => None,
    });
    sent.collect()
}

#[test]
fn a_first_account_is_connected_with_one_press() {
    let (mut client, stream) = opened(codex("unauthenticated"), state(&[]));
    client.assert_shows("ChatGPT account");
    client.assert_shows("Use your ChatGPT subscription.");
    client.assert_hides("Sign-in method");
    client.click("Continue with ChatGPT");
    let (key, method) = started(&mut client);
    assert_eq!(method, "chatgpt");
    client.answer(&key, Ok(json!({})));
    let page = browser(json!({"acceptsCallback": true}));
    let open = with(waiting("f", page), json!({"instanceId": "codex_work"}));
    client.answer(&stream, Ok(open));
    client.assert_shows("Finish signing in in your browser.");
    client.assert_shows("Open browser");
}

#[test]
fn the_address_that_connects_the_account_is_hidden_and_sent_once() {
    let label = "If the final localhost page does not load, paste its full URL here.";
    let page = browser(json!({"acceptsCallback": true}));
    let open = with(waiting("f", page), json!({"instanceId": "codex_work"}));
    let (mut client, _) = opened(codex("unauthenticated"), open);
    let field = client.find(label).expect("the field's name");
    client.click_at(field.left_bottom() + eframe::egui::vec2(20.0, 18.0));
    let address = "http://127.0.0.1:50000/auth/callback?code=hunter2";
    client.paste(address);
    let seen = |client: &Client| {
        client
            .texts()
            .iter()
            .any(|(text, _)| text.contains("hunter2"))
    };
    assert!(!seen(&client));
    client.click("Continue");
    let (key, payload) = one(&mut client, "provider.auth.complete");
    let sent = json!({"instanceId": "codex_work", "flowId": "f", "callbackUrl": address});
    assert_eq!(payload, sent);
    client.answer(&key, Err("It does not belong to this sign-in.".into()));
    client.assert_shows("It does not belong to this sign-in.");
    client.click("Continue");
    assert!(asked(&mut client).is_empty(), "nothing is left of it");
    assert!(!seen(&client));
}

#[test]
fn an_account_is_chosen_from_the_list() {
    let (mut client, stream) = opened(codex("unauthenticated"), state(&TWO));
    client.assert_shows("Use your ChatGPT subscription.");
    client.assert_hides("ada@home.example · T3 Code");
    client.click("Reconnect account");
    client.assert_shows("On OpenAI, sign in with the account you choose here.");
    client.assert_shows("Use a different account");
    assert!(
        asked(&mut client).is_empty(),
        "nothing is asked for a choice"
    );
    client.click("ada@home.example · T3 Code");
    client.click("Continue with ChatGPT");
    let (_, method) = started(&mut client);
    assert_eq!(method, "chatgpt-profile:b");
    client.assert_hides("ada@home.example · T3 Code");
    let page = browser(json!({"acceptsCallback": true}));
    let changes = json!({"instanceId": "codex_work", "methods": methods(&TWO)});
    client.answer(&stream, Ok(with(waiting("f", page), changes)));
    client.assert_shows("Continue as ada@home.example on OpenAI.");
}

#[test]
fn another_account_is_asked_for_beside_those_there_are() {
    // From the row, then from the list, by the keyboard alone.
    let (mut client, _) = opened(codex("unauthenticated"), state(&TWO));
    client.click("Use a different account");
    assert_eq!(started(&mut client).1, "chatgpt-change-account");

    let (mut client, _) = opened(codex("authenticated"), state(&TWO));
    client.click("Change account");
    // The keyboard is on the first account; two rows down is the other one.
    for _ in 0..2 {
        client.press(Modifiers::NONE, Key::Tab);
    }
    client.press(Modifiers::NONE, Key::Space);
    client.press(Modifiers::NONE, Key::Tab);
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(started(&mut client).1, "chatgpt-change-account");
}

#[test]
fn an_account_the_server_lets_go_is_removed_on_a_press() {
    let (mut client, stream) = opened(codex("unauthenticated"), state(&TWO));
    client.click("Reconnect account");
    // The first one connected once: the server keeps it.
    client.assert_hides("Remove connection");
    client.click("ada@home.example · T3 Code");
    client.click("Remove connection");
    let (key, payload) = one(&mut client, "provider.auth.removeMethod");
    let named = json!({"instanceId": "codex_work", "methodId": "chatgpt-profile:b"});
    assert_eq!(payload, named);
    client.fail(
        &key,
        json!({"_tag": "Fail", "error": {"_tag": "ProviderSetupError",
            "detail": "Only incomplete ChatGPT connections can be removed."}}),
    );
    client.assert_shows("Only incomplete ChatGPT connections can be removed.");
    client.click("Remove connection");
    let (key, _) = one(&mut client, "provider.auth.removeMethod");
    client.answer(&key, Ok(state(&TWO[..1])));
    client.answer(&stream, Ok(state(&TWO[..1])));
    client.assert_hides("ada@home.example · T3 Code");
    // The choice falls back on an account that is there.
    client.click("Continue with ChatGPT");
    assert_eq!(started(&mut client).1, "chatgpt-profile:a");
}

#[test]
fn an_older_server_offers_no_removal() {
    let mut old = methods(&TWO);
    for method in old.as_array_mut().expect("methods") {
        let method = method.as_object_mut().expect("a method");
        method.remove("canRemove");
    }
    let old = with(idle("codex_work"), json!({"methods": old}));
    let (mut client, _) = opened(codex("unauthenticated"), old);
    client.click("Reconnect account");
    client.click("ada@home.example · T3 Code");
    client.assert_hides("Remove connection");
    client.click("Cancel");
    client.assert_hides("ada@home.example · T3 Code");
    client.assert_shows("Reconnect account");
    assert!(asked(&mut client).is_empty());
}

#[test]
fn codex_is_read_again_once_when_an_account_connects() {
    let (mut client, stream) = opened(codex("unauthenticated"), state(&[]));
    // Twice: a second sign-in is heard as the first.
    for flow in ["f", "g"] {
        client.click("Continue with ChatGPT");
        let (start, _) = started(&mut client);
        client.answer(&start, Ok(json!({})));
        let page = browser(json!({"acceptsCallback": true}));
        let changes = json!({"instanceId": "codex_work", "methods": methods(&[])});
        client.answer(&stream, Ok(with(waiting(flow, page), changes.clone())));
        assert!(read_again(&mut client).is_empty());
        let done = json!({"phase": "succeeded", "methods": methods(&TWO[..1])});
        client.answer(&stream, Ok(with(idle("codex_work"), done.clone())));
        let read = read_again(&mut client);
        assert_eq!(read.len(), 1);
        client.assert_shows("Finishing sign-in\u{2026}");
        client.answer(&stream, Ok(with(idle("codex_work"), done)));
        assert!(read_again(&mut client).is_empty());
        client.answer(&read[0], Ok(json!({"providers": []})));
        client.answer(&stream, Ok(state(&[])));
    }
    client.providers(json!([codex("authenticated")]));
    client.assert_shows("Signed in with ChatGPT.");
}

#[test]
fn an_account_connected_while_the_page_was_closed_is_found() {
    let done = json!({"phase": "succeeded", "methods": methods(&TWO[..1])});
    let done = with(idle("codex_work"), done);
    let (mut client, _) = opened(codex("unauthenticated"), done.clone());
    let read = read_again(&mut client);
    assert_eq!(read.len(), 1);
    // Codex still says no: the page goes on offering a way.
    client.answer(&read[0], Ok(json!({"providers": []})));
    client.assert_shows("Reconnect account");
    client.harness.run_steps(20);
    assert!(read_again(&mut client).is_empty());

    let (mut client, _) = opened(codex("authenticated"), done);
    assert!(read_again(&mut client).is_empty(), "the server knows it");
}

#[test]
fn an_account_is_disconnected_once_confirmed_and_what_is_left_of_it_is_said() {
    let (mut client, stream) = opened(codex("authenticated"), state(&TWO));
    client.click("Disconnect");
    assert!(asked(&mut client).is_empty(), "it was not confirmed");
    client.click("Sign out");
    let (key, payload) = one(&mut client, "provider.auth.logout");
    assert_eq!(payload, json!({"instanceId": "codex_work"}));
    client.answer(&key, Ok(json!({})));
    let left = "Signed out locally. Remote revocation could not be confirmed.";
    client.answer(&stream, Ok(with(state(&TWO), json!({"message": left}))));
    client.assert_shows(left);
}

#[test]
fn nothing_is_connected_before_the_program_is_there() {
    let live = with(codex("unknown"), json!({"installed": false}));
    let (mut client, _) = opened(live, state(&[]));
    client.assert_shows("Use your ChatGPT subscription, once Codex is installed.");
    client.click("Continue with ChatGPT");
    assert!(asked(&mut client).is_empty());

    // The server did not say yet what the new instance can do.
    let mut client = Client::new(settings(), json!([]), "codex");
    client.open_page("codex_work");
    client.assert_shows("Preparing sign-in.");
    assert!(asked(&mut client).is_empty());
}

#[test]
fn a_page_left_or_another_server_closes_the_list_and_takes_no_late_answer() {
    let leave: [fn(&mut Client); 3] = [
        |client| client.open_page("codex"),
        |client| {
            client.disconnect();
            client.reconnect();
        },
        Client::change_server,
    ];
    for leave in leave {
        let (mut client, stream) = opened(codex("unauthenticated"), state(&TWO));
        client.click("Reconnect account");
        client.click("ada@home.example · T3 Code");
        client.click("Remove connection");
        let (key, _) = one(&mut client, "provider.auth.removeMethod");
        leave(&mut client);
        client.open_page("codex_work");
        client.answer(&key, Err("Too late.".into()));
        let done = json!({"phase": "succeeded"});
        client.answer(&stream, Ok(with(idle("codex_work"), done)));
        client.assert_hides("Too late.");
        client.assert_hides("ada@home.example · T3 Code");
        assert!(read_again(&mut client).is_empty());
    }
}

/// The dialog that names a new account.
fn naming() -> Client {
    let mut client = Client::new(json!({}), json!([]), "codex");
    client.open_page("codex");
    client.harness.state_mut().open_add_instance();
    client.harness.run_steps(3);
    client.click("Continue with ChatGPT");
    client.assert_shows("Add ChatGPT account");
    client.sent();
    client
}

fn created(client: &mut Client) -> Option<Value> {
    let mut sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            method: "server.updateSettings",
            payload,
            ..
        } => Some(payload["providerInstanceMutation"].clone()),
        _ => None,
    });
    sent.next()
}

#[test]
fn a_new_account_takes_a_name_and_has_an_instance_of_its_own() {
    let mut client = naming();
    client.assert_shows("Personal");
    client.press(Modifiers::COMMAND, Key::A);
    client.paste("Studio ");
    assert!(created(&mut client).is_none(), "it was not asked for");
    client.click("Continue");
    let mutation = created(&mut client).expect("an instance");
    assert_eq!(mutation["operation"], "create");
    assert_eq!(
        mutation["instance"],
        json!({"driver": "codex", "displayName": "ChatGPT - Studio", "enabled": true,
            "config": {"enabled": true, "setupMode": "managed"}})
    );
    let id = mutation["instanceId"].as_str().expect("an id");
    assert!(id.starts_with("codex_") && id.len() <= 64);
    let app = client.harness.state();
    assert!(app.add_instance.is_none());
    assert_eq!(app.providers_selected.as_deref(), Some(id));
    client.assert_shows("Preparing sign-in.");
}

#[test]
fn a_new_account_needs_a_name_and_can_be_given_up() {
    let mut client = naming();
    client.press(Modifiers::COMMAND, Key::A);
    client.press(Modifiers::NONE, Key::Backspace);
    client.press(Modifiers::NONE, Key::Enter);
    client.click("Continue");
    client.assert_shows("Add ChatGPT account");
    client.press(Modifiers::NONE, Key::Escape);
    assert!(client.harness.state().add_instance.is_none());
    assert!(created(&mut client).is_none());

    let mut client = naming();
    client.press(Modifiers::NONE, Key::Enter);
    assert!(created(&mut client).is_some());
}

#[test]
fn the_key_that_asks_for_a_new_account_does_not_create_it() {
    let mut client = Client::new(json!({}), json!([]), "codex");
    client.open_page("codex");
    client.harness.state_mut().open_add_instance();
    client.harness.run_steps(3);
    client.sent();
    client.harness.get_by_label("Continue with ChatGPT").focus();
    client.harness.run_steps(2);
    // Enter stays down, and the field of the name has the keyboard next.
    for repeat in [false, true, true, true] {
        client.harness.event(Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::NONE,
        });
        client.harness.run_steps(2);
    }
    client.assert_shows("Add ChatGPT account");
    assert!(created(&mut client).is_none());
}

#[test]
fn an_account_that_has_just_gone_is_not_replaced_by_another() {
    const GONE: &str = "The account chosen is no longer there. Choose again.";
    let (mut client, stream) = opened(codex("unauthenticated"), state(&TWO));
    client.click("Reconnect account");
    client.click("ada@home.example · T3 Code");
    client.assert_hides(GONE);
    // It goes elsewhere, as the button is pressed.
    client.answer(&stream, Ok(state(&TWO[..1])));
    client.assert_shows(GONE);
    client.click("Continue with ChatGPT");
    assert_eq!(asked(&mut client), []);
    client.click("ada@work.example · T3 Code");
    client.assert_hides(GONE);
    client.click("Continue with ChatGPT");
    assert_eq!(started(&mut client).1, "chatgpt-profile:a");
}

#[test]
fn an_account_that_goes_before_its_sign_in_starts_again_is_asked_for() {
    let (mut client, stream) = opened(codex("unauthenticated"), state(&TWO));
    client.click("Reconnect account");
    client.click("ada@home.example · T3 Code");
    client.click("Continue with ChatGPT");
    let (key, _) = started(&mut client);
    client.answer(&key, Ok(json!({})));
    let page = browser(json!({"acceptsCallback": false}));
    let open = json!({"instanceId": "codex_work", "methods": methods(&TWO)});
    client.answer(&stream, Ok(with(waiting("f", page), open)));
    client.click("Use a code instead");
    let (key, _) = one(&mut client, "provider.auth.cancel");
    let over = json!({"phase": "cancelled", "flowId": "f"});
    client.answer(&stream, Ok(with(state(&TWO[..1]), over)));
    client.answer(&key, Ok(json!({})));
    assert_eq!(asked(&mut client), []);
    client.assert_shows("What was chosen to sign in with is no longer offered. Choose again.");
    // The list is there to choose from.
    client.assert_shows("ada@work.example · T3 Code");
}

#[test]
fn a_server_that_lists_no_method_is_told_which_account_was_asked_for() {
    let (mut client, _) = opened(codex("unauthenticated"), idle("codex_work"));
    client.click("Continue with ChatGPT");
    assert_eq!(started(&mut client).1, "chatgpt");
}
