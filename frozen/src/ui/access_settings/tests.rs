//! The page and its dialogs, against a server that answers what the tests say.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use eframe::egui::{self, Key, Vec2};

use super::*;
use crate::protocol::UNKNOWN_REQUEST;
use crate::ui::qr_code::tests::{code_of, drawn};
use crate::ui::settings_parts::testing::{Client, Sent};

const CODE: &str = "PAIRCODE7Q2X";
const TOKEN: &str = "session-token-1f3a";
pub(in crate::ui) const ALL: &[&str] = &[
    "orchestration:read",
    "orchestration:operate",
    "terminal:read",
    "terminal:operate",
    "filesystem:read",
    ACCESS_READ,
    ACCESS_WRITE,
    "relay:configure",
];
const SIZE: Vec2 = Vec2::new(1440.0, 1000.0);

/// The time in `minutes`, as the server writes it.
fn at(minutes: i64) -> String {
    let time = chrono::Utc::now() + chrono::TimeDelta::minutes(minutes);
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn link(id: &str, label: Option<&str>) -> Value {
    json!({"id": id, "label": label, "scopes": ["orchestration:read"],
        "permissions": ["orchestration:read", "terminal:read"], "subject": "one-time-token",
        "createdAt": at(-1), "expiresAt": at(5)})
}

fn client(id: &str, label: &str, connected: bool, current: bool) -> Value {
    json!({"sessionId": id, "subject": "one-time-token", "scopes": ["orchestration:read"],
        "permissions": ALL, "method": "bearer-access-token",
        "client": {"label": label, "deviceType": "mobile", "os": "Android",
            "browser": "Pluto", "ipAddress": "192.168.1.20"},
        "issuedAt": at(-3000), "expiresAt": at(40_000),
        "lastConnectedAt": if connected { at(-120) } else { at(-3000) },
        "connected": connected, "current": current})
}

pub(in crate::ui) fn snapshot() -> Value {
    json!({"version": 1, "revision": 1, "type": "snapshot", "payload": {
        "pairingLinks": [link("tablet", Some("Kitchen tablet"))],
        "clientSessions": [client("me", "Workshop desk", true, true),
            client("phone", "Old phone", false, false)]}})
}

/// The page as it opens, with what `permissions` allow, and the lists the server sent.
fn page(permissions: &[&str]) -> Client {
    page_of(SIZE, permissions)
}

fn page_of(size: Vec2, permissions: &[&str]) -> Client {
    let mut client = Client::new("access:", size, Some(permissions));
    client.open(CONNECTIONS_PAGE);
    client.answer(STREAM, Ok(snapshot()));
    client
}

fn subscribed() -> Sent {
    Sent::Stream("subscribeAuthAccess", STREAM.into(), json!({}))
}

/// The server's HTTP side: each request it got, answered once the test says with what.
struct Server {
    requests: Receiver<String>,
    answers: Sender<(&'static str, Value)>,
}

impl Server {
    fn start(client: &mut Client) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        client.app().connect.server = address;
        client.app().connect.token = Zeroizing::new(TOKEN.into());
        let (got, requests) = channel();
        let (answers, told) = channel::<(&str, Value)>();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let read = stream.read(&mut buffer).unwrap_or(0);
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request);
                    let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                        let size = head
                            .lines()
                            .find_map(|l| l.strip_prefix("Content-Length: "));
                        body.len() >= size.unwrap().parse::<usize>().unwrap()
                    });
                    if whole || read == 0 {
                        break;
                    }
                }
                let _ = got.send(String::from_utf8(request).unwrap());
                let Ok((status, body)) = told.recv() else {
                    return;
                };
                let body = body.to_string();
                let size = body.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {size}\r\n\r\n{body}"
                );
            }
        });
        Self { requests, answers }
    }

    /// The path and the body of the next request, which must carry the client's token.
    fn request(&self) -> (String, String) {
        let patience = Duration::from_secs(20);
        let request = self.requests.recv_timeout(patience).expect("a request");
        assert!(request.contains(&format!("Authorization: Bearer {TOKEN}\r\n")));
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        let path = head.split(' ').nth(1).unwrap().to_owned();
        (path, body.to_owned())
    }

    fn answer(&self, client: &mut Client, status: &'static str, body: Value) {
        self.answers.send((status, body)).unwrap();
        client.wait(|app| app.access.job.is_none());
    }

    fn is_quiet(&self) -> bool {
        self.requests
            .recv_timeout(Duration::from_millis(50))
            .is_err()
    }
}

fn created() -> Value {
    json!({"id": "new", "credential": CODE, "label": "Guest laptop", "expiresAt": at(5)})
}

/// A link that this page created.
fn with_a_new_link(client: &mut Client) -> Server {
    let server = Server::start(client);
    client.click("Create link");
    client.type_text("  Guest laptop ");
    client.click("Create link");
    server.request();
    server.answer(client, "200 OK", created());
    server
}

#[test]
fn the_server_is_followed_only_while_the_page_is_open() {
    let mut client = Client::new("access:", SIZE, Some(ALL));
    client.open(0);
    assert_eq!(client.sent(), []);
    client.open(CONNECTIONS_PAGE);
    assert_eq!(client.sent(), [subscribed()]);
    assert!(client.shows("Loading authorized clients\u{2026}"));
    client.answer(STREAM, Ok(snapshot()));
    assert!(client.shows("Workshop desk"));
    client.steps(10);
    assert_eq!(client.sent(), []);

    client.open(0);
    assert_eq!(client.sent(), [Sent::Stop(STREAM.into())]);
    assert!(client.app().access.listing.is_none());
    // One that was on its way.
    client.answer(STREAM, Ok(snapshot()));
    assert!(client.app().access.listing.is_none());
    client.steps(10);
    assert_eq!(client.sent(), []);

    // The settings as a whole close too.
    client.open(CONNECTIONS_PAGE);
    assert_eq!(client.sent(), [subscribed()]);
    client.app().settings_page = None;
    client.steps(2);
    assert_eq!(client.sent(), [Sent::Stop(STREAM.into())]);
}

#[test]
fn the_links_and_the_clients_are_listed_live() {
    let mut client = page(ALL);
    let texts = |client: &Client| -> Vec<String> {
        let texts = client.texts();
        texts.into_iter().map(|(text, _)| text).collect()
    };
    let shown = texts(&client);
    for wanted in [
        "Authorized clients \u{b7} 2 clients \u{b7} 1 pairing link",
        "Kitchen tablet",
        "Workshop desk",
        "This device",
        "Mobile \u{b7} Android \u{b7} Pluto \u{b7} 192.168.1.20 \u{b7} Connected \u{b7}",
        "Create a new link to share from this client.",
        "2 scopes",
        "8 scopes",
    ] {
        assert!(
            shown.iter().any(|text| text == wanted),
            "{wanted}: {shown:?}"
        );
    }
    assert!(client.mentions("Expires in 4m") && client.mentions("Last connected at"));
    // Nothing is drawn for each second that the link loses.
    assert!(client.rest() > Duration::from_secs(10));
    // Not this very client, whose session the server never revokes.
    assert!(client.has_named("Revoke Kitchen tablet") && client.has_named("Revoke Old phone"));
    assert!(!client.has_named("Revoke Workshop desk"));

    client.answer(
        STREAM,
        Ok(json!({"type": "pairingLinkRemoved", "payload": {"id": "tablet"}})),
    );
    client.answer(
        STREAM,
        Ok(json!({"type": "clientUpserted",
            "payload": client_entry_of_an_unknown_kind()})),
    );
    let shown = texts(&client);
    assert!(!shown.iter().any(|text| text == "Kitchen tablet"));
    assert!(
        client.shows("Authorized clients \u{b7} 3 clients"),
        "{shown:?}"
    );
    assert!(
        client.mentions("watch \u{b7} Not connected yet"),
        "{shown:?}"
    );

    client.answer(
        STREAM,
        Ok(json!({"type": "snapshot",
            "payload": {"pairingLinks": [{"label": "no id"}], "clientSessions": []}})),
    );
    assert!(client.shows("No pairing links or client sessions."));
    assert!(client.mentions("cannot read"));
}

fn client_entry_of_an_unknown_kind() -> Value {
    json!({"sessionId": "w", "subject": "Wrist", "client": {"deviceType": "watch"},
        "scopes": ["later:scope"], "lastConnectedAt": null})
}

#[test]
fn a_new_link_sends_what_was_chosen_and_its_code_is_masked() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Create link");
    assert!(client.shows("Create pairing link"));
    assert!(client.mentions("create or revoke access for other devices"));
    // Not held by this connection.
    assert!(!client.shows("Write files"));
    client.type_text("  Guest laptop ");
    client.click("Read only");
    client.click("View terminals");
    client.click("Create link");
    let (path, body) = server.request();
    assert_eq!(path, "/api/auth/pairing-token");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"label": "Guest laptop", "scopes": ["orchestration:read", "filesystem:read"]})
    );
    assert!(client.shows("Creating\u{2026}"), "{:?}", client.texts());
    // It stays until the answer.
    client.harness.key_press(Key::Escape);
    client.steps(2);
    assert!(client.app().access.dialog_open());
    server.answer(&mut client, "200 OK", created());
    assert!(!client.app().access.dialog_open());
    assert!(client.shows("Guest laptop"), "{:?}", client.texts());

    // An address of this machine alone is nothing to another device.
    assert!(client.mentions("Copy the token and pair from another client"));
    assert!(!client.mentions(CODE) && !client.mentions("pair#token"));
    client.click_named("Show the code");
    assert!(client.shows(CODE));
    client.click_named("Hide the code");
    assert!(!client.mentions(CODE));
    assert_eq!(client.click("Copy code").as_deref(), Some(CODE));
    assert!(client.shows("Copied"));

    client.app().connect.server = "http://192.168.1.4:3773".into();
    client.steps(2);
    let masked = "http://192.168.1.4:3773/pair#token=\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
    assert!(client.shows(masked), "{:?}", client.texts());
    let url = format!("http://192.168.1.4:3773/pair#token={CODE}");
    assert_eq!(client.click("Copy link").as_deref(), Some(url.as_str()));
    client.click_named("Show the code");
    assert!(client.shows(&url));
    assert!(!client.toasts().join(" ").contains(CODE));

    // The stream's own entry keeps the code, and its end takes it away.
    client.answer(
        STREAM,
        Ok(json!({"type": "pairingLinkUpserted", "payload": link("new", Some("Guest laptop"))})),
    );
    assert!(client.shows(&url));
    client.answer(
        STREAM,
        Ok(json!({"type": "pairingLinkRemoved", "payload": {"id": "new"}})),
    );
    assert!(client.app().access.codes.is_empty() && !client.mentions(CODE));
}

#[test]
fn a_code_goes_with_the_page() {
    let mut client = page(ALL);
    let server = with_a_new_link(&mut client);
    client.click_named("Show the code");
    assert!(client.shows(CODE));
    client.open(0);
    assert!(client.app().access.codes.is_empty());
    client.open(CONNECTIONS_PAGE);
    client.answer(STREAM, Ok(snapshot()));
    assert!(!client.mentions(CODE));

    // Created as the page closed: the code comes to nobody.
    client.click("Create link");
    client.click("Create link");
    server.request();
    client.open(0);
    server.answer(&mut client, "200 OK", created());
    assert!(client.app().access.codes.is_empty());
    assert!(client.app().access.listing.is_none());
}

#[test]
fn an_answer_from_the_last_server_changes_nothing() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Create link");
    client.click("Create link");
    server.request();
    client.app().forget_server();
    client.app().connect.server = "http://192.168.1.9:3773".into();
    client.steps(2);
    assert!(client.app().access.job.is_none() && !client.app().access.dialog_open());
    server.answers.send(("200 OK", created())).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    client.steps(5);
    assert!(client.app().access.codes.is_empty());
    assert!(!client.mentions("Guest laptop"));

    // A refusal neither.
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click_named("Revoke Old phone");
    server.request();
    client.app().forget_server();
    server.answers.send(("500 Oops", json!({}))).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    client.steps(5);
    assert_eq!(client.toasts(), Vec::<String>::new());
}

#[test]
fn each_revocation_names_what_it_ends() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click_named("Revoke Kitchen tablet");
    assert_eq!(
        server.request(),
        (
            "/api/auth/pairing-links/revoke".into(),
            r#"{"id":"tablet"}"#.into()
        )
    );
    assert!(client.shows("Revoking\u{2026}"));
    // One at a time.
    client.click_named("Revoke Old phone");
    server.answer(&mut client, "200 OK", json!({"revoked": true}));
    assert!(server.is_quiet());

    client.click_named("Revoke Old phone");
    assert_eq!(
        server.request(),
        (
            "/api/auth/clients/revoke".into(),
            r#"{"sessionId":"phone"}"#.into()
        )
    );
    server.answer(&mut client, "200 OK", json!({"revoked": true}));

    // Every device at once is asked about first.
    client.click("Revoke others");
    assert!(client.shows("Revoke all other clients?"));
    client.click("Cancel");
    client.click("Revoke others");
    client.harness.key_press(Key::Escape);
    client.steps(2);
    assert!(!client.app().access.dialog_open());
    assert_eq!(client.app().settings_page, Some(CONNECTIONS_PAGE));
    assert!(server.is_quiet());
    client.click("Revoke others");
    client.click("Revoke others");
    assert_eq!(
        server.request(),
        ("/api/auth/clients/revoke-others".into(), String::new())
    );
    server.answer(&mut client, "200 OK", json!({"revokedCount": 2}));
    assert_eq!(client.toasts(), ["Revoked 2 clients"]);
}

#[test]
fn a_refusal_is_said_where_it_was_asked() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Create link");
    client.type_text("Guest laptop");
    client.harness.key_press(Key::Enter);
    client.steps(3);
    server.request();
    server.answer(
        &mut client,
        "400 Bad Request",
        json!({"_tag": "EnvironmentRequestInvalidError", "reason": "scope_not_granted"}),
    );
    let said = "The environment rejected the request (scope_not_granted).";
    assert!(client.shows(said) && client.shows("Guest laptop"));
    assert!(client.toasts().is_empty());
    client.click("Cancel");

    client.click_named("Revoke Old phone");
    server.request();
    server.answer(&mut client, "500 Oops", json!({}));
    assert_eq!(client.toasts(), ["Could not revoke client access"]);
    assert!(
        client.shows("The server answered 500."),
        "{:?}",
        client.texts()
    );
    assert!(client.shows("Old phone"));
}

#[test]
fn a_link_gives_something_or_is_not_made() {
    let mut client = page(&[ACCESS_READ, ACCESS_WRITE]);
    let server = Server::start(&mut client);
    client.click("Create link");
    client.click("View access");
    client.click("Manage access");
    assert!(client.shows("Select at least one permission."));
    client.click("Create link");
    client.harness.key_press(Key::Enter);
    client.steps(3);
    assert!(server.is_quiet());
}

#[test]
fn what_the_connection_may_not_do_is_not_asked() {
    let mut client = Client::new("access:", SIZE, Some(&["orchestration:read"]));
    client.open(CONNECTIONS_PAGE);
    assert_eq!(client.sent(), []);
    assert!(client.mentions("require the access:write scope"));
    assert!(!client.shows("Create link") && !client.shows("Revoke others"));

    let mut client = Client::new("access:", SIZE, Some(&[ACCESS_WRITE]));
    client.open(CONNECTIONS_PAGE);
    assert_eq!(client.sent(), []);
    assert!(client.mentions("can create access links but cannot view"));
    // The link it creates is there all the same.
    with_a_new_link(&mut client);
    assert!(client.shows("Guest laptop") && client.shows("Copy code"));

    let mut client = page(&[ACCESS_READ]);
    let server = Server::start(&mut client);
    assert!(client.shows("Old phone") && !client.shows("Create link"));
    client.click_named("Revoke Old phone");
    assert!(server.is_quiet());

    // Learnt while the page is open.
    let mut client = Client::new("access:", SIZE, None);
    client.open(CONNECTIONS_PAGE);
    assert_eq!(client.sent(), [subscribed()]);
    client.click("Create link");
    assert!(!client.app().access.dialog_open());
    let session = json!({"authenticated": true, "permissions": [ACCESS_WRITE]});
    client.answer("auth-session", Ok(session));
    assert_eq!(client.sent(), [Sent::Stop(STREAM.into())]);
    client.click("Create link");
    assert!(client.app().access.dialog_open());
}

#[test]
fn a_server_that_cannot_tell_is_asked_once() {
    let mut client = Client::new("access:", SIZE, Some(ALL));
    client.open(CONNECTIONS_PAGE);
    client.sent();
    client.answer(STREAM, Err(UNKNOWN_REQUEST));
    assert!(client.mentions("older than this version of Pluto"));
    assert!(!client.shows(UNKNOWN_REQUEST) && client.toasts().is_empty());
    client.steps(10);
    assert_eq!(client.sent(), []);

    let mut client = Client::new("access:", SIZE, Some(ALL));
    client.open(CONNECTIONS_PAGE);
    client.sent();
    client.answer(STREAM, Err("The disk is full."));
    assert!(client.shows("The disk is full."));
    client.steps(10);
    assert_eq!(client.sent(), []);
    client.click("Try again");
    assert_eq!(client.sent(), [subscribed()]);
}

#[test]
fn a_lost_connection_stops_the_changes_and_not_the_list() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.sent();
    client.lose_connection();
    assert!(client.shows("Old phone") && client.mentions("may have changed since"));
    client.click_named("Revoke Old phone");
    client.click("Create link");
    assert!(server.is_quiet() && !client.app().access.dialog_open());
    client.reconnect();
    // The client opens the streams it had again; the page asks for no second one.
    assert_eq!(client.sent(), []);
    assert!(client.app().access.following);
}

#[test]
fn the_keyboard_stays_in_an_open_dialog() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Revoke others");
    // The answer that ends nothing comes first.
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    let round = ["Revoke others", "Close", "Cancel"];
    assert_eq!(client.tabs(6), [round, round].concat());
    // Towards what stands behind it.
    for key in [
        Key::ArrowUp,
        Key::ArrowLeft,
        Key::ArrowDown,
        Key::ArrowRight,
    ] {
        client.press(key);
        let focused = client.focused().unwrap_or_default();
        assert!(round.contains(&focused.as_str()), "{key:?}: {focused}");
    }
    // Where nothing is: the keyboard comes back.
    client.click("Revoke all other clients?");
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    client.press(Key::Enter);
    assert!(!client.app().access.dialog_open() && server.is_quiet());

    client.click("Create link");
    assert_eq!(client.focused().as_deref(), Some("Client label"));
    let reached = client.tabs(14);
    assert_eq!(reached[..2], ["Read only", "Standard"]);
    assert_eq!(
        reached[10..],
        ["Cancel", "Create link", "Close", "Client label"]
    );
    assert!(client.app().access.dialog_open() && server.is_quiet());

    // In the lowest window, its permissions scroll as the keyboard goes over them.
    let mut client = page_of(Vec2::new(720.0, 480.0), ALL);
    client.click("Create link");
    for _ in 0..2 {
        assert_eq!(client.tabs(14).last().unwrap(), "Client label");
    }
}

#[test]
fn a_dialog_gives_the_keyboard_back_to_the_button_that_opened_it() {
    let mut client = page(ALL);
    let _server = Server::start(&mut client);
    let button = egui_kittest::kittest::Queryable::get_by_label(&client.harness, "Revoke others");
    button.focus();
    client.steps(2);
    client.press(Key::Enter);
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    client.press(Key::Escape);
    assert!(!client.app().access.dialog_open());
    assert_eq!(client.focused().as_deref(), Some("Revoke others"));

    // Another page opens as the button would have it: a screen reader is told of no control that is
    // not there.
    client.press(Key::Enter);
    client.harness.key_press(Key::Escape);
    let on_top = |client: &Client| client.harness.ctx.memory(|m| m.top_modal_layer().is_some());
    client.steps(1);
    while on_top(&client) {
        client.steps(1);
    }
    client.app().settings_page = Some(crate::ui::settings::ARCHIVE_PAGE);
    client.steps(1);
    assert_eq!(client.harness.ctx.memory(|m| m.focused()), None);
}

/// The Enter that answered goes on repeating until it is let go.
#[test]
fn the_enter_that_closed_a_dialog_does_not_open_it_again() {
    let mut client = page(ALL);
    let _server = Server::start(&mut client);
    let button = egui_kittest::kittest::Queryable::get_by_label(&client.harness, "Revoke others");
    button.focus();
    client.steps(2);
    client.press(Key::Enter);
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    for _ in 0..12 {
        client.harness.key_down(Key::Enter);
        client.steps(1);
        assert!(!client.app().access.dialog_open());
    }
    assert_eq!(client.focused().as_deref(), Some("Revoke others"));
    client.harness.key_up(Key::Enter);
    client.steps(1);
    client.press(Key::Enter);
    assert!(client.app().access.dialog_open(), "pressed anew");
}

#[test]
fn a_change_that_cannot_be_made_says_so() {
    let title = "Could not revoke other clients";
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Revoke others");
    client.lose_connection();
    client.click("Revoke others");
    assert!(server.is_quiet());
    assert!(client.toasts().contains(&title.to_owned()));
    assert!(client.shows("Not connected to the server."));

    // The permission went under the question.
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Revoke others");
    let session = json!({"authenticated": true, "permissions": [ACCESS_READ]});
    client.answer("auth-session", Ok(session));
    client.click("Revoke others");
    assert!(server.is_quiet());
    assert_eq!(client.toasts(), [title]);
    assert!(client.mentions("does not have the access:write scope"));

    // The choices of a new link stay, and their button says why it waits.
    let mut client = page(ALL);
    client.click("Create link");
    client.type_text("Guest");
    client.lose_connection();
    assert!(client.shows("Not connected to the server.") && client.shows("Guest"));
    client.press(Key::Enter);
    assert!(client.app().access.dialog_open());

    // One change at a time.
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Revoke others");
    client.app().change_access(Call::RevokeLink {
        id: "tablet".into(),
    });
    client.click("Revoke others");
    assert_eq!(client.toasts(), [title]);
    assert!(client.shows("Another change is on its way."));
    assert_eq!(server.request().0, "/api/auth/pairing-links/revoke");
    server.answer(&mut client, "200 OK", json!({"revoked": true}));
    assert!(server.is_quiet());
}

#[test]
fn what_was_already_gone_is_not_a_success() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click_named("Revoke Kitchen tablet");
    server.request();
    server.answer(&mut client, "200 OK", json!({"revoked": false}));
    assert_eq!(client.toasts(), ["Link already used or gone"]);
    assert!(client.mentions("A device may have paired with it"));

    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click_named("Revoke Old phone");
    server.request();
    server.answer(&mut client, "200 OK", json!({"revoked": false}));
    assert_eq!(client.toasts(), ["Client already gone"]);
}

#[test]
fn a_change_without_an_answer_may_have_been_made() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click_named("Revoke Old phone");
    server.request();
    // An answer that says nothing.
    server.answer(&mut client, "200 OK", json!("odd"));
    assert_eq!(client.toasts(), ["The client may have been revoked"]);

    client.click("Create link");
    client.click("Create link");
    server.request();
    server.answer(&mut client, "200 OK", json!({"id": "new"}));
    assert!(client.app().access.dialog_open());
    assert!(client.mentions("The pairing link may have been created."));
}

#[test]
fn a_link_created_before_the_list_keeps_its_code() {
    for failed in [false, true] {
        let mut client = Client::new("access:", SIZE, Some(ALL));
        client.open(CONNECTIONS_PAGE);
        if failed {
            client.answer(STREAM, Err("The disk is full."));
        }
        with_a_new_link(&mut client);
        // Nobody said how many there are.
        assert!(client.shows("Authorized clients"), "{:?}", client.texts());
        assert_eq!(client.shows("The disk is full."), failed);
        assert_eq!(client.shows("Loading authorized clients\u{2026}"), !failed);
        assert!(!client.mentions("No pairing links"));
        client.click("Revoke others");
        assert!(client.app().access.dialog_open());
        client.click("Cancel");
        if failed {
            // The next list is newer than the link: without it, it has ended.
            client.click("Try again");
            assert!(client.shows("Guest laptop"));
            client.answer(STREAM, Ok(snapshot()));
            assert!(client.app().access.codes.is_empty());
            continue;
        }

        // This list may have been read before the link was made.
        client.answer(STREAM, Ok(snapshot()));
        assert!(client.shows("Authorized clients \u{b7} 2 clients \u{b7} 2 pairing links"));
        assert!(client.shows("Guest laptop") && client.shows("Copy code"));
        let named = link("new", Some("Guest laptop"));
        client.answer(
            STREAM,
            Ok(json!({"type": "pairingLinkUpserted", "payload": named})),
        );
        assert!(client.shows("Copy code"));
        // From here on the server knows it, so a list without it says that it ended.
        client.answer(STREAM, Ok(snapshot()));
        assert!(client.app().access.codes.is_empty() && !client.shows("Guest laptop"));
    }

    // Nor does a list read before it, over the same connection, outlive that connection.
    let mut client = page(ALL);
    with_a_new_link(&mut client);
    client.lose_connection();
    assert!(client.shows("Copy code"));
    client.reconnect();
    client.answer(STREAM, Ok(snapshot()));
    assert!(client.app().access.codes.is_empty());
}

#[test]
fn a_code_leaves_the_memory_when_its_link_expires() {
    // Before the list came, as after.
    let mut client = Client::new("access:", SIZE, Some(ALL));
    client.open(CONNECTIONS_PAGE);
    let server = Server::start(&mut client);
    client.click("Create link");
    client.click("Create link");
    server.request();
    let end = chrono::Utc::now() + chrono::TimeDelta::milliseconds(700);
    let mut body = created();
    body["expiresAt"] = json!(end.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    server.answer(&mut client, "200 OK", body);
    assert!(client.shows("Guest laptop") && client.app().access.codes.len() == 1);
    // The page wakes for it.
    assert!(client.frame(0.0) < Duration::from_secs(1));
    std::thread::sleep(Duration::from_millis(750));
    client.steps(1);
    assert!(client.app().access.codes.is_empty() && !client.shows("Guest laptop"));
    assert!(!client.mentions("No pairing links"));
}

const LAN: &str = "http://192.168.1.4:3773";
const SCANNED: &str = "Pairing link. Scan to open on another device";

/// The page with a new link, which other devices can use, and its server.
fn with_a_link_to_scan(size: Vec2) -> (Client, Server) {
    let mut client = page_of(size, ALL);
    let server = with_a_new_link(&mut client);
    client.app().connect.server = LAN.into();
    client.steps(2);
    (client, server)
}

/// What the codes on screen say, as `code_of` writes it.
fn codes(client: &Client) -> Vec<String> {
    drawn(&client.harness.ctx, &client.harness.output().shapes)
}

/// The fake code's link on `address`, as its QR code.
fn scanned(address: &str) -> [String; 1] {
    [code_of(&format!("{address}/pair#token={CODE}"))]
}

#[test]
fn a_link_is_a_qr_code_only_once_asked() {
    let (mut client, _server) = with_a_link_to_scan(SIZE);
    assert!(client.shows("Show QR code") && codes(&client).is_empty());
    assert!(!client.has_named(SCANNED));
    client.click("Show QR code");
    assert_eq!(codes(&client), scanned(LAN));
    assert!(client.has_named(SCANNED));
    // Under it, where it leads and until when.
    let texts = client.texts();
    let place = |wanted: &str| texts.iter().find(|(text, _)| text == wanted).unwrap().1;
    let code = client.named(SCANNED).rect();
    let (address, expiry) = (
        place(LAN),
        place("Expires in 4m. Scan it with Pluto on your phone."),
    );
    assert!(code.bottom() < address.top() && address.bottom() <= expiry.top());
    // The code in letters stays masked, and nothing else says it.
    assert!(!client.mentions(CODE) && client.toasts().is_empty());
    // Nothing is drawn again for it at rest.
    assert!(client.rest() > Duration::from_secs(10));

    client.click("Hide QR code");
    assert!(codes(&client).is_empty() && client.shows("Show QR code"));
    // The masks of the two are apart.
    client.click_named("Show the code");
    assert!(client.mentions(CODE) && codes(&client).is_empty());
}

#[test]
fn a_qr_code_is_asked_for_by_keyboard() {
    let (mut client, _server) = with_a_link_to_scan(SIZE);
    let reached = client.tabs(8);
    let expected = [
        "Show the code",
        "Copy link",
        "Copy code only",
        "Show QR code",
    ];
    assert_eq!(reached[4..], expected);
    client.press(Key::Enter);
    assert_eq!(codes(&client), scanned(LAN));
    assert_eq!(client.focused().as_deref(), Some("Hide QR code"));
    client.press(Key::Space);
    assert!(codes(&client).is_empty());
}

#[test]
fn a_qr_code_goes_with_its_link_and_its_page() {
    let ended = |payload: Value, kind: &str| json!({"type": kind, "payload": payload});
    let used = ended(json!({"id": "new"}), "pairingLinkRemoved");
    // Read again whole, once the server had listed it.
    let named = ended(link("new", Some("Guest laptop")), "pairingLinkUpserted");
    for events in [vec![used], vec![named, snapshot()]] {
        let (mut client, _server) = with_a_link_to_scan(SIZE);
        client.click("Show QR code");
        for event in events {
            assert_eq!(codes(&client), scanned(LAN));
            client.answer(STREAM, Ok(event));
        }
        assert!(codes(&client).is_empty() && !client.shows("Guest laptop"));
    }

    type Leave = fn(&mut Client);
    let leaves: [Leave; 3] = [
        |client| client.open(0),
        |client| client.app().settings_page = None,
        |client| {
            client.app().forget_server();
            client.app().connect.server = LAN.into();
        },
    ];
    for leave in leaves {
        let (mut client, _server) = with_a_link_to_scan(SIZE);
        client.click("Show QR code");
        assert_eq!(codes(&client), scanned(LAN));
        leave(&mut client);
        client.steps(1);
        assert!(codes(&client).is_empty());
        client.open(CONNECTIONS_PAGE);
        client.answer(STREAM, Ok(snapshot()));
        assert!(codes(&client).is_empty() && !client.shows("Hide QR code"));
    }
}

#[test]
fn a_qr_code_goes_when_its_link_expires() {
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Create link");
    client.click("Create link");
    server.request();
    let end = chrono::Utc::now() + chrono::TimeDelta::milliseconds(1_500);
    let mut body = created();
    body["expiresAt"] = json!(end.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    server.answer(&mut client, "200 OK", body);
    client.app().connect.server = LAN.into();
    client.steps(2);
    client.click("Show QR code");
    assert_eq!(codes(&client), scanned(LAN));
    assert!(client.mentions("Expires in a moment. Scan it"));
    // The page wakes for it.
    assert!(client.frame(0.0) < Duration::from_secs(2));
    std::thread::sleep((end - chrono::Utc::now()).to_std().unwrap_or_default());
    client.steps(1);
    assert!(codes(&client).is_empty() && client.app().access.codes.is_empty());
}

#[test]
fn a_link_too_long_for_a_phone_is_said_and_not_drawn() {
    let (mut client, _server) = with_a_link_to_scan(SIZE);
    let host = |length: usize| format!("https://{}.example.org", "a".repeat(length));
    for (length, short) in [(60, true), (80, false)] {
        client.app().connect.server = host(length);
        client.steps(2);
        client.click("Show QR code");
        let said = "This link is too long for a QR code that a phone can read. Copy the link \
                    instead.";
        assert_eq!(client.shows(said), !short, "{length}");
        let expected = if short {
            scanned(&host(length)).to_vec()
        } else {
            Vec::new()
        };
        assert_eq!(codes(&client), expected);
        client.click("Hide QR code");
        assert!(!client.shows(said));
    }
}

/// A phone that sees two would read either.
#[test]
fn one_qr_code_shows_at_a_time() {
    let mut client = page(ALL);
    let server = with_a_new_link(&mut client);
    client.click("Create link");
    client.click("Create link");
    server.request();
    let mut other = created();
    other["id"] = json!("other");
    other["credential"] = json!("OTHERCODE234");
    server.answer(&mut client, "200 OK", other);
    client.app().connect.server = LAN.into();
    client.steps(2);
    client.click("Show QR code");
    let first = codes(&client);
    client.click("Show QR code");
    let second = codes(&client);
    assert!(first.len() == 1 && second.len() == 1 && first != second);
    client.click("Hide QR code");
    assert!(codes(&client).is_empty());
}

/// The client that runs on the server's own machine shares an address that a phone reaches.
#[test]
fn a_link_leads_where_another_device_finds_the_server() {
    let lan = json!({"kind": "lan", "httpBaseUrl": "http://192.168.1.4:3773/"});
    let tailnet = json!({"kind": "tailnet", "httpBaseUrl": "http://100.100.1.2:3773/"});
    let later = json!({"kind": "later", "httpBaseUrl": "https://box.example.org/"});
    let here = json!({"kind": "lan", "httpBaseUrl": "http://127.0.0.1:3773/"});
    // Plain http over a public network, and what is no address.
    let refused = json!({"kind": "lan", "httpBaseUrl": "http://8.8.8.8:3773/"});
    let odd = json!({"kind": "lan", "httpBaseUrl": 7});
    for (listed, address) in [
        (json!([tailnet, lan]), Some(LAN)),
        (json!([here, tailnet]), Some("http://100.100.1.2:3773")),
        (
            json!([refused, odd, 7, later]),
            Some("https://box.example.org"),
        ),
        (json!([here, refused, odd]), None),
        (json!([]), None),
        // An older server says nothing of it.
        (Value::Null, None),
    ] {
        let mut client = page(ALL);
        let _server = with_a_new_link(&mut client);
        client.app().state.config["directEndpoints"] = listed.clone();
        client.steps(2);
        assert_eq!(client.shows("Show QR code"), address.is_some(), "{listed}");
        assert_eq!(client.shows("Copy code"), address.is_none(), "{listed}");
        let Some(address) = address else {
            continue;
        };
        client.click("Show QR code");
        assert_eq!(codes(&client), scanned(address));
        assert!(client.shows(address));
        let link = format!("{address}/pair#token={CODE}");
        assert_eq!(client.click("Copy link").as_deref(), Some(link.as_str()));
    }

    // The address in use comes first, whatever the server lists.
    let (mut client, _server) = with_a_link_to_scan(SIZE);
    client.app().state.config["directEndpoints"] = json!([tailnet]);
    client.steps(2);
    client.click("Show QR code");
    assert_eq!(codes(&client), scanned(LAN));
}

/// A phone would look for the server in vain at the address that the code still says.
#[test]
fn a_qr_code_goes_when_the_server_is_elsewhere() {
    let lan = |address: &str| json!([{"kind": "lan", "httpBaseUrl": address}]);
    let mut client = page(ALL);
    let _server = with_a_new_link(&mut client);
    client.app().state.config["directEndpoints"] = lan("http://192.168.1.4:3773/");
    client.steps(2);
    client.click("Show QR code");
    // Said again, and written another way.
    for same in ["http://192.168.1.4:3773/", "http://192.168.1.4:3773"] {
        client.app().state.config["directEndpoints"] = lan(same);
        client.steps(1);
        assert_eq!(codes(&client), scanned(LAN));
    }

    client.app().state.config["directEndpoints"] = lan("http://10.0.0.7:3773/");
    client.steps(1);
    assert!(codes(&client).is_empty() && !client.shows(LAN));
    client.click("Show QR code");
    assert_eq!(codes(&client), scanned("http://10.0.0.7:3773"));

    client.app().state.config["directEndpoints"] = json!([]);
    client.steps(1);
    assert!(codes(&client).is_empty() && !client.shows("Hide QR code"));
}

/// Scrolled into view as it appears, and left where the user scrolls it.
#[test]
fn a_qr_code_is_whole_in_every_window() {
    let sized = |size: Vec2| {
        let (mut client, server) = with_a_link_to_scan(size);
        client.click("Show QR code");
        (client, server)
    };
    for size in [Vec2::new(720.0, 480.0), Vec2::new(1440.0, 900.0)] {
        let (client, _server) = sized(size);
        // `drawn` refuses one that is cut.
        assert_eq!(codes(&client), scanned(LAN), "{size:?}");
        let side = client.named(SCANNED).rect().width();
        assert!(side >= 280.0, "{side} at {size:?}");
    }

    let (mut client, _server) = sized(Vec2::new(720.0, 480.0));
    let place = client.named(SCANNED).rect();
    client.click_at(place.center());
    client.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 120.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    client.steps(60);
    let moved = client.named(SCANNED).rect().top() - place.top();
    assert!(moved > 60.0, "{moved}");
}

#[test]
fn a_late_answer_leaves_a_newer_dialog_alone() {
    for (status, body) in [("200 OK", created()), ("500 Oops", json!({}))] {
        let mut client = page(ALL);
        let server = Server::start(&mut client);
        client.click("Create link");
        client.click("Create link");
        server.request();
        client.open(0);
        client.open(CONNECTIONS_PAGE);
        client.answer(STREAM, Ok(snapshot()));
        client.click("Create link");
        client.type_text("Second");
        // The one on its way is another's.
        assert!(!client.shows("Creating\u{2026}"));
        assert!(client.shows("Another change is on its way."));
        server.answer(&mut client, status, body);
        assert!(client.app().access.dialog_open() && client.shows("Second"));
        assert_eq!(
            client.mentions("The server answered 500."),
            status != "200 OK"
        );
        let said: &[&str] = match status {
            "200 OK" => &[],
            _ => &["Could not create pairing URL"],
        };
        assert_eq!(client.toasts(), said);
    }

    // Created for a page that is gone, with a code that nobody will see.
    let mut client = page(ALL);
    let server = Server::start(&mut client);
    client.click("Create link");
    client.click("Create link");
    server.request();
    client.open(0);
    server.answer(&mut client, "200 OK", created());
    assert_eq!(client.toasts(), ["Pairing link created"]);
}

#[test]
fn the_searches_lead_to_the_lists() {
    for (words, title, target) in [
        ("administrative", "Authorized clients", "authorized-clients"),
        ("saved t3 connect", "Environments", "remote-environments"),
    ] {
        let mut client = page(ALL);
        client.app().settings_search = words.into();
        client.steps(2);
        assert!(!client.shows("This machine"));
        client.click(title);
        let reached = client.app().settings_target.as_ref();
        assert!(
            reached.is_some_and(|reached| reached.pulse_from.is_some()),
            "{target}"
        );
    }
}

/// For whoever wants to look at them. The window is never narrower than 720 points; the widths
/// under it are those of a compositor that does not ask.
#[test]
fn the_page_and_its_dialogs_are_drawn_at_every_width() {
    for width in [360.0, 616.0, 720.0, 1440.0] {
        let mut client = page_of(Vec2::new(width, 1100.0), ALL);
        client.picture("access");
        if width < 600.0 {
            // The buttons are out of so narrow a window: the code is there once it narrows.
            let (mut client, _server) = with_a_link_to_scan(Vec2::new(720.0, 1100.0));
            client.click("Show QR code");
            client.harness.set_size(Vec2::new(width, 1100.0));
            client.picture("access-qr-code");
            continue;
        }
        let _server = with_a_new_link(&mut client);
        client.app().connect.server = "https://code.example.org".into();
        client.steps(2);
        client.picture("access-link");
        client.click_named("Show the code");
        client.picture("access-link-shown");
        client.click_named("Hide the code");
        client.click("Show QR code");
        client.picture("access-qr-code");
        client.app().connect.server = format!("https://{}.example.org", "a".repeat(80));
        client.steps(2);
        client.click("Show QR code");
        client.picture("access-qr-code-too-long");
        client.click("Create link");
        client.picture("access-create");
        client.click("Cancel");
        client.click("Revoke others");
        client.picture("access-revoke-others");
    }
}
