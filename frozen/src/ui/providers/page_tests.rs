//! What the Providers page lists and saves for Grok Build, and for the agent it replaced.
use eframe::egui::{Key, Modifiers, Pos2, Vec2};
use serde_json::{Value, json};

use super::testing::{Client, RETIRED, retired};
use crate::protocol::Action;

fn codex() -> Value {
    json!({"instanceId": "codex", "driver": "codex", "enabled": true, "installed": true,
        "status": "ready", "auth": {"status": "authenticated"}, "models": []})
}

fn grok_build(enabled: bool) -> Value {
    json!({"instanceId": "cursor", "driver": "cursor", "displayName": "Grok Build",
        "enabled": enabled, "installed": true, "auth": {"status": "unknown"},
        "status": if enabled { "ready" } else { "disabled" },
        "models": [{"slug": "grok-build", "name": "Grok Build Fast"}],
        "usageLimits": {"needsUsageAccess": true}})
}

/// The instances saved since the last look: id and instance.
fn saved(client: &mut Client) -> Vec<(String, Value)> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            method: "server.updateSettings",
            payload,
            ..
        } => payload.get("providerInstanceMutation").cloned(),
        _ => None,
    });
    sent.map(|mutation| {
        assert_eq!(mutation["operation"], "upsert");
        let id = mutation["instanceId"].as_str().expect("an id").to_owned();
        (id, mutation["instance"].clone())
    })
    .collect()
}

/// Clicks the switch of the instance listed as `name`.
fn flip(client: &mut Client, name: &str) {
    let label = client.find(name).expect("the instance's row");
    client.click_at(label.left_top() + Vec2::new(192.0, 24.0));
}

#[test]
fn grok_build_is_off_until_it_is_turned_on() {
    let settings = json!({"providers": {"cursor": {"customModels": ["grok-next"]}}});
    let mut client = Client::new(settings, json!([codex(), grok_build(false)]), "codex");
    client.open_page("codex");
    client.assert_shows("Grok Build");
    client.assert_shows("Disabled");
    client.sent();
    flip(&mut client, "Grok Build");
    let instance = json!({"driver": "cursor", "enabled": true,
        "config": {"customModels": ["grok-next"]}});
    assert_eq!(saved(&mut client), [("cursor".to_owned(), instance)]);
}

#[test]
fn grok_build_shows_its_models_and_asks_for_its_usage() {
    let settings = json!({"providerInstances": {"cursor": {"driver": "cursor", "enabled": true}}});
    let mut client = Client::new(settings, json!([codex(), grok_build(true)]), "codex");
    client.open_page("cursor");
    client.assert_shows("Grok Build Fast");
    client.assert_shows("Usage access");
    client.assert_shows(
        "Asks Grok Build for your account's usage, using the API key you gave Pluto.",
    );
}

#[test]
fn the_client_names_itself_in_what_its_server_does() {
    let settings = json!({"providerInstances": {"opencode": {"driver": "opencode",
        "enabled": true}}});
    let mut client = Client::new(settings, json!([codex()]), "codex");
    client.open_page("opencode");
    client.assert_shows("Leave blank to let Pluto spawn the server when needed.");
}

/// Grok Build's page, with `environment` as the server holds its variables.
fn with_environment(environment: Value, provider: Value) -> Client {
    let instance = json!({"driver": "cursor", "enabled": true, "environment": environment});
    let settings = json!({"providerInstances": {"cursor": instance}});
    let mut client = Client::new(settings, json!([codex(), provider]), "codex");
    client.open_page("cursor");
    client.sent();
    client
}

/// The variables of the one instance saved since the last look.
fn saved_environment(client: &mut Client) -> Value {
    let mut saved = saved(client);
    // A field of the list may say twice that it was left.
    saved.dedup();
    assert_eq!(saved.len(), 1, "{saved:?}");
    saved.remove(0).1["environment"].clone()
}

#[test]
fn grok_build_s_key_has_a_field_of_its_own_and_is_never_shown() {
    let proxy = json!({"name": "PROXY", "value": "http://proxy.example", "sensitive": false});
    let stored = json!({"name": "CURSOR_API_KEY", "value": "", "sensitive": true,
        "valueRedacted": true});
    let uses_key = json!({"setup": {"canAuthenticate": false, "canInstall": false}});
    let mut provider = grok_build(true);
    provider["setup"] = uses_key["setup"].clone();

    let mut client = with_environment(json!([proxy]), grok_build(true));
    client.assert_shows("Grok Build API key");
    client.assert_shows("Optional. Overrides browser sign-in for this provider.");
    client.assert_hides("Grok Build account");
    client.click("Paste API key");
    client.paste(" k3y-value ");
    client.assert_hides("k3y-value");
    // Leaving the field saves it, beside what was there.
    client.click("Setup");
    let typed = json!({"name": "CURSOR_API_KEY", "value": "k3y-value", "sensitive": true});
    assert_eq!(saved_environment(&mut client), json!([proxy, typed]));

    // The server keeps the key and says only that it has one.
    let mut client = with_environment(json!([stored, proxy]), provider);
    client.assert_shows("Grok Build account");
    client.assert_shows(
        "Using CURSOR_API_KEY. Remove it from this provider's environment to use browser sign-in.",
    );
    client.assert_hides("Paste API key");
    client.assert_shows("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}");
    // The list below holds the others alone, and saving it keeps the key.
    client.assert_shows("PROXY");
    client.assert_hides("CURSOR_API_KEY");
    // After the name's end, where a click puts the cursor.
    let name = client.find("PROXY").expect("the variable's name");
    client.click_at(name.right_center() + Vec2::new(8.0, 0.0));
    client.paste("_URL");
    client.click("Setup");
    let renamed = json!({"name": "PROXY_URL", "value": "http://proxy.example",
        "sensitive": false});
    assert_eq!(saved_environment(&mut client), json!([stored, renamed]));

    let title = client.find("Grok Build API key").expect("the key's row");
    let field = client
        .find("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}")
        .expect("the key's field");
    // The button at the right of the field, which is 224 px wide.
    client.click_at(Pos2::new(field.left() + 230.0, title.center().y + 11.0));
    assert_eq!(saved_environment(&mut client), json!([renamed]));
}

const TYPED: &str = "k3y-value";
const EMPTY_KEY: &str = "Paste API key";
/// Ollama's own field, while it is empty.
const BRAVE_KEY: &str = "For Brave Search";
const DOTS: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
/// The answer to a save of Grok Build's instance.
const SAVE: &str = "settings:providerInstances:cursor";

/// The key once the server keeps it.
fn stored_key() -> Value {
    json!({"name": "CURSOR_API_KEY", "value": "", "sensitive": true, "valueRedacted": true})
}

/// Whether the client still has `text`, on screen or in the settings it holds.
fn holds(client: &Client, text: &str) -> bool {
    let app = client.harness.state();
    app.settings_edits.values().any(|edit| edit.contains(text))
        || app.secret_fields.holds(text)
        || app.env_drafts.values().any(|draft| draft.holds(text))
        || app.state.config.to_string().contains(text)
        || client.texts().iter().any(|(shown, _)| shown.contains(text))
}

/// Enters the field shown as `label`, undoes the last thing done there, and leaves it.
fn undo_in(client: &mut Client, label: &str) {
    client.click(label);
    client.press(Modifiers::COMMAND, Key::Z);
    client.click("Environment");
}

/// Ollama's page, whose key is in its configuration.
fn ollama(api_key: Value) -> Client {
    let provider = json!({"instanceId": "ollama", "driver": "ollama", "enabled": true,
        "installed": true, "status": "ready", "auth": {"status": "unknown"}, "models": []});
    let instance = json!({"driver": "ollama", "enabled": true, "config": {"braveApiKey": api_key}});
    let settings = json!({"providerInstances": {"ollama": instance}});
    let mut client = Client::new(settings, json!([codex(), provider]), "codex");
    client.open_page("ollama");
    client.sent();
    client
}

type Leave = fn(&mut Client);

/// The ways out of a field that do not go through another one.
const LEAVES: [(&str, Leave); 4] = [
    ("the page", |client| {
        client.press(Modifiers::NONE, Key::Escape)
    }),
    ("the instance", |client| client.open_page("codex")),
    ("the connection", |client| {
        client.disconnect();
        client.reconnect();
    }),
    ("the server", Client::change_server),
];

#[test]
fn a_key_half_typed_dies_with_its_page_instance_connection_and_server() {
    let grok = || with_environment(json!([]), grok_build(true));
    let pages: [(&str, &str, &dyn Fn() -> Client); 2] = [
        ("cursor", EMPTY_KEY, &grok),
        ("ollama", BRAVE_KEY, &|| ollama(json!(""))),
    ];
    for (instance, label, open) in pages {
        for (what, leave) in LEAVES {
            let mut client = open();
            client.type_in(label, TYPED);
            leave(&mut client);
            assert_eq!(saved(&mut client), [], "saved as {what} went");
            client.open_page(instance);
            client.assert_shows(label);
            undo_in(&mut client, label);
            assert_eq!(saved(&mut client), [], "it outlived {what}");
            assert!(!holds(&client, TYPED), "it outlived {what}");
        }
    }
}

#[test]
fn undoing_brings_back_no_key_that_was_sent_or_removed() {
    let mut client = with_environment(json!([]), grok_build(true));
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(saved(&mut client).len(), 1);
    client.answer(SAVE, Ok(Value::Null));
    client.settings(json!({"providerInstances": {"cursor": {"driver": "cursor",
        "enabled": true, "environment": [stored_key()]}}}));
    undo_in(&mut client, DOTS);
    assert_eq!(saved(&mut client), []);

    // Nor once it is removed.
    remove_key(&mut client);
    assert_eq!(saved(&mut client).len(), 1);
    client.answer(SAVE, Ok(Value::Null));
    client.settings(json!({"providerInstances": {"cursor": {"driver": "cursor",
        "enabled": true}}}));
    undo_in(&mut client, EMPTY_KEY);
    assert_eq!(saved(&mut client), []);

    let mut client = ollama(json!(""));
    client.type_in(BRAVE_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(
        saved(&mut client)[0].1["config"],
        json!({"braveApiKey": TYPED}),
        "the key itself goes to the server"
    );
    client.answer("settings:providerInstances:ollama", Ok(Value::Null));
    undo_in(&mut client, DOTS);
    assert_eq!(saved(&mut client), []);
    assert!(!holds(&client, TYPED));
}

/// Clicks the button at the right of the key's field, which is 224 px wide.
fn remove_key(client: &mut Client) {
    client.click_at(key_button(client));
}

fn key_button(client: &Client) -> Pos2 {
    let title = client.find("Grok Build API key").expect("the key's row");
    let field = client.find(DOTS).or_else(|| client.find(EMPTY_KEY));
    let field = field.expect("the key's field");
    Pos2::new(field.left() + 230.0, title.center().y + 11.0)
}

#[test]
fn a_key_shows_as_saved_only_once_the_server_has_it() {
    let environment = |key: Value| {
        json!({"providerInstances": {"cursor": {"driver": "cursor", "enabled": true,
        "environment": [key]}}})
    };
    let mut client = with_environment(json!([]), grok_build(true));
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(saved(&mut client).len(), 1);
    client.assert_hides(DOTS);
    assert!(!holds(&client, TYPED), "the settings keep the plain key");
    client.settings(environment(stored_key()));
    client.answer(SAVE, Ok(Value::Null));
    client.assert_shows(DOTS);

    // A new one that is refused: the first stays, and the refusal is said.
    let refusal = json!({"_tag": "Fail", "error": {"_tag": "ServerSettingsError",
        "detail": "The secret store is locked."}});
    client.type_in(DOTS, "another-k3y");
    client.press(Modifiers::NONE, Key::Enter);
    client.fail(SAVE, refusal.clone());
    client.assert_shows(DOTS);
    client.assert_shows("Could not update provider instance");
    client.assert_shows("The secret store is locked.");
    assert!(!holds(&client, "another-k3y"));

    // The first one refused: there is none.
    let mut client = with_environment(json!([]), grok_build(true));
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    client.fail(SAVE, refusal.clone());
    client.assert_shows("The secret store is locked.");
    client.assert_shows(EMPTY_KEY);
    client.assert_hides(DOTS);

    let mut client = ollama(json!(""));
    client.type_in(BRAVE_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    client.assert_hides(DOTS);
    assert!(!holds(&client, TYPED), "the settings keep the plain key");
    client.fail("settings:providerInstances:ollama", refusal);
    client.assert_shows("The secret store is locked.");
    client.assert_shows(BRAVE_KEY);
    client.assert_hides(DOTS);
}

#[test]
fn a_key_typed_or_sent_as_the_connection_drops_is_not_shown_as_saved() {
    // Without a connection, there is nowhere to send it.
    let mut client = with_environment(json!([]), grok_build(true));
    client.disconnect();
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    client.assert_hides(DOTS);
    client.reconnect();
    client.assert_shows(EMPTY_KEY);
    client.assert_hides(DOTS);
    assert!(!holds(&client, TYPED));

    // Sent, then the connection drops before the answer.
    let mut client = with_environment(json!([]), grok_build(true));
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(saved(&mut client).len(), 1);
    client.disconnect();
    client.assert_shows(EMPTY_KEY);
    client.assert_hides(DOTS);
    client.assert_shows(
        "The connection dropped before the server answered. Check the provider once it is back.",
    );
    // What the server says once it is back is what is shown.
    client.reconnect();
    client.settings(json!({"providerInstances": {"cursor": {"driver": "cursor",
        "enabled": true, "environment": [stored_key()]}}}));
    client.assert_shows(DOTS);
}

/// The server takes the mark of a kept secret at its word, even where it keeps none.
#[test]
fn a_change_made_while_the_key_is_on_its_way_carries_it() {
    let before = json!({"providerInstances": {"cursor": {"driver": "cursor", "enabled": true,
        "environment": []}}});
    let typed = json!([{"name": "CURSOR_API_KEY", "value": TYPED, "sensitive": true}]);
    let mut client = with_environment(json!([]), grok_build(true));
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(saved_environment(&mut client), typed);
    client.assert_shows("Saving\u{2026}");
    // A word about something else does not undo it here.
    client.settings(before);
    client.assert_shows("Saving\u{2026}");
    flip(&mut client, "Grok Build");
    let all = saved(&mut client);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].1["enabled"], false);
    assert_eq!(all[0].1["environment"][0]["value"], TYPED);
    assert!(!holds(&client, TYPED));
    // Refused both, nothing of them stays.
    let refusal = json!({"_tag": "Fail", "error": {"detail": "Read only."}});
    client.fail(SAVE, refusal.clone());
    client.assert_shows("Saving\u{2026}");
    client.fail(SAVE, refusal);
    client.assert_shows(EMPTY_KEY);
    let app = client.harness.state();
    let kept = &app.state.config["settings"]["providerInstances"]["cursor"];
    assert_eq!(
        *kept,
        json!({"driver": "cursor", "enabled": true, "environment": []})
    );

    // A variable of the list says the same.
    client.click("Add variable");
    client.type_in("VARIABLE_NAME", "TOKEN");
    client.type_in("value", TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    client.assert_shows("Saving\u{2026}");
    client.answer(SAVE, Ok(Value::Null));
    client.answer(SAVE, Ok(Value::Null));
    client.assert_shows("Stored secret, enter a new value to replace");
}

/// One click leaves the field and does something else: both are saved, whichever comes first.
#[test]
fn a_key_is_saved_beside_what_the_click_that_leaves_it_does() {
    let proxy = json!({"name": "PROXY", "value": "http://proxy.example", "sensitive": false});
    let clicks: [(&str, Leave); 3] = [
        ("the switch", |client| flip(client, "Grok Build")),
        ("a variable's button", |client| {
            let row = client.find("PROXY").expect("the variable");
            let title = client.find("Grok Build API key").expect("the key's row");
            // The X at the end of the row, under the one of the key.
            client.click_at(Pos2::new(title.left() + 623.0, row.center().y));
        }),
        ("the access", |client| {
            let title = client.find("Usage access").expect("the row");
            client.click_at(Pos2::new(title.left() + 616.0, title.center().y + 9.0));
        }),
    ];
    for (what, click) in clicks {
        let mut client = with_environment(json!([proxy]), grok_build(true));
        client.type_in(EMPTY_KEY, TYPED);
        click(&mut client);
        let all = saved(&mut client);
        assert_eq!(all.len(), 2, "{what}: {all:?}");
        let last = &all[1].1;
        let variables = last["environment"].as_array().expect("the variables");
        let key = variables.iter().find(|v| v["name"] == "CURSOR_API_KEY");
        assert_eq!(key.expect("the key")["value"], TYPED, "{what}");
        let done = match what {
            "the switch" => last["enabled"] == false,
            "the access" => last["usageAccess"].is_string(),
            _ => variables.len() == 1,
        };
        assert!(done, "{what}: {last}");
    }
}

#[test]
fn the_settings_that_answer_a_save_are_the_ones_shown() {
    let mut client = with_environment(json!([]), grok_build(true));
    client.type_in(EMPTY_KEY, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    let instance = json!({"driver": "cursor", "enabled": true});
    let settings = json!({"providerInstances": {"cursor": instance}});
    client.answer(SAVE, Ok(settings));
    client.assert_shows(EMPTY_KEY);
    client.assert_hides(DOTS);
}

#[test]
fn removing_the_key_wins_over_the_one_half_typed() {
    let proxy = json!({"name": "PROXY", "value": "http://proxy.example", "sensitive": false});
    let mut client = with_environment(json!([stored_key(), proxy]), grok_build(true));
    let button = key_button(&client);
    client.type_in(DOTS, "half-ty");
    client.click_at(button);
    let all = saved(&mut client);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].1["environment"], json!([proxy]));
    client.answer(SAVE, Ok(Value::Null));
    undo_in(&mut client, EMPTY_KEY);
    assert_eq!(saved(&mut client), []);

    // Alone, it leaves no variable at all.
    let mut client = with_environment(json!([stored_key()]), grok_build(true));
    remove_key(&mut client);
    let all = saved(&mut client);
    assert_eq!(
        all,
        [(
            "cursor".to_owned(),
            json!({"driver": "cursor", "enabled": true})
        )]
    );
    client.fail(
        SAVE,
        json!({"_tag": "Fail", "error": {"detail": "Read only."}}),
    );
    client.assert_shows(DOTS);
}

#[test]
fn a_variable_left_alone_is_sent_back_as_it_came() {
    let known = json!([
        {"name": "TOKEN", "value": {"source": "vault", "ref": "team/token"}, "sensitive": true},
        {"name": "OTHER", "value": "", "sensitive": true,
            "secret": {"provider": "vault", "reference": "team/other"}},
        {"name": "STORED", "value": "", "sensitive": true, "valueRedacted": true,
            "addedLater": {"by": "policy"}},
    ]);
    // What a later server could hold.
    let odd = json!([
        {"name": "dotted.name", "value": "odd", "sensitive": false},
        {"name": "BARE", "value": "x"},
        {"name": "ODD", "value": 4, "sensitive": "yes"},
        "not a variable",
    ]);
    for others in [known, odd] {
        let mut all = vec![json!({"name": "PROXY", "value": "http://proxy.example",
            "sensitive": false, "note": "for the office"})];
        all.extend(others.as_array().expect("a list").iter().cloned());
        let mut client = with_environment(json!(all), grok_build(true));
        let name = client.find("PROXY").expect("the variable's name");
        client.click_at(name.right_center() + Vec2::new(8.0, 0.0));
        client.paste("_URL");
        client.click("Setup");
        all[0]["name"] = "PROXY_URL".into();
        assert_eq!(saved_environment(&mut client), json!(all));
    }

    // Entered and left, a field changes nothing: the stored secret stays.
    let token = json!([{"name": "TOKEN", "value": "", "sensitive": true, "valueRedacted": true}]);
    let mut client = with_environment(token, grok_build(true));
    client.click("Stored secret, enter a new value to replace");
    client.click("Setup");
    assert_eq!(saved(&mut client), []);
}

/// What the client makes of a secret kept in another store, which it cannot show.
#[test]
fn a_secret_of_another_store_says_so_and_takes_a_new_value() {
    let hint = "Kept in another secret store, enter a new value to replace";
    for reference in [
        json!({"name": "TOKEN", "value": {"source": "vault", "ref": "team/token"},
            "sensitive": true}),
        json!({"name": "TOKEN", "value": "", "sensitive": true,
            "secret": {"provider": "vault", "reference": "team/token"}}),
    ] {
        let mut client = with_environment(json!([reference]), grok_build(true));
        client.type_in(hint, TYPED);
        client.click("Setup");
        let typed = json!([{"name": "TOKEN", "value": TYPED, "sensitive": true,
            "valueRedacted": false}]);
        assert_eq!(saved_environment(&mut client), typed);

        // As the key of Grok Build, it counts as set.
        let mut key = reference;
        key["name"] = "CURSOR_API_KEY".into();
        let client = with_environment(json!([key]), grok_build(true));
        client.assert_shows(DOTS);
    }
}

#[test]
fn a_secret_variable_half_typed_or_sent_is_not_kept() {
    let token = json!([{"name": "TOKEN", "value": "", "sensitive": true, "valueRedacted": true}]);
    let hint = "Stored secret, enter a new value to replace";
    for (what, leave) in LEAVES {
        let mut client = with_environment(token.clone(), grok_build(true));
        client.type_in(hint, TYPED);
        leave(&mut client);
        client.open_page("cursor");
        client.assert_shows(hint);
        undo_in(&mut client, hint);
        assert_eq!(saved(&mut client), [], "it outlived {what}");
    }
    let mut client = with_environment(token, grok_build(true));
    client.type_in(hint, TYPED);
    client.press(Modifiers::NONE, Key::Enter);
    let typed = json!([{"name": "TOKEN", "value": TYPED, "sensitive": true,
        "valueRedacted": false}]);
    assert_eq!(saved_environment(&mut client), typed);
    assert!(!holds(&client, TYPED), "the settings keep the plain value");
    client.assert_shows(hint);
    undo_in(&mut client, hint);
    assert_eq!(saved(&mut client), []);
}

#[test]
fn the_retired_agent_keeps_its_settings_and_cannot_be_turned_on() {
    let instance = json!({"driver": "grok", "enabled": true, "displayName": "Old Grok",
        "config": {"binaryPath": "/opt/grok", "customModels": ["mine"]},
        "somethingNewer": {"kept": true}});
    let settings = json!({"providerInstances": {"grok_work": instance}});
    let mut client = Client::new(settings, json!([codex(), retired("grok_work")]), "codex");
    client.open_page("grok_work");
    client.assert_shows("Old Grok");
    client.assert_shows("Disabled");
    client.assert_shows("Driver");
    client.assert_shows(RETIRED);
    client.assert_hides("Binary path");
    client.assert_hides("Models");
    client.sent();
    flip(&mut client, "Old Grok");
    assert_eq!(saved(&mut client), []);
    let kept = &client.harness.state().state.config["settings"]["providerInstances"]["grok_work"];
    assert_eq!(*kept, instance);
}

#[test]
fn an_older_server_that_runs_the_retired_agent_lists_it_as_running() {
    let settings = json!({"providers": {"grok": {"enabled": true, "binaryPath": "grok"}}});
    let running = json!({"instanceId": "grok", "driver": "grok", "enabled": true,
        "installed": true, "status": "ready", "auth": {"status": "unknown"}, "models": []});
    let mut client = Client::new(settings, json!([codex(), running]), "codex");
    client.open_page("codex");
    client.assert_shows("Grok Build (legacy ACP)");
    client.assert_shows("Available");
    // The settings it left behind list it no more once the server has retired it.
    client.providers(json!([codex()]));
    client.assert_hides("Grok Build (legacy ACP)");
}

#[test]
fn a_driver_this_client_does_not_know_says_so_and_is_kept() {
    let settings = json!({"providerInstances": {"later": {"driver": "someNewAgent"}}});
    let mut client = Client::new(settings, json!([codex()]), "codex");
    client.open_page("later");
    client.assert_shows("Driver");
    client.assert_shows(
        "This instance uses `someNewAgent`, which is not available in this build. Its configuration is preserved.",
    );
    client.assert_hides("Models");
    // One that the server runs is not said to be missing.
    let running = json!({"instanceId": "later", "driver": "someNewAgent", "enabled": true,
        "installed": true, "status": "ready", "auth": {"status": "unknown"},
        "models": [{"slug": "new", "name": "New model"}]});
    client.providers(json!([codex(), running]));
    client.assert_hides("Driver");
    client.assert_shows("New model");
}

#[test]
fn a_new_instance_can_be_grok_build_and_not_the_retired_agent() {
    let mut client = Client::new(json!({}), json!([codex()]), "codex");
    client.open_page("codex");
    client.harness.state_mut().open_add_instance();
    client.harness.run_steps(3);
    client.assert_shows("Grok Build");
    client.assert_hides("Grok");
    client.assert_hides("Grok Build (legacy ACP)");
}
