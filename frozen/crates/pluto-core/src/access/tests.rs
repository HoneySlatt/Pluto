use std::io::{Read, Write};
use std::net::TcpListener;

use serde_json::json;

use super::*;

const TOKEN: &str = "session-token-1f3a";
const CODE: &str = "PAIR&CODE=7Q";

fn at(iso: &str) -> DateTime<Utc> {
    parse_time(iso).unwrap()
}

fn link(id: &str, created: &str, expires: &str) -> Value {
    json!({"id": id, "scopes": ["orchestration:read"], "subject": "one-time-token",
        "createdAt": created, "expiresAt": expires})
}

fn client(id: &str, issued: &str, connected: bool, current: bool) -> Value {
    json!({"sessionId": id, "subject": id, "scopes": [], "method": "bearer-access-token",
        "client": {"deviceType": "unknown"}, "issuedAt": issued, "expiresAt": issued,
        "lastConnectedAt": null, "connected": connected, "current": current})
}

fn snapshot(links: Value, clients: Value) -> Listing {
    let mut listing = Listing::default();
    listing.apply(&json!({"type": "snapshot", "payload":
        {"pairingLinks": links, "clientSessions": clients}}));
    listing
}

/// Answers one request with `response`, and returns the server's address and what it received.
fn answering(response: String) -> (String, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let received = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let read = stream.read(&mut buffer).unwrap();
            request.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&request);
            let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                let size = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "));
                body.len() >= size.unwrap().parse().unwrap()
            });
            if whole || read == 0 {
                break;
            }
        }
        stream.write_all(response.as_bytes()).unwrap();
        String::from_utf8(request).unwrap()
    });
    (address, received)
}

fn http(status: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\n\r\n{body}")
}

/// The answer to `call`, and the request's first line and body.
fn ask(call: &Call, response: String) -> (Result<Answer, Failure>, String, String) {
    let (server, received) = answering(response);
    let answer = send(&server, TOKEN, call);
    let request = received.join().unwrap();
    assert!(request.contains(&format!("\r\nAuthorization: Bearer {TOKEN}\r\n")));
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    let line = head.lines().next().unwrap().to_owned();
    (answer, line, body.to_owned())
}

#[test]
fn a_session_holds_what_the_server_says() {
    let modern = Grants::of(&json!({"authenticated": true,
        "scopes": ["orchestration:operate"], "permissions": [ACCESS_READ, "later:scope"]}));
    assert!(modern.allow(ACCESS_READ) && modern.allow("later:scope"));
    // The finer permissions rule once they are there, even empty.
    assert!(!modern.allow(ENVIRONMENT_MAINTAIN));
    let none = Grants::of(&json!({"authenticated": true, "scopes": [ACCESS_READ],
        "permissions": []}));
    assert!(!none.allow(ACCESS_READ));

    let old = Grants::of(&json!({"authenticated": true, "auth": {},
        "scopes": ["orchestration:read", TERMINAL_OPERATE]}));
    assert!(old.allow(DIAGNOSTICS_READ) && old.allow(TERMINAL_READ));
    assert!(!old.allow(ENVIRONMENT_MAINTAIN) && !old.allow(ACCESS_WRITE));
    let split = Grants::of(
        &json!({"authenticated": true, "scopes": ["orchestration:read"],
        "auth": {"serverUpdateScope": "environment:maintain"}}),
    );
    assert!(!split.allow(DIAGNOSTICS_READ));

    for nobody in [
        json!({"authenticated": false, "permissions": [ACCESS_READ]}),
        json!({"permissions": [ACCESS_READ]}),
        json!(null),
    ] {
        assert!(!Grants::of(&nobody).allow(ACCESS_READ));
    }
}

#[test]
fn a_link_gives_no_more_than_this_connection_holds() {
    let all: Vec<_> = SCOPES.iter().map(|option| option.scope).collect();
    let grants = Grants::of(&json!({"authenticated": true, "permissions": all}));
    let mut choice = Choice::new(&grants);
    assert_eq!(choice.scopes().len(), 16);
    assert!(!choice.holds(RELAY_CONFIGURE));
    choice.read_only();
    let mut chosen = choice.scopes();
    chosen.sort();
    let mut wanted = READ_ONLY.map(str::to_owned);
    wanted.sort();
    assert_eq!(chosen, wanted);

    // A terminal cannot be used without being seen.
    choice.toggle(TERMINAL_READ);
    assert!(!choice.holds(TERMINAL_READ));
    choice.toggle(TERMINAL_OPERATE);
    assert!(choice.holds(TERMINAL_READ) && choice.holds(TERMINAL_OPERATE));
    choice.toggle(TERMINAL_READ);
    assert!(!choice.holds(TERMINAL_READ) && !choice.holds(TERMINAL_OPERATE));

    let few = Grants::of(&json!({"authenticated": true,
        "permissions": [ACCESS_WRITE, TERMINAL_OPERATE, "later:scope"]}));
    let mut choice = Choice::new(&few);
    assert_eq!(choice.scopes(), [TERMINAL_OPERATE, ACCESS_WRITE]);
    choice.toggle(TERMINAL_OPERATE);
    choice.toggle(TERMINAL_OPERATE);
    choice.toggle("filesystem:write");
    assert_eq!(choice.scopes(), [TERMINAL_OPERATE, ACCESS_WRITE]);
}

/// T3 offers what an older server names, not what it stands for: that server knows no other name.
#[test]
fn an_older_server_is_offered_its_own_permissions() {
    let session = json!({"authenticated": true, "auth": {},
        "scopes": ["orchestration:read", "orchestration:operate", "access:write", "later:scope"]});
    let choice = Choice::new(&Grants::of(&session));
    let offered: Vec<_> = choice
        .options()
        .iter()
        .map(|(option, _)| option.scope)
        .collect();
    assert_eq!(
        offered,
        [
            "orchestration:read",
            "orchestration:operate",
            "access:write"
        ]
    );
    assert_eq!(choice.scopes(), offered);
}

#[test]
fn the_stream_keeps_the_lists() {
    let now = at("2026-12-24T10:00:00Z");
    let later = "2026-12-24T11:00:00Z";
    let mut listing = snapshot(
        json!([
            link("old", "2026-12-24T09:00:00Z", later),
            link("new", "2026-12-24T09:30:00Z", later),
            link("gone", "2026-12-24T09:40:00Z", "2026-12-24T10:00:00Z"),
        ]),
        json!([
            client("away", "2026-12-24T09:00:00Z", false, false),
            client("live", "2026-12-20T09:00:00Z", true, false),
            client("me", "2026-12-01T09:00:00Z", true, true),
        ]),
    );
    let links = |listing: &Listing| -> Vec<String> {
        listing.links(now).map(|link| link.id.clone()).collect()
    };
    let clients = |listing: &Listing| -> Vec<String> {
        let clients = listing.clients().iter();
        clients.map(|client| client.id.clone()).collect()
    };
    assert_eq!(links(&listing), ["new", "old"]);
    assert_eq!(clients(&listing), ["me", "live", "away"]);
    assert_eq!(listing.summary(now), "3 clients \u{b7} 2 pairing links");

    listing.apply(&json!({"type": "pairingLinkRemoved", "payload": {"id": "old"}}));
    listing.apply(&json!({"type": "clientRemoved", "payload": {"sessionId": "live"}}));
    listing.apply(&json!({"type": "clientUpserted",
        "payload": client("away", "2026-12-24T09:00:00Z", true, false)}));
    listing.apply(&json!({"type": "pairingLinkUpserted",
        "payload": link("new", "2026-12-24T09:30:00Z", later)}));
    listing.apply(&json!({"type": "clientRenamed", "payload": {"sessionId": "me"}}));
    listing.apply(&json!(null));
    assert_eq!(links(&listing), ["new"]);
    assert_eq!(clients(&listing), ["me", "away"]);
    assert!(listing.clients()[1].connected && !listing.unread);

    // A connection that comes back begins with the whole again.
    listing.apply(&json!({"type": "snapshot", "payload": {}}));
    let empty = Listing {
        listed: true,
        ..Listing::default()
    };
    assert_eq!(listing, empty);
    assert_eq!(listing.summary(now), "0 clients");
}

#[test]
fn what_is_unknown_is_said_and_malformed_entries_are_counted_out() {
    let now = at("2026-12-24T10:00:00Z");
    let listing = snapshot(
        json!([
            {"id": "a", "scopes": ["orchestration:read"],
                "permissions": ["orchestration:read", "later:scope"], "expiresAt": "soon"},
            {"label": "no id"},
            7,
            {"id": "phone", "connectDeviceRequest": {"verificationCode": "12"},
                "expiresAt": "2026-12-24T11:00:00Z"},
        ]),
        json!([
            {"sessionId": "watch", "client": {"deviceType": "watch", "os": "wearOS",
                "browser": " ", "ipAddress": "192.168.1.4"}, "lastConnectedAt": 5},
            {"sessionId": "bare"},
            {"sessionId": null},
        ]),
    );
    assert!(listing.unread);
    assert!(snapshot(json!([7]), json!([])).unread);
    assert!(snapshot(json!([]), json!([7])).unread);
    let links: Vec<_> = listing.links(now).collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].scopes, ["orchestration:read", "later:scope"]);
    assert_eq!(links[0].expiry(now), ("Expiry unknown".into(), None));
    assert_eq!(listing.waiting_devices(now), 1);
    let [watch, bare] = listing.clients() else {
        panic!("{:?}", listing.clients())
    };
    assert_eq!(watch.name, "wearOS");
    assert_eq!(watch.device, ["watch", "wearOS", "192.168.1.4"]);
    assert_eq!(watch.last_connected_at, None);
    assert_eq!(bare.name, "Unnamed client");
    assert!(!bare.is_live());

    let not_lists = snapshot(json!("none"), json!({"a": 1}));
    let empty = Listing {
        listed: true,
        ..Listing::default()
    };
    assert_eq!(not_lists, empty);
}

#[test]
fn a_client_is_named_by_its_label_then_its_system_then_its_subject() {
    let mut entry = client("s", "", false, false);
    entry["client"] = json!({"label": "Phone", "os": "Android", "browser": "Pluto",
        "deviceType": "mobile"});
    let named = Client::read(&entry).unwrap();
    assert_eq!(
        (named.name.as_str(), named.device.join("/")),
        ("Phone", "Mobile/Android/Pluto".into())
    );
    entry["client"]["label"] = json!(null);
    assert_eq!(Client::read(&entry).unwrap().name, "Android \u{b7} Pluto");
    entry["client"] = json!({"deviceType": "unknown"});
    let bare = Client::read(&entry).unwrap();
    assert_eq!((bare.name.as_str(), bare.device.len()), ("s", 0));
}

#[test]
fn an_expiry_says_how_long_it_stays_true() {
    let link = Link::read(&link("a", "", "2026-12-24T10:00:00Z")).unwrap();
    for (now, label, next) in [
        ("2026-12-22T08:57:30Z", "Expires in 2d 1h 2m", 30_001),
        ("2026-12-24T09:54:59.500Z", "Expires in 5m", 501),
        ("2026-12-24T09:59:00Z", "Expires in 1m", 1),
        ("2026-12-24T09:59:00.250Z", "Expires in 59s", 751),
        ("2026-12-24T09:59:57Z", "Expires in a moment", 3000),
    ] {
        let next = Duration::from_millis(next);
        assert_eq!(link.expiry(at(now)), (label.into(), Some(next)), "{now}");
        assert!(!link.is_expired(at(now)));
        // What it says is no longer true then.
        let after = at(now) + next;
        assert!(link.is_expired(after) || link.expiry(after).0 != label);
    }
    assert!(link.is_expired(at("2026-12-24T10:00:00Z")));
}

#[test]
fn a_link_is_an_address_only_for_another_device() {
    let url = |server| pairing_url(server, CODE).map(|url| url.to_string());
    assert_eq!(
        url("https://code.example.org").as_deref(),
        Some("https://code.example.org/pair#token=PAIR%26CODE%3D7Q")
    );
    assert_eq!(
        url(" ws://192.168.1.4:3773/ws ").as_deref(),
        Some("http://192.168.1.4:3773/pair#token=PAIR%26CODE%3D7Q")
    );
    for here in [
        "http://localhost:3773",
        "http://127.0.0.1:3773",
        "http://[::1]:3773",
        "https://pluto.localhost",
        "https://0.0.0.0",
        "not an address",
        "http://code.example.org",
    ] {
        assert_eq!(url(here), None, "{here}");
    }
}

#[test]
fn each_change_sends_exactly_what_the_server_reads() {
    let (answer, line, body) = ask(
        &Call::CreateLink {
            label: "  Living room  ".into(),
            scopes: vec!["orchestration:read".into(), TERMINAL_READ.into()],
        },
        http(
            "200 OK",
            &json!({"id": "link-1", "credential": CODE, "label": "Living room",
                "expiresAt": "2026-12-24T10:05:00.000Z"})
            .to_string(),
        ),
    );
    assert_eq!(line, "POST /api/auth/pairing-token HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"label": "Living room", "scopes": ["orchestration:read", "terminal:read"]})
    );
    let answer = answer.unwrap();
    assert!(!format!("{answer:?}").contains(CODE));
    let Answer::Created(created) = answer else {
        panic!()
    };
    assert_eq!(created.code.as_str(), CODE);
    let link = &created.link;
    assert_eq!(
        (link.id.as_str(), link.label.as_deref()),
        ("link-1", Some("Living room"))
    );
    assert_eq!(link.scopes, ["orchestration:read", "terminal:read"]);
    // The list has it at once, and the stream's own entry then takes its place.
    let mut listing = Listing::default();
    listing.add(link.clone());
    assert!(listing.has("link-1", at("2026-12-24T10:00:00Z")));
    listing.apply(&json!({"type": "pairingLinkUpserted",
        "payload": super::tests::link("link-1", "2026-12-24T10:00:00Z", "")}));
    assert_eq!(listing.links.len(), 1);
    assert_eq!(listing.links[0].created_at, "2026-12-24T10:00:00Z");

    let unnamed = Call::CreateLink {
        label: " ".into(),
        scopes: vec![],
    };
    let (.., body) = ask(&unnamed, http("200 OK", "{}"));
    assert_eq!(body, r#"{"scopes":[]}"#);

    let done = || http("200 OK", r#"{"revoked":true}"#);
    let (answer, line, body) = ask(&Call::RevokeLink { id: "l".into() }, done());
    assert!(matches!(answer, Ok(Answer::Revoked)));
    assert_eq!(line, "POST /api/auth/pairing-links/revoke HTTP/1.1");
    assert_eq!(body, r#"{"id":"l"}"#);
    for (said, answered) in [
        (r#"{"revoked":false}"#, "Ok(Gone)"),
        (r#"{"revoked":"yes"}"#, "Err(Unsaid("),
        ("{}", "Err(Unsaid("),
    ] {
        for call in [
            Call::RevokeLink { id: "l".into() },
            Call::RevokeClient { id: "c".into() },
        ] {
            let (answer, ..) = ask(&call, http("200 OK", said));
            assert!(format!("{answer:?}").starts_with(answered), "{answer:?}");
        }
    }
    let (answer, line, body) = ask(&Call::RevokeClient { id: "c".into() }, done());
    assert!(matches!(answer, Ok(Answer::Revoked)));
    assert_eq!(line, "POST /api/auth/clients/revoke HTTP/1.1");
    assert_eq!(body, r#"{"sessionId":"c"}"#);
    let (answer, line, body) = ask(
        &Call::RevokeOthers,
        "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n9\r\n{\"revoked\r\n9;x=1\r\nCount\":3}\r\n0\r\n\r\n".into(),
    );
    assert!(matches!(answer, Ok(Answer::RevokedOthers(3))), "{answer:?}");
    assert_eq!(line, "POST /api/auth/clients/revoke-others HTTP/1.1");
    assert_eq!(body, "");
}

#[test]
fn a_refusal_is_said_in_words() {
    let call = Call::RevokeClient { id: "c".into() };
    for (status, body, said) in [
        (
            "403 Forbidden",
            json!({"_tag": "EnvironmentOperationForbiddenError",
                "reason": "current_session_revoke_not_allowed"}),
            "The environment refused this operation (current_session_revoke_not_allowed).",
        ),
        (
            "403 Forbidden",
            json!({"_tag": "EnvironmentScopeRequiredError", "requiredScope": "relay:write",
                "requiredPermission": "access:write"}),
            "This request needs the access:write scope, which this client does not have.",
        ),
        (
            "401 Unauthorized",
            json!({"_tag": "EnvironmentAuthInvalidError", "reason": "invalid_credential",
                "credentialFailureReason": "session_revoked"}),
            "The environment rejected this client's credentials (session_revoked).",
        ),
        (
            "400 Bad Request",
            json!({"_tag": "EnvironmentRequestInvalidError", "reason": "scope_not_granted"}),
            "The environment rejected the request (scope_not_granted).",
        ),
        (
            "500 Internal Server Error",
            json!({"_tag": "EnvironmentInternalError", "reason": "client_session_revoke_failed"}),
            "The environment failed to answer this request (client_session_revoke_failed).",
        ),
        (
            "500 Internal Server Error",
            json!({"_tag": "EnvironmentInternalError", "reason": "x", "detail": "Disk full."}),
            "Disk full.",
        ),
        (
            "409 Conflict",
            json!({"_tag": "LaterError", "message": "Not now."}),
            "Not now.",
        ),
        (
            "404 Not Found",
            json!("?"),
            crate::protocol::UNKNOWN_REQUEST,
        ),
        ("302 Found", json!(null), "The server answered 302."),
    ] {
        let (answer, ..) = ask(&call, http(status, &body.to_string()));
        assert_eq!(answer.unwrap_err(), Failure::Refused(said.into()));
    }
}

#[test]
fn an_answer_that_is_cut_or_not_one_fails() {
    let create = Call::CreateLink {
        label: String::new(),
        scopes: vec![],
    };
    // Whole, this one makes a link; each of the others would, read as far as it goes.
    let made = r#"{"id":"a","credential":"PAIRCODE7Q2X"}"#;
    let size = made.len();
    assert!(ask(&create, http("200 OK", made)).0.is_ok());
    let huge = made.to_owned() + &" ".repeat(70_000);
    let chunked = "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
    // The server got the call: it may have made the link.
    for response in [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{made}",
            size + 1
        ),
        format!("{chunked}{:x}\r\n{made}\r\n", size + 1),
        format!("{chunked}{size:x}\r\n{made}\r\n"),
        format!("{chunked}ffffffffffffffff\r\n{made}"),
        format!("nonsense\r\n\r\n{made}"),
        String::new(),
        http("200 OK", &huge),
        format!("HTTP/1.1 200 OK\r\n\r\n{huge}"),
        http("200 OK", r#"{"id":"a"}"#),
    ] {
        let (answer, ..) = ask(&create, response);
        let Err(Failure::Unsaid(why)) = answer else {
            panic!("{answer:?}")
        };
        assert_eq!(why, "The server's answer could not be read.");
    }

    // A public address in clear: the token does not leave.
    let refused = send("http://code.example.org", TOKEN, &create).unwrap_err();
    assert!(matches!(&refused, Failure::Refused(why) if why.contains("HTTPS")));
    // Nobody listens there any more.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
    let gone = send(&format!("http://{}", free.unwrap()), TOKEN, &create);
    assert_eq!(
        gone.unwrap_err(),
        Failure::Refused("The server could not be reached.".into())
    );
}

/// The list may have been read before the link was made, or say that it has ended.
#[test]
fn a_new_link_stays_until_it_is_known_to_have_ended() {
    let now = at("2026-12-24T10:00:00Z");
    let made = |id: &str| {
        let wire = link(id, "2026-12-24T09:59:00Z", "2026-12-24T10:05:00Z");
        Link::read(&wire).unwrap()
    };
    let empty = json!({"type": "snapshot", "payload": {}});
    let named = json!({"type": "pairingLinkUpserted",
        "payload": link("a", "2026-12-24T09:59:00Z", "2026-12-24T10:05:00Z")});
    let ended = json!({"type": "pairingLinkRemoved", "payload": {"id": "a"}});
    for (events, stays) in [
        (vec![], true),
        (vec![&empty, &empty], true),
        (vec![&empty, &named], true),
        (vec![&empty, &named, &empty], false),
        (vec![&ended], false),
        (vec![&empty, &ended, &empty], false),
    ] {
        let mut listing = Listing::default();
        listing.add(made("a"));
        for event in &events {
            listing.apply(event);
        }
        assert_eq!(listing.has("a", now), stays, "{events:?}");
        assert_eq!(listing.listed, events.contains(&&empty));
    }
    // The server lists everything again: this one is later than the link.
    let mut listing = Listing::default();
    listing.add(made("a"));
    listing.renew();
    assert!(listing.has("a", now));
    listing.apply(&empty);
    assert!(!listing.has("a", now));
    // It expired.
    listing.add(made("a"));
    assert!(!listing.has("a", at("2026-12-24T10:05:00Z")));
    // A link that the server listed first is the server's.
    listing.apply(&named);
    listing.add(made("a"));
    listing.apply(&empty);
    assert!(!listing.has("a", now));
}

fn token_answer(token: &str, kind: &str) -> String {
    let body = json!({"access_token": token, "token_type": kind, "expires_in": 2_592_000,
        "issued_token_type": "urn:ietf:params:oauth:token-type:access_token",
        "scope": "orchestration:read"});
    http("200 OK", &body.to_string())
}

#[test]
fn a_code_is_traded_for_a_token() {
    let (server, received) = answering(token_answer(TOKEN, "Bearer"));
    assert_eq!(*pair(&server, CODE).unwrap(), TOKEN);
    let request = received.join().unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /oauth/token HTTP/1.1\r\nHost: 127.0.0.1:"));
    assert!(head.contains("\r\nContent-Type: application/x-www-form-urlencoded\r\n"));
    assert!(!head.contains("Authorization") && !head.contains(CODE));
    let form: Vec<_> = url::form_urlencoded::parse(body.as_bytes()).collect();
    let form: Vec<_> = form
        .iter()
        .map(|(name, value)| (&**name, &**value))
        .collect();
    let expected = [
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        ),
        (
            "subject_token_type",
            "urn:t3:params:oauth:token-type:environment-bootstrap",
        ),
        (
            "requested_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        ),
        ("client_label", "Pluto"),
        ("client_device_type", "mobile"),
        ("client_os", "Android"),
        ("subject_token", CODE),
    ];
    assert_eq!(form, expected);
}

#[test]
fn a_code_that_gives_no_token_says_why() {
    let gone = r#"{"_tag":"EnvironmentAuthInvalidError","reason":"invalid_credential"}"#;
    let refused = "The server refused this code: it was already used, or it has expired. Create \
                   another link.";
    let unreadable = "The server's answer could not be read.";
    let failed = |words: &str| Unpaired::Failed(words.to_owned());
    for (response, expected) in [
        (
            http("401 Unauthorized", gone),
            Unpaired::Refused(refused.into()),
        ),
        (
            http("401 Unauthorized", ""),
            Unpaired::Refused(refused.into()),
        ),
        (
            http("404 Not Found", ""),
            failed(crate::protocol::UNKNOWN_REQUEST),
        ),
        (
            http("500 Oops", r#"{"_tag":"EnvironmentInternalError"}"#),
            failed("The environment failed to answer this request (no reason given)."),
        ),
        // Not followed: the code would go elsewhere.
        (
            "HTTP/1.1 307 Moved\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n"
                .into(),
            failed("The server answered 307."),
        ),
        (http("200 OK", "<html>"), failed(unreadable)),
        (http("200 OK", r#"{"access_token":7}"#), failed(unreadable)),
        (token_answer("", "Bearer"), failed(unreadable)),
        // Bound to a key that this client has not.
        (token_answer(TOKEN, "DPoP"), failed(unreadable)),
        // Another header in the socket's request.
        (token_answer("a\r\nX: 1", "Bearer"), failed(unreadable)),
        (token_answer("a b", "Bearer"), failed(unreadable)),
        // Cut.
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n{".into(),
            failed(unreadable),
        ),
        (String::new(), failed(unreadable)),
    ] {
        let (server, received) = answering(response.clone());
        assert_eq!(pair(&server, CODE).unwrap_err(), expected, "{response}");
        received.join().unwrap();
    }
}

/// Whatever the server says, and however: its words are shown.
#[test]
fn a_refused_code_is_not_repeated() {
    let quoted = format!("Unknown subject_token {CODE}, try again");
    let tagged = |tag: &str, key: &str| json!({"_tag": tag, key: quoted}).to_string();
    let message = json!({"message": quoted}).to_string();
    let refused = "The pairing code was not accepted.";
    for (status, body, expected) in [
        ("400 Bad Request", message.clone(), refused),
        (
            "400 Bad Request",
            tagged("EnvironmentRequestInvalidError", "reason"),
            refused,
        ),
        (
            "403 Forbidden",
            tagged("EnvironmentAuthInvalidError", "credentialFailureReason"),
            refused,
        ),
        (
            "403 Forbidden",
            tagged("EnvironmentScopeRequiredError", "requiredScope"),
            refused,
        ),
        (
            "403 Forbidden",
            tagged("EnvironmentOperationForbiddenError", "reason"),
            refused,
        ),
        ("404 Not Found", message.clone(), refused),
        ("422 Unprocessable", message.clone(), refused),
        ("429 Too Many Requests", message.clone(), refused),
        (
            "500 Oops",
            tagged("EnvironmentInternalError", "detail"),
            refused,
        ),
        ("503 Unavailable", message.clone(), refused),
        // Those whose words are the client's own.
        (
            "401 Unauthorized",
            message.clone(),
            "The server refused this code: it was already used, or it has expired. Create \
             another link.",
        ),
        (
            "502 Bad Gateway",
            format!("<html>{quoted}</html>"),
            "The server answered 502.",
        ),
        (
            "200 OK",
            message.clone(),
            "The server's answer could not be read.",
        ),
        (
            "200 OK",
            quoted.clone(),
            "The server's answer could not be read.",
        ),
    ] {
        let (server, received) = answering(http(status, &body));
        let (Unpaired::Refused(words) | Unpaired::Failed(words)) = pair(&server, CODE).unwrap_err();
        assert_eq!(words, expected, "{status} {body}");
        received.join().unwrap();
    }
}

#[test]
fn a_code_crosses_no_public_network_in_clear() {
    for server in [
        "http://code.example.org",
        "http://8.8.8.8:3773",
        "ftp://10.0.0.2",
        "",
    ] {
        assert!(
            matches!(pair(server, CODE), Err(Unpaired::Failed(_))),
            "{server}"
        );
    }
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
    let failed = pair(&format!("http://{}", nobody.unwrap()), CODE).unwrap_err();
    assert_eq!(
        failed,
        Unpaired::Failed("The server could not be reached.".into())
    );
}
