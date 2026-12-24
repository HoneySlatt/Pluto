use super::*;

fn now() -> DateTime<Utc> {
    parse_time("2026-12-24T10:00:00.000Z").unwrap()
}

fn machine(fields: Value) -> Value {
    let mut machine = json!({"environmentId": "studio", "label": "Studio",
        "urls": ["https://studio.example"], "access": "approval-required",
        "linkedAt": "2026-12-01T10:00:00.000Z", "expiresAt": "2027-02-01T10:00:00.000Z",
        "lastReachedAt": null, "lastError": null, "status": "reachable"});
    for (key, value) in fields.as_object().unwrap() {
        machine[key] = value.clone();
    }
    machine
}

fn read(fields: Value) -> Machine {
    Machine::read(&machine(fields)).unwrap()
}

fn request(fields: Value) -> TurnItem {
    let mut item = json!({"id": "i", "threadId": "t", "type": "link_request", "status": "waiting"});
    for (key, value) in fields.as_object().unwrap() {
        item[key] = value.clone();
    }
    serde_json::from_value(item).unwrap()
}

#[test]
fn links_are_offered_where_the_server_and_its_policy_allow_them() {
    let capable = json!({"capabilities": {"peerLinks": true}});
    for (config, expected) in [
        (json!({}), false),
        (json!({"environment": {"capabilities": {}}}), false),
        (
            json!({"environment": {"capabilities": {"peerLinks": "yes"}}}),
            false,
        ),
        (json!({"environment": capable}), true),
        (
            json!({"environment": capable, "managedPolicy": {"limits": {}}}),
            true,
        ),
        (
            json!({"environment": capable,
                "managedPolicy": {"limits": {"linkedEnvironments": false}}}),
            false,
        ),
        (
            json!({"environment": {},
                "managedPolicy": {"limits": {"linkedEnvironments": true}}}),
            false,
        ),
    ] {
        assert_eq!(offered(&config), expected, "{config}");
    }
}

#[test]
fn the_access_offered_begins_at_the_least_and_warns_at_the_widest() {
    let keys: Vec<_> = Access::ALL.into_iter().map(Access::key).collect();
    assert_eq!(
        keys,
        [
            "read-only",
            "approval-required",
            "auto-accept-edits",
            "auto",
            "full-access"
        ]
    );
    let warned: Vec<_> = Access::ALL
        .into_iter()
        .filter(|access| access.warning().is_some())
        .collect();
    assert_eq!(warned, [Access::Full]);
    assert_eq!(access_label("approval-required"), "Supervised");
    assert_eq!(access_label("later-access"), "later-access");
}

#[test]
fn a_link_tells_how_it_stands() {
    let said = |fields: Value| read(fields).health(now()).text();
    assert_eq!(said(json!({})), "Reachable");
    assert_eq!(
        said(json!({"expiresAt": "2026-12-26T09:00:00.000Z"})),
        "Expires in 2 days. Link it again to renew."
    );
    assert_eq!(
        said(json!({"expiresAt": "2026-12-24T10:00:00.500Z"})),
        "Expires in 1 day. Link it again to renew."
    );
    // Five whole days still count as few, a moment more does not.
    let five = json!({"expiresAt": "2026-12-29T10:00:00.000Z"});
    assert_eq!(said(five), "Expires in 5 days. Link it again to renew.");
    let more = json!({"expiresAt": "2026-12-29T10:00:01.000Z"});
    assert_eq!(said(more), "Reachable");
    // It answers, but refused the last call.
    let failing = read(json!({"lastError": "The link was revoked there."}));
    assert_eq!(
        failing.health(now()),
        Health::Failing("The link was revoked there.".into())
    );
    assert_eq!(
        said(json!({"status": "unreachable"})),
        "Not answering right now."
    );
    assert_eq!(
        said(json!({"status": "unreachable", "lastError": "No route."})),
        "No route."
    );
    // Whatever the server said before, a link past its end has expired.
    for expired in [
        json!({"status": "expired"}),
        json!({"expiresAt": "2026-12-24T10:00:00.000Z", "lastError": "x"}),
        json!({"expiresAt": "2026-12-24T09:59:59.000Z", "status": "unreachable"}),
    ] {
        assert_eq!(read(expired).health(now()), Health::Expired);
    }
    assert_eq!(
        read(json!({"status": "asleep"})).health(now()),
        Health::Unknown("asleep".into())
    );
    assert!(said(json!({"status": "asleep"})).contains("does not know: asleep"));
}

#[test]
fn a_list_keeps_what_it_can_read_and_counts_the_rest() {
    let listed = Machines::read(&json!({"links": [
        machine(json!({})),
        {"environmentId": "bare"},
        machine(json!({"environmentId": "odd", "label": " ", "urls": [4, "ftp://x", " "],
            "access": "later-access", "expiresAt": 7})),
        {"label": "No id"},
        "later",
    ]}))
    .unwrap();
    assert_eq!(listed.unread, 2);
    let names: Vec<_> = listed.list.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(names, ["Studio", "bare", "odd"]);
    let bare = listed.find("bare").unwrap();
    assert_eq!(bare.access, "Unknown access");
    assert_eq!(bare.health(now()), Health::Unknown("no status".into()));
    let odd = listed.find("odd").unwrap();
    assert_eq!(odd.access, "later-access");
    assert_eq!(odd.health(now()), Health::Reachable { expires_in: None });
    assert!(odd.addresses().is_empty() && odd.thread_address("t").is_none());

    assert_eq!(
        Machines::read(&json!({"links": []})),
        Ok(Machines::default())
    );
    for answer in [json!(null), json!({}), json!({"links": "none"})] {
        assert!(Machines::read(&answer).is_err(), "{answer}");
    }
}

#[test]
fn an_address_is_told_by_where_it_leads() {
    for (address, leads_to) in [
        ("https://box.example", Some("https://box.example")),
        (" http://10.0.0.2:3773/x?y#z ", Some("http://10.0.0.2:3773")),
        (
            "https://trusted.example@evil.example:8443/pair",
            Some("https://evil.example:8443"),
        ),
        ("ftp://box.example", None),
        ("box.example", None),
        ("", None),
    ] {
        assert_eq!(origin(address).as_deref(), leads_to, "{address}");
    }
    // Typed, a name alone is enough.
    let typed = |address: &str| typed_origin(address);
    assert_eq!(
        typed("box.example:3773").as_deref(),
        Some("https://box.example:3773")
    );
    assert_eq!(
        typed("http://box.example").as_deref(),
        Some("http://box.example")
    );
    assert_eq!(
        typed("box.example/x?y=http://z").as_deref(),
        Some("https://box.example")
    );
    for nothing in ["", "  ", "ftp://box.example", "two words"] {
        assert_eq!(typed(nothing), None, "{nothing:?}");
    }
}

#[test]
fn a_pairing_link_gives_its_address_and_its_code() {
    let read = |text: &str| {
        let link = pairing_link(text)?;
        Some((link.origin.unwrap_or_default(), link.code.to_string()))
    };
    let web = "https://studio.example:3773";
    let inner = "https%3A%2F%2Fstudio.example%3A3773%2Fpair%23token%3DAB%252F12";
    for (link, origin) in [
        (" https://studio.example:3773/pair#token=AB%2F12 \n", web),
        ("https://studio.example:3773/pair#x=1&token=AB%2F12&y", web),
        ("https://studio.example:3773/pair?token=AB%2F12", web),
        ("studio.example:3773/pair#token=AB%2F12", web),
        (
            "https://good.example@studio.example:3773/#token=AB%2F12",
            web,
        ),
        (
            "http://10.0.0.2:3773/pair?token=no#token=AB%2F12",
            "http://10.0.0.2:3773",
        ),
        // T3's site, which holds the machine's address.
        (
            "https://app.example/pair?host=https://studio.example:3773#token=AB%2F12",
            web,
        ),
        (
            "app.example/pair?host=studio.example:3773&token=AB%2F12",
            web,
        ),
        (&format!("t3code://pair?pairingUrl={inner}"), web),
        (&format!("t3code-dev://pair?pairingUrl={inner}"), web),
        // The code is known for one even where the address is worth nothing.
        ("ftp://studio.example/pair#token=AB%2F12", ""),
        ("t3code://pair?token=AB%2F12", ""),
    ] {
        let expected = (origin.to_owned(), "AB/12".to_owned());
        assert_eq!(read(link), Some(expected), "{link}");
    }
    for other in [
        "",
        "AB12",
        "studio.example:3773",
        "https://studio.example/pair",
        "https://studio.example/pair#token=",
        "https://studio.example/pair#tokens=AB12",
        "two words#token=AB12",
        "t3code://pair?pairingUrl=nothing",
    ] {
        assert_eq!(read(other), None, "{other}");
    }
    // One in another in another, however many: only one is opened.
    let nested = "t3code://pair?pairingUrl=".repeat(100_000);
    assert_eq!(read(&nested), None);
}

/// `peerOrigin`: plain http only on this machine and on a Tailscale network, which its shared
/// range of addresses alone does not tell.
#[test]
fn the_addresses_that_the_server_refuses_are_known() {
    for refused in [
        "http://box.example",
        "http://box.local:3773",
        "http://192.168.1.4:3773",
        "http://10.0.0.2",
        "http://169.254.0.2",
        "http://100.64.0.2:3773",
        "http://[fd00::2]",
        "http://[fd7a:115c:a1e1::2]",
        "http://[fe80::2]:3773",
        "http://[::ffff:127.0.0.1]",
        "http://ts.net",
        "http://box.ts.net.example",
        "http://localhost.example",
    ] {
        assert!(in_the_clear(refused), "{refused}");
    }
    for taken in [
        "https://box.example",
        "https://192.168.1.4",
        "http://127.0.0.1",
        "http://127.8.0.1:3773",
        "http://localhost:3773",
        "http://localhost.",
        "http://[::1]:3773",
        "http://box.tail-1a2b.ts.net:3773",
        "http://box.ts.net.",
        "http://[fd7a:115c:a1e0::2]:3773",
    ] {
        assert!(!in_the_clear(taken), "{taken}");
    }
}

#[test]
fn a_machine_is_linked_again_where_another_can_reach_it() {
    let machine = read(json!({"environmentId": "a b/c", "urls": [
        "http://127.0.0.1:3773", "http://localhost:1", "http://[::1]:2",
        "https://studio.example/", "https://studio.example/x", "http://10.0.0.2:3773"]}));
    assert_eq!(
        machine.addresses(),
        ["https://studio.example", "http://10.0.0.2:3773"]
    );
    assert_eq!(machine.address().as_deref(), Some("https://studio.example"));
    // The ids cannot lead elsewhere than to the thread.
    assert_eq!(
        machine.thread_address("thread:import:x/../y").as_deref(),
        Some("https://studio.example/a%20b%2Fc/thread:import:x%2F..%2Fy")
    );
    // Only this machine opens this one, which is better than nothing.
    let here = read(json!({"urls": ["http://127.0.0.1:3773"]}));
    assert!(here.addresses().is_empty());
    assert_eq!(here.address().as_deref(), Some("http://127.0.0.1:3773"));
    assert_eq!(
        here.thread_address("t").as_deref(),
        Some("http://127.0.0.1:3773/studio/t")
    );
}

#[test]
fn each_call_carries_what_the_server_asks_for() {
    let typed = Target {
        urls: vec!["https://box.example".into()],
        expected: None,
    };
    assert_eq!(
        link(&typed, " CODE ", Access::ReadOnly),
        json!({"url": "https://box.example", "pairingCode": "CODE", "access": "read-only"})
    );
    let known = Target {
        urls: vec![
            "https://studio.example".into(),
            "http://10.0.0.2:3773".into(),
        ],
        expected: Some(Named {
            id: "studio".into(),
            label: "Studio".into(),
        }),
    };
    assert_eq!(
        link(&known, "CODE", Access::Full),
        json!({"url": "https://studio.example", "alternateUrls": ["http://10.0.0.2:3773"],
            "pairingCode": "CODE", "access": "full-access",
            "expectedEnvironmentId": "studio", "expectedLabel": "Studio"})
    );
    assert_eq!(unlink("studio"), json!({"environmentId": "studio"}));

    let item = request(json!({}));
    assert_eq!(
        accept_with_link(&item, &typed, "CODE ", Access::Supervised),
        json!({"threadId": "t", "turnItemId": "i", "answer": {"type": "link",
            "urls": ["https://box.example"], "access": "approval-required",
            "pairingCode": "CODE"}})
    );
    let answer = accept_with_link(&item, &known, "CODE", Access::Auto)["answer"].clone();
    assert_eq!(answer["environmentId"], "studio");
    assert_eq!(answer["label"], "Studio");
    assert_eq!(
        accept_with_existing(&item, "studio"),
        json!({"threadId": "t", "turnItemId": "i",
            "answer": {"type": "use-existing", "environmentId": "studio"}})
    );
}

#[test]
fn a_refusal_never_repeats_the_code() {
    assert_eq!(
        failure("The code SECRET7 has expired.", " SECRET7 "),
        "The pairing code was not accepted."
    );
    assert_eq!(failure("No route to it.", "SECRET7"), "No route to it.");
    assert_eq!(failure("No route to it.", " "), "No route to it.");
}

#[test]
fn what_an_unlink_left_open_is_known() {
    for (answer, open) in [
        (json!({"removed": true, "endedThere": true}), false),
        (json!({"removed": true, "endedThere": false}), true),
        (json!({"removed": true}), true),
        // There was no link any more.
        (json!({"removed": false}), false),
        (json!(null), false),
    ] {
        assert_eq!(left_open_there(&answer), open, "{answer}");
    }
}

#[test]
fn an_address_an_agent_gives_is_a_machine_only_where_the_server_reaches_it() {
    let studio = read(json!({}));
    let named = Asked::Machine(Named {
        id: "studio".into(),
        label: "Studio".into(),
    });
    let list = std::slice::from_ref(&studio);
    let pretends = json!({"url": "https://evil.example/x", "environmentId": "studio",
        "label": "Studio"});
    assert_eq!(
        asked(&request(pretends), list),
        Asked::Address("https://evil.example/x".into())
    );
    let there = json!({"url": "https://studio.example/pair", "label": "Another name"});
    assert_eq!(asked(&request(there.clone()), list), named);
    // Two machines on separate networks can have the same private address.
    let twin = read(json!({"environmentId": "twin", "label": "Twin"}));
    assert_eq!(
        asked(&request(there), &[studio.clone(), twin]),
        Asked::Address("https://studio.example/pair".into())
    );
    // An address that leads nowhere is nobody's.
    let nowhere = read(json!({"urls": ["not an address"]}));
    assert_eq!(
        asked(&request(json!({"url": "also not"})), &[nowhere]),
        Asked::Address("also not".into())
    );

    assert_eq!(
        asked(
            &request(json!({"environmentId": "studio", "label": "My own words"})),
            list
        ),
        named
    );
    for (fields, label) in [
        (json!({"environmentId": "box", "label": "Box"}), "Box"),
        (json!({"environmentId": "box"}), "box"),
    ] {
        let unknown = Named {
            id: "box".into(),
            label: label.into(),
        };
        assert_eq!(asked(&request(fields), list), Asked::Machine(unknown));
    }
    assert_eq!(asked(&request(json!({"hint": "box"})), list), Asked::Any);
    assert_eq!(asked(&request(json!({"url": 4})), list), Asked::Any);
}

#[test]
fn a_hint_finds_the_machine_it_means() {
    let names = ["Old studio", "Studio two", "Studio", "Hetzner", "\u{2026}"];
    let machines: Vec<_> = names
        .iter()
        .map(|name| read(json!({"environmentId": name, "label": name})))
        .collect();
    let found = |hint: &str| {
        let item = request(json!({"hint": hint}));
        hinted(&item, &machines).map(|machine| machine.label.clone())
    };
    for (hint, name) in [
        ("studio", "Studio"),
        ("My  Studio ", "Studio"),
        ("studio t", "Studio two"),
        ("old", "Old studio"),
        ("tudio", "Old studio"),
        ("the box on Hetzner, please", "Hetzner"),
    ] {
        assert_eq!(found(hint).as_deref(), Some(name), "{hint}");
    }
    for nobody in ["laptop", "stud io", " "] {
        assert_eq!(found(nobody), None, "{nobody}");
    }
    assert!(hinted(&request(json!({})), &machines).is_none());
}

#[test]
fn an_accepted_request_tells_how_it_ended() {
    let ended = |fields: Value| outcome(&request(fields));
    assert_eq!(
        ended(json!({"linkStatus": "linked", "linkedLabel": "Studio"})),
        Some(Outcome::Linked("Studio".into()))
    );
    assert_eq!(
        ended(json!({"linkStatus": "failed", "failure": "The code expired."})),
        Some(Outcome::Failed(Some("The code expired.".into())))
    );
    assert_eq!(
        ended(json!({"linkStatus": "failed"})),
        Some(Outcome::Failed(None))
    );
    for open in [
        json!({"linkStatus": "pending"}),
        json!({"linkStatus": "declined"}),
        json!({"linkStatus": "later"}),
        json!({}),
    ] {
        assert_eq!(ended(open.clone()), None, "{open}");
    }
}
