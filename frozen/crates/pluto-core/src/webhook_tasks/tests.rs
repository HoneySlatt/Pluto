use serde_json::{Value, json};

use super::*;

fn task(schedule: &Value) -> Value {
    json!({"id": "t", "schedule": schedule,
        "webhook": {"path": "/api/hooks/t/token", "url": null, "hasSecret": true}})
}

/// A webhook's schedule with nothing chosen.
fn bare() -> Value {
    json!({"type": "webhook", "signature": null, "maxDeliveryAgeMinutes": null})
}

fn webhook(more: Value) -> Value {
    let mut schedule = bare();
    let fields = schedule.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    schedule
}

fn filter(path: &str, op: Op, value: &str) -> Filter {
    let mut filter = Filter::default();
    filter.path.push_str(path);
    filter.test = Test::Known(op);
    filter.value.push_str(value);
    filter
}

/// What a save of `draft` sends, the task being unchanged on the server.
fn sent(draft: &Draft, live: &Value) -> Value {
    draft
        .to_send(draft.schedule().unwrap(), Some(live))
        .unwrap()
}

#[test]
fn the_address_is_the_servers_with_the_tasks_path() {
    let endpoint = Endpoint::read(&task(&webhook(json!({})))).unwrap();
    assert!(endpoint.has_secret);
    for (server, reach) in [
        ("http://127.0.0.1:3773", Reach::Machine),
        ("http://localhost:3773", Reach::Machine),
        ("http://[::1]:3773", Reach::Machine),
        ("https://a.localhost", Reach::Machine),
        ("http://192.168.1.4", Reach::PrivateNetwork),
        ("http://100.101.1.4:1", Reach::PrivateNetwork),
        ("https://10.0.0.1", Reach::PrivateNetwork),
        ("http://[fd7a::1]", Reach::PrivateNetwork),
        ("https://box.local", Reach::PrivateNetwork),
        ("https://box.home.arpa", Reach::PrivateNetwork),
        ("https://box", Reach::PrivateNetwork),
        ("https://box.tail1.ts.net", Reach::Tailnet),
        ("https://pluto.example.org", Reach::Server),
        // Not the zones they end like.
        ("https://box.notlocal", Reach::Server),
        ("https://my-ts.net", Reach::Server),
        ("https://203.0.113.4", Reach::Server),
    ] {
        let told = endpoint.address(server).unwrap();
        assert_eq!(told.text, format!("{server}/api/hooks/t/token"));
        assert_eq!(told.reach, reach, "{server}");
        let masked = told.masked();
        let hidden = masked.strip_prefix(&format!("{server}/api/hooks/t/"));
        assert!(hidden.unwrap().chars().all(|c| c == '\u{2022}'), "{masked}");
    }
    let typed = endpoint.address(" wss://pluto.example.org/ ").unwrap();
    assert_eq!(typed.text, "https://pluto.example.org/api/hooks/t/token");
    assert!(endpoint.address("not a server").is_none());
}

fn lan(base: &str) -> Value {
    json!({"kind": "lan", "httpBaseUrl": base})
}

fn told(endpoint: &Endpoint, server: &str, config: &Value) -> Vec<(String, Reach)> {
    let addresses = endpoint.addresses(server, config).into_iter();
    addresses
        .map(|address| (address.text, address.reach))
        .collect()
}

#[test]
fn the_other_addresses_of_the_server_are_told_after_the_one_in_use() {
    let endpoint = Endpoint::read(&task(&webhook(json!({})))).unwrap();
    let here = "http://127.0.0.1:3773";
    let listed = |endpoints: Value| {
        let config = json!({"directEndpoints": endpoints});
        told(&endpoint, here, &config)
    };
    let own = (format!("{here}/api/hooks/t/token"), Reach::Machine);
    let others = listed(json!([
        lan("http://192.168.1.4:3773/"),
        lan("https://home.example.org"),
        {"kind": "tailnet", "httpBaseUrl": "http://box:3773"},
        // Kinds that this client does not know say nothing: the address does.
        {"kind": "moon", "httpBaseUrl": "https://pluto.example.org"},
        {"httpBaseUrl": "http://[::1]:3773"},
    ]));
    let path = "/api/hooks/t/token";
    assert_eq!(
        others,
        [
            own.clone(),
            (
                format!("http://192.168.1.4:3773{path}"),
                Reach::PrivateNetwork
            ),
            (
                format!("https://home.example.org{path}"),
                Reach::PrivateNetwork
            ),
            (format!("http://box:3773{path}"), Reach::Tailnet),
            (format!("https://pluto.example.org{path}"), Reach::Server),
            (format!("http://[::1]:3773{path}"), Reach::Machine),
        ]
    );
    // What cannot be an address is left out.
    for bad in [
        Value::Null,
        json!({}),
        json!("http://192.168.1.4"),
        json!([4, null, {}, {"httpBaseUrl": 4}, lan("192.168.1.4"), lan("ftp://box/"), lan("")]),
    ] {
        assert_eq!(listed(bad.clone()), std::slice::from_ref(&own), "{bad}");
    }
    // The address in use is told once, with what the server says of it.
    let lan_here = json!([{"kind": "tailnet", "httpBaseUrl": "http://127.0.0.1:3773/"}]);
    assert_eq!(listed(lan_here), [(own.0.clone(), Reach::Tailnet)]);
}

#[test]
fn only_a_server_that_listens_to_no_other_machine_is_said_to() {
    let endpoint = Endpoint::read(&task(&webhook(json!({})))).unwrap();
    let reach = |server: &str, config: Value| {
        let told = told(&endpoint, server, &config);
        told.into_iter().map(|(_, reach)| reach).collect::<Vec<_>>()
    };
    let (here, none) = ("http://localhost:1", json!([]));
    let config = |policy: &str, listed: &Value| {
        let auth = json!({"policy": policy});
        json!({"auth": auth, "directEndpoints": listed})
    };
    for policy in ["loopback-browser", "desktop-managed-local"] {
        assert_eq!(reach(here, config(policy, &none)), [Reach::OnlyMachine]);
        // Something passes requests on to it.
        let listed = json!([{"kind": "tailnet", "httpBaseUrl": "https://box.a.ts.net"}]);
        let both = [Reach::Machine, Reach::Tailnet];
        assert_eq!(reach(here, config(policy, &listed)), both);
        // So does whatever this client reaches it through.
        let tunnel = reach("https://pluto.example.org", config(policy, &none));
        assert_eq!(tunnel, [Reach::Server]);
        // A server that does not say where it answers.
        let silent = json!({"auth": {"policy": policy}});
        assert_eq!(reach(here, silent), [Reach::Machine]);
    }
    for policy in ["remote-reachable", "moon"] {
        assert_eq!(reach(here, config(policy, &none)), [Reach::Machine]);
    }
    assert_eq!(reach(here, Value::Null), [Reach::Machine]);
}

#[test]
fn an_address_is_told_from_the_others_by_its_host_without_its_token() {
    for (text, host) in [
        ("http://127.0.0.1:3773/api/hooks/t/token", "127.0.0.1:3773"),
        ("https://box.a.ts.net/api/hooks/t/token", "box.a.ts.net"),
        ("http://[fd7a::1]:1/api/hooks/t/token", "[fd7a::1]:1"),
        ("https://relay.example/h/secret", "relay.example"),
        ("token", ""),
    ] {
        let reach = Reach::Machine;
        let text = text.to_owned();
        assert_eq!(Address { text, reach }.host(), host);
    }
}

#[test]
fn an_address_that_stays_private_says_what_the_owner_can_do() {
    let all = [
        Reach::OnlyMachine,
        Reach::Machine,
        Reach::PrivateNetwork,
        Reach::Tailnet,
        Reach::Server,
        Reach::Relay,
    ];
    for reach in all {
        let advised = !matches!(reach, Reach::Server | Reach::Relay);
        assert_eq!(reach.advice().is_some(), advised, "{reach:?}");
        // The relay is cut from Pluto: nothing sends the owner to it.
        let words = format!("{} {}", reach.told(), reach.advice().unwrap_or_default());
        assert!(
            !words.contains("sign in") && !words.contains("Link"),
            "{words}"
        );
    }
    // Only what is known of the whole server says that no other machine can.
    let only = all.map(|reach| reach.told().starts_with("Only this computer"));
    assert_eq!(only, [true, false, false, false, false, false]);
    assert!(Reach::Machine.told().contains("may answer others"));
    let advice = Reach::Machine.advice().unwrap();
    assert!(advice.contains("your own proxy") && advice.contains("Tailscale Funnel"));
    assert!(advice.contains("/api/hooks alone"));
}

#[test]
fn a_relays_address_comes_whole_and_an_absent_one_is_none() {
    let mut relayed = task(&webhook(json!({})));
    relayed["webhook"]["url"] = json!("https://relay.example/h/secret");
    let endpoint = Endpoint::read(&relayed).unwrap();
    // The server answers at its own address too.
    let config = json!({"directEndpoints": [lan("http://192.168.1.4:1/")]});
    let told = told(&endpoint, "http://127.0.0.1:1", &config);
    let expected = [
        ("https://relay.example/h/secret", Reach::Relay),
        (
            "http://192.168.1.4:1/api/hooks/t/token",
            Reach::PrivateNetwork,
        ),
    ];
    assert_eq!(told, expected.map(|(text, reach)| (text.into(), reach)));
    for webhook in [
        Value::Null,
        json!({}),
        json!({"path": 4, "url": null, "hasSecret": true}),
        json!({"path": " ", "url": null, "hasSecret": true}),
        json!("/api/hooks/t/token"),
    ] {
        let mut task = json!({"id": "t"});
        task["webhook"] = webhook;
        assert!(Endpoint::read(&task).is_none(), "{task}");
    }
}

#[test]
fn the_organizations_policy_says_no() {
    let policy = |policy: Value| denied(&json!({"managedPolicy": policy}));
    let no = json!({"webhookTasks": false});
    assert_eq!(
        policy(json!({"organization": "Acme", "limits": no})).as_deref(),
        Some("Acme's policy does not allow webhook tasks.")
    );
    assert_eq!(
        policy(json!({"limits": no})).as_deref(),
        Some("Your organization's policy does not allow webhook tasks.")
    );
    for silent in [
        Value::Null,
        json!({"organization": "Acme"}),
        json!({"organization": "Acme", "limits": {}}),
        json!({"organization": "Acme", "limits": {"webhookTasks": true}}),
    ] {
        assert_eq!(policy(silent.clone()), None, "{silent}");
    }
}

#[test]
fn templates_read_like_upstream() {
    for good in [
        "{{body.id}}",
        "{{ headers.delivery-id }}",
        "{{body}}-{{query.a}}",
        "{{request}}",
        "{{body. id}}",
        "{{body.a b}}",
        "a {{{body.id}} b",
        "{{body.id}}}",
        "{ {{body.id}}",
    ] {
        assert!(is_template(good), "{good}");
    }
    for bad in [
        "",
        "id",
        "{{}}",
        "{{id}}",
        "{{bodyid}}",
        "{{body.}}",
        "{{body..a}}",
        "{{body .a}}",
        "{{request.a}}",
        "{{body.id}} {{",
        "{{body.id}} }}",
        "{{body.id}}{{nope}}",
        "{{body.{id}}}",
        "{{{{body.id}}",
        // Taking the placeholder out leaves half of another.
        "{{{body.id}}{",
        "{{body.id",
    ] {
        assert!(!is_template(bad), "{bad}");
    }
}

#[test]
fn filters_are_written_as_the_server_reads_them() {
    let mut draft = Draft::read(&Value::Null);
    draft.filters = vec![
        filter(" body.action ", Op::In, "opened, , reopened "),
        filter("headers.x-event", Op::Equals, ""),
        filter("query", Op::Exists, "ignored"),
        filter("body.ref", Op::StartsWith, " refs/"),
        filter("body.items.[].id", Op::NotEquals, "4"),
    ];
    assert_eq!(
        draft.schedule().unwrap()["filters"],
        json!([
            {"path": "body.action", "op": "in", "value": ["opened", "reopened"]},
            {"path": "headers.x-event", "op": "equals", "value": ""},
            {"path": "query", "op": "exists"},
            {"path": "body.ref", "op": "startsWith", "value": " refs/"},
            {"path": "body.items.[].id", "op": "notEquals", "value": "4"},
        ])
    );
}

#[test]
fn a_filter_that_would_not_be_saved_is_named() {
    let refused = |filters: Vec<Filter>| {
        let mut draft = Draft::read(&Value::Null);
        draft.filters = filters;
        draft.schedule().unwrap_err()
    };
    let good = || filter("body.a", Op::Equals, "b");
    let under = "Filter 2 needs a path under body, headers or query";
    for (bad, lacks) in [
        (filter("", Op::Equals, "a"), ", and a value."),
        (filter("bodies.a", Op::StartsWith, "a"), ", and a value."),
        (filter("body", Op::In, " , "), ", and at least one value."),
        (filter("id", Op::In, "a"), ", and at least one value."),
        (filter("id", Op::Exists, ""), "."),
    ] {
        assert_eq!(refused(vec![good(), bad]), format!("{under}{lacks}"));
    }
    let many = (0..=MAX_FILTERS).map(|_| good()).collect();
    assert_eq!(refused(many), "Use at most 16 filters.");
    let mut draft = Draft::read(&Value::Null);
    draft.filters = (0..MAX_FILTERS).map(|_| good()).collect();
    assert!(draft.schedule().is_ok());
}

#[test]
fn what_this_client_cannot_read_is_shown_as_such_and_saved_as_it_was() {
    let strange = json!([
        {"path": "body.a", "op": "matches", "value": "^x", "flags": "i"},
        {"path": "body.a", "op": "equals", "value": 4},
        {"path": "body.a"},
        "nonsense",
        {"path": "body.b", "op": "equals", "value": "b", "later": true},
    ]);
    let stored = webhook(json!({"filters": strange.clone()}));
    let mut draft = Draft::read(&stored);
    let unread = draft.filters.iter().filter(|f| f.test == Test::Unread);
    let names: Vec<_> = unread.map(Filter::unread_name).collect();
    assert_eq!(names, ["matches", "equals", "no test", "no test"]);
    assert_eq!(draft.schedule().unwrap(), stored);
    // Another filter changes; they do not.
    draft.filters[4].value = "c".into();
    let mut expected = strange;
    expected[4]["value"] = json!("c");
    assert_eq!(draft.schedule().unwrap()["filters"], expected);

    for (key, value) in [
        ("filters", json!({"any": []})),
        ("dedupe", json!({"replayKey": ["{{body.id}}"]})),
        ("dedupe", json!({"coalesceWindowSeconds": 12.5})),
        ("dedupe", json!("always")),
        ("signature", json!({"scheme": "ed25519"})),
        ("signature", json!({"header": "x", "prefix": 4})),
        ("signature", json!("none")),
    ] {
        let mut stored = webhook(json!({}));
        stored[key] = value;
        let draft = Draft::read(&stored);
        let Parts {
            filters,
            repeats,
            signature,
        } = draft.unread;
        let unread = [filters, repeats, signature];
        assert_eq!(
            unread,
            [key == "filters", key == "dedupe", key == "signature"]
        );
        assert_eq!(draft.schedule().unwrap(), stored);
        assert!(draft.to_send(stored.clone(), Some(&task(&stored))).is_ok());
        assert_eq!(draft.has_rules(), key != "signature");
    }
}

#[test]
fn a_list_goes_through_its_text_and_an_untouched_one_goes_back_whole() {
    let stored = webhook(json!({"filters": [
        {"path": "body.a", "op": "in", "value": ["one", "two"]},
        // The contract forbids it, but the server sent it.
        {"path": "body.b", "op": "in", "value": ["a,b"]},
    ]}));
    let mut draft = Draft::read(&stored);
    assert_eq!(draft.filters[0].value, "one, two");
    draft.filters[0].value.push_str(", three");
    assert_eq!(
        draft.schedule().unwrap()["filters"],
        json!([
            {"path": "body.a", "op": "in", "value": ["one", "two", "three"]},
            {"path": "body.b", "op": "in", "value": ["a,b"]},
        ])
    );
    // A value goes with the test that has none.
    draft.filters[0].test = Test::Known(Op::Exists);
    assert_eq!(
        draft.schedule().unwrap()["filters"][0],
        json!({"path": "body.a", "op": "exists"})
    );
}

#[test]
fn keys_against_repeats_keep_what_is_not_shown() {
    let stored = webhook(json!({"dedupe":
        {"replayKey": "{{body.id}}", "coalesceWindowSeconds": 60, "later": 1}}));
    let mut draft = Draft::read(&stored);
    assert_eq!(draft.coalesce_window, "60");
    draft.replay_key = " ".into();
    draft.coalesce_key = " {{body.ref}} ".into();
    draft.coalesce_window = " 3600 ".into();
    assert_eq!(
        draft.schedule().unwrap()["dedupe"],
        json!({"coalesceKey": "{{body.ref}}", "coalesceWindowSeconds": 3600, "later": 1})
    );
    draft.coalesce_window = String::new();
    assert_eq!(
        draft.schedule().unwrap()["dedupe"],
        json!({"coalesceKey": "{{body.ref}}", "later": 1})
    );
    draft.coalesce_key = "always".into();
    assert_eq!(
        draft.schedule().unwrap_err(),
        "Coalesce key must contain a valid request placeholder."
    );
    draft.replay_key = "{{id}}".into();
    assert_eq!(
        draft.schedule().unwrap_err(),
        "Duplicate request key must contain a valid request placeholder."
    );
    draft.replay_key = String::new();
    draft.coalesce_key = String::new();
    for window in ["9", "3601", "12.5", "-10", "ten"] {
        draft.coalesce_window = window.into();
        assert_eq!(
            draft.schedule().unwrap_err(),
            "Coalesce window must be whole seconds from 10 to 3600.",
            "{window}"
        );
    }
}

#[test]
fn a_new_webhook_starts_unsigned_with_the_usual_header_ready() {
    let mut draft = Draft::read(&Value::Null);
    assert!(!draft.signed && !draft.has_rules());
    let plain = bare();
    assert_eq!(draft.schedule().unwrap(), plain);
    draft.signed = true;
    draft.secret.push_str(" typed ");
    assert_eq!(
        draft.schedule().unwrap()["signature"],
        json!({"header": "x-hub-signature-256", "encoding": "hex", "prefix": "sha256=",
            "secret": "typed"})
    );
    // Of another kind before: nothing of it is a webhook's.
    let daily = json!({"type": "fixed_time", "timeOfDay": "09:00", "signature": {"header": "x"}});
    let draft = Draft::read(&daily);
    assert!(!draft.signed);
    assert_eq!(draft.schedule().unwrap(), plain);
}

#[test]
fn the_stored_secret_never_goes_back_and_a_new_one_replaces_it() {
    let stored = webhook(json!({"signature":
        {"header": "x", "encoding": "base64url", "prefix": "", "secret": "old", "later": 1}}));
    let mut draft = Draft::read(&stored);
    assert!(draft.signed && draft.secret.is_empty());
    assert_eq!(draft.encoding, "base64url");
    let kept = json!({"header": "x", "encoding": "base64url", "prefix": "", "later": 1});
    assert_eq!(draft.schedule().unwrap()["signature"], kept);
    draft.header = "y".into();
    draft.encoding = "hex".into();
    assert_eq!(
        draft.schedule().unwrap()["signature"],
        json!({"header": "y", "encoding": "hex", "prefix": "", "later": 1})
    );
    draft.secret.push_str("new");
    assert_eq!(draft.schedule().unwrap()["signature"]["secret"], "new");
    draft.signed = false;
    assert_eq!(draft.schedule().unwrap()["signature"], Value::Null);
}

#[test]
fn a_signature_needs_its_header_and_a_secret_somewhere() {
    let signed = webhook(json!({"signature": {"header": "x", "encoding": "hex", "prefix": ""}}));
    let needs = "Enter the signature header and secret.";
    let save = |draft: &Draft, live: Option<&Value>| {
        draft
            .to_send(draft.schedule().unwrap(), live)
            .err()
            .unwrap_or_default()
    };
    let mut draft = Draft::read(&signed);
    let mut live = task(&signed);
    assert_eq!(save(&draft, Some(&live)), "");
    draft.header = " ".into();
    assert_eq!(save(&draft, Some(&live)), needs);
    draft.header = "x".into();
    // Another device removed the secret, or changed the task's kind, since the form opened.
    live["webhook"]["hasSecret"] = json!(false);
    assert_eq!(save(&draft, Some(&live)), needs);
    let daily = json!({"type": "fixed_time"});
    assert_eq!(save(&draft, Some(&task(&daily))), needs);
    assert_eq!(save(&draft, None), needs);
    draft.secret.push('s');
    assert_eq!(save(&draft, None), "");
    draft.secret.clear();
    draft.signed = false;
    assert_eq!(save(&draft, None), "");
}

#[test]
fn untouched_rules_are_left_to_the_server_unless_the_kind_changed() {
    let filters = json!([{"path": "body.a", "op": "exists"}]);
    let dedupe = json!({"replayKey": "{{body.id}}"});
    let rules = json!({"filters": filters.clone(), "dedupe": dedupe.clone()});
    let stored = webhook(rules);
    let live = task(&stored);
    let mut draft = Draft::read(&stored);
    let bare = bare();
    assert_eq!(sent(&draft, &live), bare);
    // Each goes alone once it is touched, cleared too.
    draft.filters.clear();
    let mut expected = bare.clone();
    expected["filters"] = json!([]);
    assert_eq!(sent(&draft, &live), expected);
    draft.filters = Draft::read(&stored).filters;
    draft.replay_key.clear();
    let mut expected = bare.clone();
    expected["dedupe"] = json!({});
    assert_eq!(sent(&draft, &live), expected);

    // Another device made it a daily task: nothing stored is left to keep.
    let daily = task(&json!({"type": "fixed_time", "timeOfDay": "09:00"}));
    let draft = Draft::read(&stored);
    let whole = sent(&draft, &daily);
    assert_eq!(whole["filters"], filters);
    assert_eq!(whole["dedupe"], dedupe);
    // The form turns a daily task into a webhook, blank rules included: another device may have
    // made it one with rules meanwhile.
    let draft = Draft::read(&daily["schedule"]);
    for live in [&daily, &live] {
        let whole = sent(&draft, live);
        assert_eq!(whole["filters"], json!([]));
        assert_eq!(whole["dedupe"], json!({}));
    }
    // A new task has nobody else's rules to clear.
    let new = Draft::read(&Value::Null);
    let schedule = new.to_send(new.schedule().unwrap(), None).unwrap();
    assert_eq!(schedule, bare);
}

#[test]
fn a_limit_that_the_form_does_not_show_goes_back_as_it_was() {
    for limit in [Value::Null, json!(30), json!("later"), json!({"hours": 1})] {
        let stored = webhook(json!({"maxDeliveryAgeMinutes": limit}));
        assert_eq!(Draft::read(&stored).schedule().unwrap(), stored);
    }
    // The contract has it always there.
    let absent = json!({"type": "webhook", "signature": null});
    assert_eq!(Draft::read(&absent).schedule().unwrap(), bare());
}

/// A schedule with a filter, a key and a signature, each with its own `value`.
fn signed(value: &str) -> Value {
    webhook(json!({
        "filters": [{"path": "body.a", "op": "equals", "value": value}],
        "dedupe": {"replayKey": format!("{{{{body.{value}}}}}")},
        "signature": {"header": value, "encoding": "hex", "prefix": value},
    }))
}

const ALL: Parts = Parts {
    filters: true,
    repeats: true,
    signature: true,
};

#[test]
fn what_a_save_would_change_is_told_by_part() {
    let read = || Draft::read(&signed("one"));
    let changed = |change: &dyn Fn(&mut Draft)| {
        let mut draft = read();
        change(&mut draft);
        let Parts {
            filters,
            repeats,
            signature,
        } = draft.changed();
        [filters, repeats, signature]
    };
    let [filters, repeats, signature] = [
        [true, false, false],
        [false, true, false],
        [false, false, true],
    ];
    let none = [false; 3];
    assert_eq!(changed(&|_| {}), none);
    assert_eq!(changed(&|draft| draft.filters.clear()), filters);
    assert_eq!(
        changed(&|draft| draft.filters.push(Filter::default())),
        filters
    );
    assert_eq!(changed(&|draft| draft.replay_key.clear()), repeats);
    assert_eq!(changed(&|draft| draft.coalesce_window.push('9')), repeats);
    assert_eq!(changed(&|draft| draft.signed = false), signature);
    assert_eq!(changed(&|draft| draft.header.push('x')), signature);
    assert_eq!(changed(&|draft| draft.prefix.push('x')), signature);
    assert_eq!(
        changed(&|draft| draft.encoding = "base64".into()),
        signature
    );
    assert_eq!(changed(&|draft| draft.secret.push('s')), signature);
    // Written alike, though typed otherwise.
    assert_eq!(
        changed(&|draft| {
            draft.filters[0].path.push(' ');
            draft.replay_key.push(' ');
            draft.header = " ONE ".into();
            draft.secret.push(' ');
        }),
        none
    );
    // A secret for a signature that is not asked for goes nowhere, and neither does its header.
    let mut unsigned = Draft::read(&bare());
    unsigned.secret.push('s');
    unsigned.header.push('x');
    assert_eq!(unsigned.changed(), Parts::default());
}

#[test]
fn a_draft_takes_what_it_did_not_change_and_names_what_both_did() {
    // Nothing was changed here: all of it is the server's.
    let mut draft = Draft::read(&signed("one"));
    assert_eq!(draft.follow(&signed("two")), Parts::default());
    assert_eq!(draft.changed(), Parts::default());
    assert_eq!(draft.schedule().unwrap(), signed("two"));

    // Everything was, on both sides: it stays as typed, and is written so.
    let mine = |draft: &mut Draft| {
        draft.filters[0].value = "mine".into();
        draft.replay_key = "{{body.mine}}".into();
        draft.header = "mine".into();
        draft.prefix = "mine".into();
    };
    let mut draft = Draft::read(&signed("one"));
    mine(&mut draft);
    assert_eq!(draft.follow(&signed("two")), ALL);
    assert_eq!(draft.schedule().unwrap(), signed("mine"));
    // Both came to the same.
    let mut draft = Draft::read(&signed("one"));
    mine(&mut draft);
    assert_eq!(draft.follow(&signed("mine")), Parts::default());
    assert_eq!(draft.changed(), Parts::default());

    // What the server did not change is no clash.
    let mut draft = Draft::read(&signed("one"));
    mine(&mut draft);
    let mut live = signed("one");
    live["dedupe"] = json!({"replayKey": "{{body.two}}"});
    let repeats = Parts {
        repeats: true,
        ..Parts::default()
    };
    assert_eq!(draft.follow(&live), repeats);

    // The secret typed stays, for the signature as the user has it.
    let mut draft = Draft::read(&signed("one"));
    draft.secret.push('s');
    let signature = Parts {
        signature: true,
        ..Parts::default()
    };
    assert_eq!(draft.follow(&signed("two")), signature);
    let saved = draft.schedule().unwrap();
    assert_eq!(saved["signature"]["header"], "one");
    assert_eq!(saved["signature"]["secret"], "s");
    assert_eq!(saved["filters"], signed("two")["filters"]);
}

#[test]
fn a_draft_follows_a_task_into_and_out_of_what_it_cannot_read() {
    let strange = webhook(json!({"filters": {"any": []}, "dedupe": "always",
        "signature": {"scheme": "ed25519"}}));
    let mut draft = Draft::read(&signed("one"));
    draft.follow(&strange);
    assert_eq!(draft.unread, ALL);
    assert_eq!(draft.schedule().unwrap(), strange);
    draft.follow(&signed("two"));
    assert_eq!(draft.unread, Parts::default());
    assert_eq!(draft.schedule().unwrap(), signed("two"));

    // What the user had changed stays in the form, and replaces what cannot be read.
    let mut draft = Draft::read(&signed("one"));
    draft.filters[0].value = "mine".into();
    draft.replay_key = "{{body.mine}}".into();
    draft.header = "mine".into();
    draft.prefix = "mine".into();
    assert_eq!(draft.follow(&strange), ALL);
    assert_eq!(draft.schedule().unwrap(), signed("mine"));

    // It becomes another kind, then a webhook again.
    let daily = json!({"type": "fixed_time", "timeOfDay": "09:00"});
    let mut draft = Draft::read(&signed("one"));
    assert_eq!(draft.follow(&daily), Parts::default());
    assert!(!draft.signed && !draft.has_rules());
    draft.follow(&signed("two"));
    assert_eq!(draft.schedule().unwrap(), signed("two"));
}

fn delivery(more: Value) -> Value {
    let mut delivery = json!({"id": "d", "taskId": "t", "receivedAt": "2027-01-01T09:00:00.000Z",
        "method": "POST", "contentType": "application/json", "bodyBytes": 12,
        "outcome": "accepted", "signatureVerified": true, "missingFields": ["body.a"],
        "error": null});
    let fields = delivery.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    delivery
}

#[test]
fn deliveries_are_asked_for_whatever_became_of_them() {
    let list = json!({"id": "t", "acceptAnyOutcome": true});
    assert_eq!(deliveries_input("t"), list);
    let one = json!({"id": "t", "deliveryId": "d", "acceptAnyOutcome": true});
    assert_eq!(delivery_input("t", "d"), one);
}

#[test]
fn deliveries_say_what_became_of_them() {
    for (outcome, pending, label, tone) in [
        ("accepted", false, "Accepted", Tone::Good),
        ("accepted", true, "Opened window", Tone::Held),
        ("dispatch_failed", false, "Run failed", Tone::Bad),
        ("duplicate", false, "Duplicate", Tone::Held),
        ("coalesced", false, "Coalesced", Tone::Held),
        ("filtered", false, "Filtered", Tone::Plain),
        ("rejected_signature", false, "Bad signature", Tone::Bad),
        ("disabled", false, "Task paused", Tone::Held),
        ("rate_limited", false, "Rate limited", Tone::Held),
        ("expired", false, "Too old", Tone::Held),
        ("held_by_moon", false, "held by moon", Tone::Plain),
    ] {
        let answer = json!({"deliveries":
            [delivery(json!({"outcome": outcome, "pendingWindow": pending}))]});
        let read = Deliveries::read(&answer).unwrap();
        assert_eq!((read.list.len(), read.unread), (1, 0));
        assert_eq!(read.list[0].label(), label);
        assert_eq!(read.list[0].tone(), tone, "{outcome}");
        assert_eq!(read.list[0].filtered(), outcome == "filtered");
        assert_eq!(read.list[0].missing_fields, ["body.a"]);
    }
}

#[test]
fn deliveries_that_cannot_be_read_are_counted_and_a_bad_answer_is_said() {
    let answer = json!({"deliveries": [
        delivery(json!({})),
        {"id": "bare", "outcome": "filtered"},
        {"id": 4, "outcome": "accepted"},
        {"id": "no-outcome"},
        "nonsense",
    ]});
    let read = Deliveries::read(&answer).unwrap();
    assert_eq!((read.list.len(), read.unread), (2, 3));
    let bare = &read.list[1];
    assert_eq!((bare.method.as_str(), bare.body_bytes), ("", None));
    assert!(!bare.signature_verified && bare.missing_fields.is_empty());
    for bad in [Value::Null, json!({}), json!({"deliveries": {}}), json!([])] {
        assert_eq!(
            Deliveries::read(&bad).unwrap_err(),
            "The server's answer could not be read."
        );
        assert!(Delivery::read(&bad).is_err());
    }
}

/// The requests in `came`, the latest first: the minute each came in, and what more it has.
fn requests(came: &[(u32, Value)]) -> Deliveries {
    let list = came.iter().map(|(minute, more)| {
        let mut request = delivery(json!({"id": format!("at-{minute}"),
            "receivedAt": format!("2027-01-01T09:{minute:02}:00.000Z")}));
        let fields = request.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        request
    });
    Deliveries::read(&json!({"deliveries": list.collect::<Vec<_>>()})).unwrap()
}

#[test]
fn a_run_that_failed_is_told_of_the_last_request_accepted_before_it() {
    let list = requests(&[
        (9, json!({})),
        (7, json!({"pendingWindow": true})),
        (6, json!({"outcome": "filtered"})),
        (5, json!({"outcome": "dispatch_failed"})),
        (3, json!({})),
    ]);
    let run = |began: &str, status: &str| json!({"lastRunAt": began, "lastRunStatus": status, "lastRunError": "No such branch"});
    let at = |minute: u32| format!("2027-01-01T09:{minute:02}:00.000Z");
    let error = Some("No such branch");
    for (began, request) in [
        (10, Some("at-9")),
        (9, Some("at-9")),
        (8, Some("at-5")),
        (4, Some("at-3")),
        (2, None),
    ] {
        let task = run(&at(began), "failed");
        let failed = list.failed_run(&task);
        assert_eq!(failed, request.map(|request| (request, error)), "{began}");
    }
    // The clocks are compared, not their texts.
    let elsewhere = run("2027-01-01T11:04:00+02:00", "failed");
    assert_eq!(list.failed_run(&elsewhere), Some(("at-3", error)));

    for status in ["success", "running", "never", "moon"] {
        assert_eq!(list.failed_run(&run(&at(10), status)), None, "{status}");
    }
    for began in ["", "soon"] {
        assert_eq!(list.failed_run(&run(began, "failed")), None);
    }
    assert_eq!(list.failed_run(&Value::Null), None);
    // Failed, without a word of why.
    for silent in [Value::Null, json!(" ")] {
        let mut task = run(&at(10), "failed");
        task["lastRunError"] = silent;
        assert_eq!(list.failed_run(&task), Some(("at-9", None)));
    }
}

#[test]
fn a_prompt_as_long_as_the_log_keeps_is_told_from_a_shorter_one() {
    let full = |prompt: Value| {
        let whole = delivery(json!({"body": "", "renderedPrompt": prompt}));
        let read = Delivery::read(&json!({"delivery": whole}));
        read.ok().unwrap().prompt_full
    };
    let most = 64 * 1024;
    assert!(!full(Value::Null));
    assert!(!full(json!("a".repeat(most - 2))));
    assert!(full(json!("a".repeat(most))));
    // Characters of two units: one that would be cut in two is left out whole.
    assert!(full(json!(format!(
        "a{}",
        "\u{1f680}".repeat(most / 2 - 1)
    ))));
    assert!(!full(json!("\u{1f680}".repeat(most / 2 - 1))));
    // As the server counts, not in bytes.
    assert!(!full(json!("\u{e9}".repeat(most / 2))));
}

#[test]
fn a_delivery_shows_what_the_server_kept_of_it() {
    // In the alphabet's order: a build of `serde_json` keeps the order they came in, or sorts them.
    let whole = delivery(json!({
        "headers": {"authorization": "[redacted]", "x-event": "push", "x-odd": 4},
        "query": "token=[redacted]", "body": "{\"a\":", "bodyTruncated": true,
        "renderedPrompt": null, "error": ""}));
    let read = Delivery::read(&json!({"delivery": whole})).ok().unwrap();
    let headers = [
        ("authorization", "[redacted]"),
        ("x-event", "push"),
        ("x-odd", "4"),
    ];
    let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(read.headers, headers);
    assert_eq!(read.query, "token=[redacted]");
    assert!(read.body_truncated);
    assert_eq!((read.body.as_str(), read.prompt), ("{\"a\":", None));
    assert_eq!(
        (read.summary.body_bytes, read.summary.error),
        (Some(12), None)
    );
    // Without its body it is not a delivery.
    let bare = json!({"delivery": delivery(json!({}))});
    assert!(Delivery::read(&bare).is_err());
}
