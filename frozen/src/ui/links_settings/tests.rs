//! The list and its dialogs, and an agent's request, against a server that answers what the tests
//! say.

use std::time::Duration;

use eframe::egui::{self, Key, Vec2};
use egui_kittest::kittest::{AccessKitNode, NodeT, Queryable};

use super::*;
use crate::protocol::UNKNOWN_REQUEST;
use crate::ui::dialog_parts::testing::{self, ALL, SIZE, fill_thread, open_thread, request, with};
use crate::ui::settings_parts::testing::{Client, Sent};

const CODE: &str = "PAIRCODE7Q2X";

/// The time in `days`, as the server writes it.
fn day(days: i64) -> String {
    let time = chrono::Utc::now() + chrono::TimeDelta::days(days);
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn machine(id: &str, label: &str, fields: Value) -> Value {
    let machine = json!({"environmentId": id, "label": label,
        "urls": [format!("https://{id}.example")], "access": "approval-required",
        "linkedAt": day(-20), "expiresAt": day(20), "lastReachedAt": null, "lastError": null,
        "status": "reachable"});
    with(machine, fields)
}

fn listed(machines: &[Value]) -> Value {
    json!({"links": machines})
}

fn two() -> Value {
    listed(&[
        machine("studio", "Studio", json!({})),
        machine("vps", "Hetzner box", json!({"access": "read-only"})),
    ])
}

/// The key of the only request sent, which asks for the list.
#[track_caller]
fn list_asked(client: &mut Client) -> String {
    match &client.sent()[..] {
        [Sent::Request(peer_links::LIST, key, payload)] if *payload == json!({}) => key.clone(),
        sent => panic!("{sent:?}"),
    }
}

/// The only request sent: its key, its method and its payload.
#[track_caller]
fn sent(client: &mut Client) -> (String, &'static str, Value) {
    match &client.sent()[..] {
        [Sent::Request(method, key, payload)] => (key.clone(), method, payload.clone()),
        sent => panic!("{sent:?}"),
    }
}

fn page_of(size: Vec2, permissions: &[&str], answer: Value) -> Client {
    let mut client = testing::client(KEY, size, permissions);
    client.open(CONNECTIONS_PAGE);
    let key = list_asked(&mut client);
    client.answer(&key, Ok(answer));
    client
}

/// The page as it opens, once the server sent `answer`.
fn page(answer: Value) -> Client {
    page_of(SIZE, ALL, answer)
}

/// The dialog that links a new machine, filled in.
fn filled_dialog(client: &mut Client) {
    client.click("Link");
    client.type_text("studio.example/pair");
    client.press(Key::Tab);
    client.type_text(&format!(" {CODE} "));
}

/// The dialog's button: the last "Link" drawn.
fn press_link(client: &mut Client) {
    client.click("Link");
}

fn press_with_control(client: &mut Client, key: Key) {
    for pressed in [true, false] {
        client.harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        });
    }
    client.steps(2);
}

fn paste(client: &mut Client, text: &str) {
    client.harness.event(egui::Event::Paste(text.to_owned()));
}

/// The code is nowhere in the next frames, for the eyes or for a screen reader.
#[track_caller]
fn assert_hidden(client: &mut Client) {
    for _ in 0..4 {
        client.steps(1);
        assert!(!client.mentions(CODE), "{:?}", client.texts());
        let said = |text: Option<String>| text.is_some_and(|text| text.contains(CODE));
        let heard = |node: &AccessKitNode| said(node.value()) || said(node.label());
        let mut heard = client.harness.query_all_by(heard);
        assert!(heard.next().is_none());
    }
}

/// The texts that egui can put back in `field`.
fn undoable(client: &Client, field: &str) -> Vec<String> {
    let kept = egui::TextEdit::load_state(&client.harness.ctx, egui::Id::new(field));
    let mut history = kept.expect("what egui keeps of the field").undoer();
    let mut current = Default::default();
    let mut texts = Vec::new();
    // It gives the same one again until that one is the current one. It keeps 100 at most.
    for _ in 0..=100 {
        let Some(before) = history.undo(&current).cloned() else {
            return texts;
        };
        texts.push(before.1.clone());
        current = before;
    }
    panic!("the history of {field} has no end");
}

/// What the address's field holds.
fn address(client: &Client) -> String {
    let field = client.harness.get_by_label("Address");
    field.accesskit_node().value().unwrap_or_default()
}

/// A thread whose agent asks for a link, with the dialog that accepts it open on what is listed,
/// and read.
fn asked_with(fields: Value, button: &str, answer: Value) -> Client {
    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(&mut client, json!({}), &[link_request(fields)]);
    assert_eq!(client.sent(), []);
    client.click(button);
    let key = list_asked(&mut client);
    client.answer(&key, Ok(answer));
    client.read();
    client
}

fn link_request(fields: Value) -> Value {
    request(
        "link_request",
        with(
            json!({"linkStatus": "pending", "reason": "Deploy from there"}),
            fields,
        ),
    )
}

#[test]
fn a_server_that_links_no_machine_shows_nothing_of_it() {
    // One that is older, and one whose policy refuses.
    let mut older = Client::new(KEY, SIZE, Some(ALL));
    older.open(CONNECTIONS_PAGE);
    let mut refused = testing::client(KEY, SIZE, ALL);
    refused.app().state.config["managedPolicy"] = json!({"limits": {"linkedEnvironments": false}});
    refused.open(CONNECTIONS_PAGE);
    for mut client in [older, refused] {
        assert!(!client.mentions("Linked environments"));
        assert_eq!(client.sent(), []);
        client.app().settings_search = "vps".into();
        client.steps(2);
        assert!(!client.shows("Linked environments"));
    }
}

#[test]
fn the_list_is_asked_for_when_somebody_is_about_to_read_it() {
    let mut client = testing::client(KEY, SIZE, ALL);
    client.open(0);
    assert_eq!(client.sent(), []);
    client.open(CONNECTIONS_PAGE);
    let key = list_asked(&mut client);
    assert!(client.shows("Loading linked environments\u{2026}"));
    client.answer(&key, Ok(two()));
    assert!(client.shows("Studio") && client.shows("Hetzner box"));

    // Nothing is asked nor drawn while nothing happens.
    assert!(client.rest() > Duration::from_secs(10));
    client.pass(3600.0);
    assert_eq!(client.sent(), []);

    // The window comes back: the list shown stays until the next one.
    for focused in [false, true] {
        client.harness.input_mut().focused = focused;
        client.steps(3);
    }
    let key = list_asked(&mut client);
    assert!(client.shows("Studio"));
    client.answer(&key, Ok(listed(&[])));
    assert!(client.mentions("No linked environments.") && !client.shows("Studio"));

    // The page closes with what it knew.
    client.open(0);
    assert!(client.app().links.machines.is_none());
    client.open(CONNECTIONS_PAGE);
    let late = list_asked(&mut client);
    client.open(0);
    client.answer(&late, Ok(two()));
    assert!(client.app().links.machines.is_none());
    client.open(CONNECTIONS_PAGE);
    let key = list_asked(&mut client);
    // The answer to a page closed since is not this one's.
    client.answer(&late, Ok(two()));
    assert!(client.shows("Loading linked environments\u{2026}"));
    client.answer(&key, Ok(two()));
    assert!(client.shows("Studio"));
}

#[test]
fn a_list_that_cannot_be_read_says_why_and_is_asked_again_on_request() {
    let mut client = testing::client(KEY, SIZE, ALL);
    client.open(CONNECTIONS_PAGE);
    let key = list_asked(&mut client);
    client.answer(&key, Err(UNKNOWN_REQUEST));
    assert!(client.mentions("Could not load linked environments. "));
    assert!(client.mentions(UNKNOWN_REQUEST));
    client.steps(10);
    assert_eq!(client.sent(), []);
    client.click("Try again");
    let key = list_asked(&mut client);
    client.answer(&key, Ok(json!({"machines": []})));
    assert!(client.mentions("The server's answer could not be read."));
    client.click("Try again");
    let key = list_asked(&mut client);
    let unread = json!({"links": [machine("studio", "Studio", json!({})), {"label": "?"}]});
    client.answer(&key, Ok(unread));
    assert!(client.shows("Studio") && client.mentions("cannot read"));
}

#[test]
fn a_machine_tells_how_its_link_stands() {
    let client = page(listed(&[
        machine(
            "a",
            "Studio",
            json!({"urls": ["https://a.example", "http://10.0.0.4:3773"]}),
        ),
        machine("b", "Attic", json!({"status": "unreachable"})),
        machine(
            "c",
            "Office",
            json!({"expiresAt": day(-1), "access": "full-access"}),
        ),
        machine("d", "Boat", json!({"expiresAt": day(3)})),
        machine(
            "e",
            "Shed",
            json!({"lastError": "The agent there is too old."}),
        ),
        machine(
            "f",
            "Barn",
            json!({"status": "dreaming", "access": "later-access"}),
        ),
    ]));
    for wanted in [
        "Supervised \u{b7} Reachable",
        "https://a.example, http://10.0.0.4:3773",
        "Supervised \u{b7} Not answering right now.",
        "Full access \u{b7} Expired. Link it again with a new pairing code.",
        "Supervised \u{b7} Expires in 3 days. Link it again to renew.",
        "Supervised \u{b7} The agent there is too old.",
        "later-access \u{b7} In a state that this version of Pluto does not know: dreaming",
    ] {
        assert!(client.shows(wanted), "{wanted}: {:?}", client.texts());
    }
}

#[test]
fn a_link_sends_what_was_chosen() {
    let mut client = page(listed(&[]));
    client.click("Link");
    assert!(client.shows("Link Workshop to another machine"));
    assert_eq!(client.focused().as_deref(), Some("Address"));
    // Where the code goes, in full, before it is typed.
    client.type_text("https://trusted.example@evil.example:8443/pair");
    assert!(client.shows("The code goes to https://evil.example:8443"));
    assert!(client.mentions("Pluto cannot confirm that it is one of your machines"));
    assert!(!client.mentions("not encrypted"));
    client.press(Key::Tab);
    client.type_text(&format!(" {CODE} "));
    assert!(!client.mentions(CODE));
    press_link(&mut client);
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "peerLinks.link");
    // The least, unless something else is chosen.
    assert_eq!(
        payload,
        json!({"url": "https://evil.example:8443", "pairingCode": CODE, "access": "read-only"})
    );
    // It stays until the answer, and asks once.
    assert!(client.shows("Linking\u{2026}"));
    client.press(Key::Escape);
    client.press(Key::Enter);
    assert!(client.app().links.dialog_open());
    assert_eq!(client.sent(), []);
    client.answer(&key, Ok(machine("studio", "Studio", json!({}))));
    assert!(!client.app().links.dialog_open());
    assert_eq!(client.toasts(), ["Linked Studio"]);
    // The list as it is now.
    let key = list_asked(&mut client);
    client.answer(&key, Ok(two()));
    assert!(client.shows("Studio"));
}

#[test]
fn full_access_says_what_it_lets_the_agents_do() {
    let mut client = page(listed(&[]));
    filled_dialog(&mut client);
    let warned = "This machine's agents will act on the other one as you would";
    assert!(!client.mentions(warned));
    client.click("Full access");
    assert!(client.mentions(warned));
    // What is typed next does not go into the address.
    assert_eq!(client.focused().as_deref(), Some("Full access"));
    press_link(&mut client);
    let (_, _, payload) = sent(&mut client);
    assert_eq!(
        payload,
        json!({"url": "https://studio.example", "pairingCode": CODE, "access": "full-access"})
    );
}

#[test]
fn an_address_is_checked_before_a_code_is_sent_there() {
    let mut client = page(listed(&[]));
    client.click("Link");
    client.type_text("ftp://studio.example");
    assert!(client.mentions("Enter an address that begins with https:// or http://."));
    client.press(Key::Tab);
    client.type_text(CODE);
    client.press(Key::Enter);
    press_link(&mut client);
    assert_eq!(client.sent(), []);
    client.click("Cancel");

    // Nothing without a code.
    client.click("Link");
    client.type_text("https://studio.example:3773");
    press_link(&mut client);
    assert_eq!(client.sent(), []);
}

/// As the server does: it sends no credential in the clear over a network.
#[test]
fn an_address_that_the_server_refuses_is_refused_before_it_is_asked() {
    let refusal = |origin: &str| {
        format!(
            "{origin} is plain http, which would send the link's credentials unencrypted. Use \
             its https address, or its Tailscale address."
        )
    };
    let typed = |address: &str| {
        let mut client = page(listed(&[]));
        client.click("Link");
        client.type_text(address);
        client.press(Key::Tab);
        client.type_text(CODE);
        client
    };
    for address in [
        "http://studio.example:3773",
        "http://192.168.1.4:3773",
        "http://10.0.0.2",
        "http://100.64.0.2:3773",
    ] {
        let mut client = typed(address);
        assert!(client.shows(&refusal(address)), "{address}");
        client.press(Key::Enter);
        press_link(&mut client);
        assert_eq!(client.sent(), [], "{address}");
    }
    for address in ["http://box.tail-1a2b.ts.net:3773", "http://127.0.0.1:3774"] {
        let mut client = typed(address);
        assert!(!client.mentions("unencrypted"), "{address}");
        press_link(&mut client);
        assert_eq!(sent(&mut client).2["url"], address);
    }

    let fields = json!({"url": "http://192.168.1.4:3773"});
    let mut client = asked_with(fields, "Review link\u{2026}", two());
    client.type_text(CODE);
    assert!(client.shows(&refusal("http://192.168.1.4:3773")));
    client.press(Key::Enter);
    assert_eq!(client.sent(), []);
}

/// The link that Pluto and T3 make for a new client holds the code after the address.
#[test]
fn a_pairing_link_is_split_into_its_address_and_its_code() {
    let link = format!("https://studio.example:3773/pair#token={CODE}");
    let expected = json!({"url": "https://studio.example:3773", "pairingCode": CODE,
        "access": "read-only"});
    for field in ["Address", "Pairing code"] {
        let mut client = page(listed(&[]));
        client.click("Link");
        client.type_text("attic");
        client.click_named(field);
        paste(&mut client, &link);
        assert_hidden(&mut client);
        assert_eq!(address(&client), "https://studio.example:3773");
        assert!(client.shows("The code goes to https://studio.example:3773"));
        assert_eq!(client.focused().as_deref(), Some("Pairing code"));
        // Nothing brings it back.
        client.pass(5.0);
        for field in ["Address", "Pairing code"] {
            client.click_named(field);
            press_with_control(&mut client, Key::Z);
            assert_hidden(&mut client);
            assert_eq!(address(&client), "https://studio.example:3773");
        }
        press_link(&mut client);
        assert_eq!(sent(&mut client).2, expected, "{field}");
    }

    // Typed by hand: what follows its first letter goes where it does.
    for field in ["Address", "Pairing code"] {
        let mut client = page(listed(&[]));
        client.click("Link");
        client.click_named(field);
        for letter in link.chars() {
            client.harness.event(egui::Event::Text(letter.to_string()));
            for _ in 0..2 {
                client.steps(1);
                assert!(!address(&client).contains("token=P"));
            }
        }
        assert_hidden(&mut client);
        assert_eq!(address(&client), "https://studio.example:3773");
        press_link(&mut client);
        assert_eq!(sent(&mut client).2, expected, "{field}");
    }
}

#[test]
fn a_pairing_link_does_not_outlive_its_dialog() {
    let mut client = page(listed(&[]));
    client.click("Link");
    client.type_text("a");
    client.pass(5.0);
    paste(
        &mut client,
        &format!("https://studio.example/pair#token={CODE}"),
    );
    client.steps(2);
    client.pass(5.0);
    client.press(Key::Escape);
    assert!(!client.app().links.dialog_open());
    for field in ["peer-link-address", "peer-link-code"] {
        let kept = undoable(&client, field);
        assert!(!kept.iter().any(|text| text.contains(CODE)), "{kept:?}");
    }
    client.click("Link");
    assert_eq!(address(&client), "");
    for _ in 0..3 {
        press_with_control(&mut client, Key::Z);
        assert_hidden(&mut client);
        assert_eq!(address(&client), "");
    }

    // Nor does an address, which would be another machine's.
    client.type_text("attic.example");
    client.pass(5.0);
    assert_eq!(undoable(&client, "peer-link-address").len(), 2);
    client.press(Key::Escape);
    client.click("Link");
    for _ in 0..3 {
        press_with_control(&mut client, Key::Z);
        assert_eq!(address(&client), "");
    }
}

/// Where the dialog knows the machine, a link to another place brings no code there.
#[test]
fn a_pairing_link_for_another_place_is_not_used() {
    let fields = json!({"url": "https://studio.example:3773/x"});
    let mut client = asked_with(fields, "Review link\u{2026}", two());
    paste(
        &mut client,
        &format!("https://attic.example/pair#token={CODE}"),
    );
    assert_hidden(&mut client);
    assert!(client.shows(
        "This pairing link is for https://attic.example, and the code goes to \
         https://studio.example:3773."
    ));
    press_link(&mut client);
    assert_eq!(client.sent(), []);
    paste(
        &mut client,
        &format!("https://studio.example:3773/pair#token={CODE}"),
    );
    assert_hidden(&mut client);
    assert!(!client.mentions("attic.example"));
    client.press(Key::Enter);
    assert_eq!(sent(&mut client).2["answer"]["pairingCode"], CODE);
}

#[test]
fn what_a_link_gives_follows_the_level_chosen() {
    let reads = "Agents here can then read projects and threads there.";
    let drives = "Agents here can then launch, message and wait on threads there.";
    let mut client = page(listed(&[]));
    client.click("Link");
    assert!(client.mentions(reads) && !client.mentions(drives));
    client.click("Supervised");
    assert!(client.mentions(drives) && !client.mentions(reads));

    // That of the link there is already.
    let mut client = asked_with(json!({}), "Choose machine\u{2026}", two());
    client.click("Hetzner box");
    assert!(client.mentions(reads) && !client.mentions(drives));
    client.click("Studio");
    assert!(client.mentions(drives) && !client.mentions(reads));
}

#[test]
fn a_code_never_goes_to_another_place_than_the_one_it_was_typed_for() {
    let mut client = page(listed(&[]));
    filled_dialog(&mut client);
    let has_code = |client: &Client| client.mentions("\u{2022}\u{2022}\u{2022}");
    assert!(has_code(&client));
    // A path changes nothing of where it goes.
    client.click_named("Address");
    client.press(Key::End);
    client.type_text("/more");
    assert!(has_code(&client));
    client.press(Key::Home);
    client.type_text("evil-");
    assert!(client.shows("The code goes to https://evil-studio.example"));
    assert!(!has_code(&client));
    client.press(Key::Enter);
    press_link(&mut client);
    assert_eq!(client.sent(), []);
    // Nor is one that was erased an undo away.
    client.click_named("Pairing code");
    client.type_text(CODE);
    client.pass(5.0);
    press_with_control(&mut client, Key::A);
    client.press(Key::Backspace);
    assert!(!has_code(&client));
    press_with_control(&mut client, Key::Z);
    assert!(!has_code(&client));

    // Nor does it outlive the dialog.
    client.type_text(CODE);
    assert!(has_code(&client));
    client.press(Key::Escape);
    assert!(!client.app().links.dialog_open());
    client.click("Link");
    client.type_text("evil-studio.example");
    assert!(!has_code(&client));
}

#[test]
fn a_refusal_keeps_the_dialog_and_never_repeats_the_code() {
    let mut client = page(listed(&[]));
    filled_dialog(&mut client);
    client.press(Key::Enter);
    let (key, ..) = sent(&mut client);
    client.answer(&key, Err(&format!("{CODE} is not a code of this machine.")));
    assert!(client.shows("The pairing code was not accepted."));
    assert!(!client.mentions(CODE) && client.toasts().is_empty());
    assert!(client.app().links.form().unwrap().job.is_none());
    // What was typed is there to be sent again.
    list_asked(&mut client);
    press_link(&mut client);
    let (key, _, payload) = sent(&mut client);
    assert_eq!(payload["pairingCode"], CODE);
    assert!(!client.mentions("was not accepted"));
    client.answer(&key, Err("That machine is this one."));
    assert!(client.shows("That machine is this one."));
}

#[test]
fn a_link_without_an_answer_may_have_been_made() {
    let mut client = page(listed(&[]));
    filled_dialog(&mut client);
    press_link(&mut client);
    let (key, ..) = sent(&mut client);
    client.answer(&key, Err(NO_RECEIPT));
    assert!(client.mentions("https://studio.example may have been linked."));
    // The list tells.
    list_asked(&mut client);

    press_link(&mut client);
    sent(&mut client);
    client.lose_connection();
    assert!(client.mentions("The connection was lost before the server answered."));
    assert!(client.shows("Not connected to the server."));
    press_link(&mut client);
    assert_eq!(client.sent(), []);
    client.reconnect();
    list_asked(&mut client);
    assert!(!client.shows("Not connected to the server."));

    // The page closed meanwhile: a toast says it.
    press_link(&mut client);
    let (key, ..) = sent(&mut client);
    client.open(0);
    assert!(!client.app().links.dialog_open());
    client.answer(&key, Err(NO_RECEIPT));
    assert_eq!(
        client.toasts(),
        ["https://studio.example may have been linked"]
    );
}

#[test]
fn a_late_answer_leaves_a_newer_dialog_alone() {
    for result in [Ok(machine("studio", "Studio", json!({}))), Err("Refused.")] {
        let mut client = page(listed(&[]));
        filled_dialog(&mut client);
        press_link(&mut client);
        let (key, ..) = sent(&mut client);
        client.open(0);
        client.open(CONNECTIONS_PAGE);
        client.click("Link");
        client.type_text("second.example");
        let toast = match result {
            Ok(_) => "Linked Studio",
            Err(_) => "Could not link https://studio.example",
        };
        client.answer(&key, result);
        assert!(client.app().links.dialog_open());
        assert!(client.shows("The code goes to https://second.example"));
        assert!(client.app().links.form().unwrap().failure.is_none());
        assert_eq!(client.toasts(), [toast]);
    }
}

#[test]
fn an_answer_from_the_last_server_changes_nothing() {
    let mut client = page(two());
    client.click("Link");
    client.type_text("studio.example");
    client.press(Key::Tab);
    client.type_text(CODE);
    press_link(&mut client);
    let (key, ..) = sent(&mut client);
    client.app().links.forget_server();
    client.steps(2);
    assert!(!client.app().links.dialog_open() && !client.shows("Studio"));
    let first = list_asked(&mut client);
    client.answer(&key, Err("Refused."));
    assert!(client.toasts().is_empty());

    // Nor is anything said of what it was asked once its connection goes.
    client.answer(&first, Ok(listed(&[])));
    filled_dialog(&mut client);
    press_link(&mut client);
    sent(&mut client);
    client.app().forget_server();
    client.lose_connection();
    assert!(client.toasts().is_empty(), "{:?}", client.toasts());

    // No dialog is there to say it for a machine being forgotten.
    let mut client = page(two());
    client.click_named("Forget Studio");
    client.click("Forget");
    sent(&mut client);
    client.app().forget_server();
    client.lose_connection();
    assert!(client.toasts().is_empty(), "{:?}", client.toasts());

    // Its list was on its way too.
    let mut client = page(two());
    client.app().links.forget_server();
    client.steps(2);
    let first = list_asked(&mut client);
    client.app().links.forget_server();
    client.steps(2);
    let next = list_asked(&mut client);
    client.answer(&first, Ok(two()));
    assert!(!client.shows("Studio"));
    client.answer(&next, Ok(listed(&[])));
    assert!(client.mentions("No linked environments."));
}

#[test]
fn a_machine_is_linked_again_where_the_server_knows_it() {
    let there = json!({"urls": ["http://127.0.0.1:3773", "https://studio.example/x",
        "https://studio.tail.example"], "expiresAt": day(-1)});
    let mut client = page(listed(&[machine("studio", "Studio", there)]));
    client.click_named("Link Studio again");
    assert!(client.shows("Link Studio again"));
    // Its own addresses: none is asked for, nor doubted.
    assert_eq!(address(&client), "https://studio.example");
    assert_eq!(client.focused().as_deref(), Some("Pairing code"));
    assert!(client.shows("The code goes to https://studio.example, https://studio.tail.example"));
    assert!(!client.mentions("Pluto cannot confirm"));
    client.type_text(CODE);
    client.click("Auto");
    press_link(&mut client);
    let (_, method, payload) = sent(&mut client);
    assert_eq!(method, "peerLinks.link");
    assert_eq!(
        payload,
        json!({"url": "https://studio.example",
            "alternateUrls": ["https://studio.tail.example"], "pairingCode": CODE,
            "access": "auto", "expectedEnvironmentId": "studio", "expectedLabel": "Studio"})
    );

    // Known only by an address of the server's own machine, where the server lets nobody be
    // expected: whatever answers there is linked.
    let nowhere = json!({"urls": ["http://localhost:3773"]});
    let mut client = page(listed(&[machine("studio", "Studio", nowhere)]));
    client.click_named("Link Studio again");
    assert_eq!(address(&client), "http://localhost:3773");
    assert_eq!(client.focused().as_deref(), Some("Pairing code"));
    assert!(client.mentions("Pluto cannot confirm that it is one of your machines"));
    client.type_text(CODE);
    press_link(&mut client);
    let (key, _, payload) = sent(&mut client);
    assert_eq!(
        payload,
        json!({"url": "http://localhost:3773", "pairingCode": CODE, "access": "read-only"})
    );
    client.answer(&key, Err("Refused."));
    list_asked(&mut client);
    // Another can be typed in its place.
    client.click_named("Address");
    press_with_control(&mut client, Key::A);
    client.type_text("studio.example");
    client.press(Key::Tab);
    client.type_text(CODE);
    press_link(&mut client);
    let (_, _, payload) = sent(&mut client);
    assert_eq!(payload["url"], "https://studio.example");
    assert_eq!(payload["expectedEnvironmentId"], "studio");
}

/// The pages have other names in Pluto and in T3: the list to look in has the same.
#[test]
fn where_to_find_a_code_and_a_session_holds_for_both_clients() {
    let mut client = page(two());
    client.click("Link");
    assert!(client.mentions("under Authorized clients"));
    assert!(client.shows("From Authorized clients there, or t3 pair"));
    assert!(!client.mentions("Sharing & access"));
    client.press(Key::Escape);
    client.click_named("Forget Studio");
    client.click("Forget");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({"removed": true, "endedThere": false})));
    assert!(client.mentions("under Authorized clients in Studio's settings"));
    assert!(!client.mentions("Sharing & access"));
}

#[test]
fn a_machine_is_forgotten_once_that_is_confirmed() {
    let mut client = page(two());
    client.click_named("Forget Studio");
    assert!(client.shows("Forget Studio?") && client.mentions("Agents here stop working there"));
    // The answer that ends nothing comes first.
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    client.press(Key::Enter);
    assert!(!client.app().links.dialog_open());
    assert_eq!(client.sent(), []);

    client.click_named("Forget Studio");
    client.click("Forget");
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "peerLinks.unlink");
    assert_eq!(payload, json!({"environmentId": "studio"}));
    // Once, and the other machine's button is free.
    assert!(client.shows("Forgetting\u{2026}"));
    client.click_named("Forget Studio");
    assert!(!client.app().links.dialog_open());
    client.click_named("Forget Hetzner box");
    assert!(client.shows("Forget Hetzner box?"));
    client.answer(&key, Ok(json!({"removed": true, "endedThere": true})));
    // The answer about one leaves the question about the other.
    assert!(client.shows("Forget Hetzner box?") && client.toasts().is_empty());
    list_asked(&mut client);
}

#[test]
fn a_machine_forgotten_here_alone_is_said() {
    for (answer, expected) in [
        (
            Ok(json!({"removed": true, "endedThere": false})),
            "Studio did not answer",
        ),
        // An older server says less.
        (Ok(json!({"removed": true})), "Studio did not answer"),
        (Err("The file is locked."), "Could not forget Studio"),
        (Err(NO_RECEIPT), "Studio may have been forgotten"),
    ] {
        let mut client = page(two());
        client.click_named("Forget Studio");
        client.click("Forget");
        let (key, ..) = sent(&mut client);
        client.answer(&key, answer);
        assert_eq!(client.toasts(), [expected]);
        assert!(!client.app().links.is_forgetting("studio"));
        list_asked(&mut client);
    }
}

#[test]
fn what_the_connection_may_not_do_is_not_asked() {
    let mut client = testing::client(KEY, SIZE, &["orchestration:read", ACCESS_WRITE]);
    client.open(CONNECTIONS_PAGE);
    assert_eq!(client.sent(), []);
    assert!(client.mentions("cannot view the linked environments"));
    // It may still link one, for which it needs no list.
    filled_dialog(&mut client);
    press_link(&mut client);
    let (key, method, _) = sent(&mut client);
    assert_eq!(method, "peerLinks.link");
    client.answer(&key, Ok(machine("studio", "Studio", json!({}))));
    assert_eq!(client.sent(), []);

    let mut client = page_of(SIZE, &["orchestration:read", ACCESS_READ], two());
    assert!(client.shows("Studio") && client.mentions("https://studio.example"));
    assert!(!client.has_named("Link an environment"));
    assert!(!client.has_named("Forget Studio") && !client.has_named("Link Studio again"));
    assert_eq!(client.sent(), []);
}

#[test]
fn a_lost_connection_keeps_the_list_and_stops_the_changes() {
    let mut client = page(two());
    client.lose_connection();
    assert!(client.mentions("this list may have changed since") && client.shows("Studio"));
    client.click_named("Forget Studio");
    client.click_named("Link an environment");
    assert!(!client.app().links.dialog_open());
    assert_eq!(client.sent(), []);
    client.reconnect();
    let key = list_asked(&mut client);
    client.answer(&key, Ok(listed(&[])));
    assert!(!client.shows("Studio"));
}

#[test]
fn the_keyboard_reaches_everything_in_the_dialog_and_stays_there() {
    let mut client = page(listed(&[]));
    filled_dialog(&mut client);
    let reached = client.tabs(9);
    let round = [
        "Read only",
        "Supervised",
        "Auto-accept edits",
        "Auto",
        "Full access",
        "Cancel",
        "Link",
        "Close",
        "Address",
    ];
    assert_eq!(reached, round);
    client.tabs(3);
    client.press(Key::Space);
    assert_eq!(client.focused().as_deref(), Some("Supervised"));
    client.press(Key::Tab);
    client.press(Key::Enter);
    assert!(client.app().links.dialog_open());
    client.tabs(4);
    assert_eq!(client.focused().as_deref(), Some("Link"));
    client.press(Key::Enter);
    let (_, _, payload) = sent(&mut client);
    assert_eq!(payload["access"], "auto-accept-edits");
}

#[test]
fn the_searches_lead_to_the_list() {
    let mut client = page(two());
    client.app().settings_search = "vps agents".into();
    client.steps(2);
    client.click("Linked environments");
    let reached = client.app().settings_target.as_ref();
    assert!(reached.is_some_and(|reached| reached.pulse_from.is_some()));
}

#[test]
fn an_agent_that_names_an_address_gets_a_link_there() {
    let fields = json!({"url": "https://studio.example:3773/x", "label": "My server",
        "environmentId": "vps", "requestedAccess": "full-access"});
    let mut client = asked_with(fields, "Review link\u{2026}", two());
    // The name and the id that came beside the address prove nothing.
    assert!(client.shows("Link https://studio.example:3773"));
    assert!(client.shows("The code goes to https://studio.example:3773"));
    assert!(client.mentions("Pluto cannot confirm that it is one of your machines"));
    assert!(client.mentions("Your answer wakes the agent that asked."));
    // What it asks for is said, and not chosen for the user.
    assert!(client.shows("The agent asks for: Full access."));
    client.type_text(CODE);
    client.click("Supervised");
    press_link(&mut client);
    let (key, method, payload) = sent(&mut client);
    assert_eq!(method, "peerLinks.answerRequest");
    assert_eq!(
        payload,
        json!({"threadId": "t", "turnItemId": "i", "answer": {"type": "link",
            "urls": ["https://studio.example:3773"], "pairingCode": CODE,
            "access": "approval-required"}})
    );
    client.answer(&key, Ok(json!({})));
    assert!(!client.app().links.dialog_open() && client.toasts().is_empty());
    // It is not answered twice meanwhile.
    client.click("Review link\u{2026}");
    assert!(!client.app().links.dialog_open());
    // The machine's own answer comes later, in the thread.
    let ended = json!({"linkStatus": "linked", "status": "completed", "linkedLabel": "Studio"});
    fill_thread(&mut client, &[link_request(ended)]);
    assert_eq!(client.toasts(), ["Linked Studio"]);
    client.steps(5);
    assert_eq!(client.toasts().len(), 1);
}

#[test]
fn a_link_that_fails_after_the_answer_is_told() {
    let fields = json!({"url": "https://attic.example"});
    let mut client = asked_with(fields, "Review link\u{2026}", two());
    client.type_text(CODE);
    client.press(Key::Enter);
    let (key, ..) = sent(&mut client);
    client.answer(&key, Ok(json!({})));
    assert!(client.toasts().is_empty());
    let ended = json!({"linkStatus": "failed", "status": "failed",
        "failure": "The other machine did not answer."});
    fill_thread(&mut client, &[link_request(ended)]);
    assert_eq!(client.toasts(), ["Could not link the machine"]);
    assert!(client.shows("The other machine did not answer."));
}

#[test]
fn an_agent_that_names_no_machine_leaves_the_choice() {
    let mut client = asked_with(
        json!({"hint": "my hetzner box"}),
        "Choose machine\u{2026}",
        two(),
    );
    // The one its words point at is chosen first, and its link is used as it is.
    assert!(client.mentions("already linked to Hetzner box, with this access: Read only"));
    client.click("Use this link");
    let (_, method, payload) = sent(&mut client);
    assert_eq!(method, "peerLinks.answerRequest");
    assert_eq!(
        payload,
        json!({"threadId": "t", "turnItemId": "i",
            "answer": {"type": "use-existing", "environmentId": "vps"}})
    );

    let mut client = asked_with(json!({}), "Choose machine\u{2026}", two());
    client.click("Link");
    assert_eq!(client.sent(), [], "nothing is chosen yet");
    // The keyboard stays where it is as the choice changes what follows.
    assert_eq!(client.focused().as_deref(), Some("Studio"));
    client.press(Key::Tab);
    client.press(Key::Space);
    assert!(client.shows("Use this link"));
    assert_eq!(client.focused().as_deref(), Some("Hetzner box"));
    client.press(Key::Tab);
    client.press(Key::Space);
    assert_eq!(client.focused().as_deref(), Some("Another address\u{2026}"));
    client.press(Key::Tab);
    client.type_text("https://attic.example");
    client.press(Key::Tab);
    client.type_text(CODE);
    client.press(Key::Enter);
    let (_, _, payload) = sent(&mut client);
    assert_eq!(
        payload["answer"],
        json!({"type": "link", "urls": ["https://attic.example"], "pairingCode": CODE,
            "access": "read-only"})
    );
}

/// The dialog opens on a click, and its button may be where that click was.
#[test]
fn a_link_is_not_given_by_the_click_that_opened_its_dialog() {
    let mut client = testing::client(KEY, SIZE, ALL);
    let asks = link_request(json!({"hint": "my hetzner box"}));
    open_thread(&mut client, json!({}), &[asks]);
    client.click("Choose machine\u{2026}");
    let key = list_asked(&mut client);
    // The machine is named once the list came, however long that took.
    client.read();
    client.answer(&key, Ok(two()));
    client.click("Use this link");
    assert_eq!(client.sent(), []);
    client.read();
    client.click("Use this link");
    let (_, method, _) = sent(&mut client);
    assert_eq!(method, "peerLinks.answerRequest");
}

#[test]
fn a_link_that_expired_is_made_again_for_an_agent() {
    let old = machine("studio", "Studio", json!({"expiresAt": day(-1)}));
    let fields = json!({"environmentId": "studio", "label": "Another name"});
    let mut client = asked_with(fields, "Choose machine\u{2026}", listed(&[old]));
    assert!(client.shows("Link Studio"));
    client.type_text(CODE);
    client.press(Key::Enter);
    let (_, _, payload) = sent(&mut client);
    assert_eq!(
        payload["answer"],
        json!({"type": "link", "urls": ["https://studio.example"], "pairingCode": CODE,
            "access": "read-only", "environmentId": "studio", "label": "Studio"})
    );
}

#[test]
fn a_request_answered_elsewhere_closes_its_dialog() {
    let mut client = asked_with(json!({}), "Choose machine\u{2026}", two());
    fill_thread(
        &mut client,
        &[link_request(
            json!({"linkStatus": "declined", "status": "completed"}),
        )],
    );
    assert!(!client.app().links.dialog_open() && !client.shows("Codex asks"));
    // The list went with it.
    assert!(client.app().links.machines.is_none());

    // One's own answer, taken elsewhere first.
    let mut client = asked_with(json!({}), "Choose machine\u{2026}", two());
    client.click("Studio");
    client.click("Use this link");
    let (key, ..) = sent(&mut client);
    client.answer(&key, Err("This link request was already answered."));
    assert!(client.shows("This link request was already answered."));
    assert!(client.app().links.dialog_open());

    // The server stops linking machines.
    let mut refused = asked_with(json!({}), "Choose machine\u{2026}", two());
    let policy = json!({"limits": {"linkedEnvironments": false}});
    refused.app().state.config["managedPolicy"] = policy;
    refused.steps(2);
    assert!(!refused.app().links.dialog_open());

    // Another thread is opened behind it.
    client.app().select_thread(Some("other".into()));
    client.steps(3);
    assert!(!client.app().links.dialog_open());
}

#[test]
fn a_card_says_who_can_answer_it() {
    let mut client = testing::client(KEY, SIZE, &["orchestration:read", "orchestration:operate"]);
    open_thread(&mut client, json!({}), &[link_request(json!({}))]);
    assert!(client.shows("Only a session that manages access here can answer this."));
    assert!(!client.shows("Decline") && !client.shows("Choose machine\u{2026}"));

    // A server that links no machine refuses every client.
    let mut client = testing::client(KEY, SIZE, ALL);
    let policy = json!({"limits": {"linkedEnvironments": false}});
    client.app().state.config["managedPolicy"] = policy;
    let moves = request("handoff_request", json!({"handoffStatus": "pending"}));
    for (asked, words) in [
        (
            link_request(json!({})),
            "This server does not link machines: the request can only be declined.",
        ),
        (
            moves,
            "This server does not move threads: the request can only be declined.",
        ),
    ] {
        open_thread(&mut client, json!({}), &[asked]);
        assert!(client.shows(words), "{:?}", client.texts());
        assert!(!client.mentions("T3 Code"));
        assert!(!client.shows("Choose machine\u{2026}"));
    }

    let mut client = testing::client(KEY, SIZE, ALL);
    open_thread(&mut client, json!({}), &[link_request(json!({}))]);
    assert!(client.shows("Your answer wakes the agent, which goes on with its work."));
    assert!(client.shows("Decline") && client.shows("Choose machine\u{2026}"));
    // Enter opens the dialog, and does not answer it.
    client.lose_connection();
    client.click("Choose machine\u{2026}");
    assert!(!client.app().links.dialog_open());
}

#[test]
fn a_dialog_over_a_thread_keeps_its_keys() {
    let mut client = testing::client(KEY, SIZE, ALL);
    client.app().allow_turn_starts();
    open_thread(&mut client, json!({}), &[link_request(json!({}))]);
    client.type_text("My draft");
    client.click("Choose machine\u{2026}");
    // Enter answers the dialog, and sends nothing of what stands behind.
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    client.press(Key::Enter);
    client.steps(3);
    assert!(!client.app().links.dialog_open());
    assert_eq!(client.app().composer, "My draft");

    client.click("Choose machine\u{2026}");
    client.app().state.config["keybindings"] = json!([{"command": "commandPalette.toggle",
        "shortcut": {"key": "k", "modKey": true}}]);
    press_with_control(&mut client, Key::K);
    assert!(client.app().links.dialog_open() && !client.app().palette.open);
    client.press(Key::Escape);
    assert!(!client.app().links.dialog_open());
    assert!(client.shows("Choose machine\u{2026}"));
    press_with_control(&mut client, Key::K);
    assert!(client.app().palette.open);
}

/// For whoever wants to look at them (see `Client::picture`).
#[test]
fn the_list_and_its_dialogs_are_drawn_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let machines = listed(&[
            machine(
                "studio",
                "Studio",
                json!({"urls": ["https://studio.example", "https://studio.tail-1a2b.ts.net:3773"],
                    "access": "full-access"}),
            ),
            machine(
                "vps",
                "Hetzner box",
                json!({"access": "read-only", "status": "unreachable"}),
            ),
            machine(
                "attic",
                "The machine in the attic",
                json!({"expiresAt": day(-1)}),
            ),
        ]);
        let mut client = page_of(Vec2::new(width, 1300.0), ALL, machines.clone());
        // In view, once its mark is gone.
        let target = LINKS_TARGET.to_owned();
        client.app().open_settings_result(CONNECTIONS_PAGE, target);
        client.steps(3);
        client.pass(10.0);
        client.picture("links");
        let studio = Named {
            id: "studio".into(),
            label: "Studio".into(),
        };
        client.app().links.dialog = Some(Dialog::Forget(studio));
        client.picture("links-forget");
        client.app().link_machine(None);
        client.picture("links-new");
        client.type_text("http://studio.example:3773");
        client.press(Key::Tab);
        client.type_text(CODE);
        client.click("Full access");
        client.picture("links-new-filled");

        let mut client = testing::client(KEY, Vec2::new(width, 1300.0), ALL);
        let asks = json!({"hint": "studio", "requestedAccess": "auto"});
        open_thread(&mut client, json!({}), &[link_request(asks)]);
        client.picture("links-card");
        client.click("Choose machine\u{2026}");
        let key = list_asked(&mut client);
        client.answer(&key, Ok(machines));
        client.picture("links-request");
        client.click("Another address\u{2026}");
        client.picture("links-request-address");
    }
}
