//! The model picker without the pointer.

use eframe::egui::{Event, Key, Modifiers, Rect, Shape, Vec2};
use serde_json::{Value, json};

use super::highlight_fill;
use crate::ui::settings_parts::testing::Client;

fn model(slug: &str, legacy: bool) -> Value {
    json!({"slug": slug, "name": slug.to_uppercase(), "isLegacy": legacy})
}

fn provider(id: &str, status: &str, models: Vec<Value>) -> Value {
    json!({"instanceId": id, "driver": id, "displayName": id, "enabled": true, "installed": true,
        "status": status, "auth": {"status": "authenticated"}, "models": models})
}

fn providers() -> Value {
    let old = [model("old-1", true), model("old-2", true)];
    let codex = ["gpt-1", "gpt-2", "gpt-3"].map(|slug| model(slug, false));
    json!([
        provider("codex", "ready", codex.into_iter().chain(old).collect()),
        provider("cursor", "error", vec![model("grok-1", false)]),
        provider(
            "claudeAgent",
            "ready",
            vec![model("opus", false), model("haiku", false)]
        ),
    ])
}

/// The picker of a thread on `gpt-2`, open.
fn open(providers: &Value) -> Client {
    let mut client = Client::new("", Vec2::new(1200.0, 900.0), None);
    list(&mut client, providers);
    client.app().select_thread(Some("a".into()));
    client.steps(3);
    client.app().open_menu = Some("model-picker".into());
    client.steps(3);
    client
}

fn list(client: &mut Client, providers: &Value) {
    let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": providers,
        "environment": {"environmentId": "e", "label": "Workshop"}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": [{"id": "a", "projectId": "p", "title": "A thread",
            "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
            "modelSelection": {"instanceId": "codex", "model": "gpt-2"}}]}});
    let app = client.app();
    app.load_offline(&config, &shell).expect("the shell loads");
    client.steps(2);
}

/// The name on the one row that is highlighted, which shows whole.
#[track_caller]
fn highlighted(client: &Client) -> String {
    let shapes = &client.harness.output().shapes;
    let rows = shapes.iter().filter_map(|clipped| match &clipped.shape {
        Shape::Rect(shape) if shape.fill == highlight_fill() && shape.rect.height() == 45.0 => {
            Some((shape.rect, clipped.clip_rect))
        }
        _ => None,
    });
    let rows: Vec<(Rect, Rect)> = rows.collect();
    let [(row, clip)] = rows[..] else {
        panic!("{rows:?}")
    };
    assert!(clip.expand(1.0).contains_rect(row), "{row:?} in {clip:?}");
    let texts = client.texts();
    let of_row = |(_, rect): &&(String, Rect)| {
        row.contains(rect.center()) && (rect.left() - row.left() - 8.0).abs() < 1.0
    };
    let name = texts.iter().find(of_row);
    name.expect("the row's name").0.clone()
}

#[track_caller]
fn walk(client: &mut Client, key: Key, count: usize) -> Vec<String> {
    let step = |_| {
        client.press(key);
        highlighted(client)
    };
    (0..count).map(step).collect()
}

/// Presses `key`, which then repeats, and lets go of it: Space is a character as well.
fn hold(client: &mut Client, key: Key) {
    for (pressed, repeat) in [(true, false), (true, true), (true, true), (false, false)] {
        client.harness.event(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        });
        if pressed && key == Key::Space {
            client.harness.event(Event::Text(" ".into()));
        }
        client.steps(2);
    }
}

fn chosen(client: &mut Client) -> (String, String) {
    let selection = client.app().composer_model_selection(false);
    (selection.instance_id, selection.model)
}

fn is_open(client: &mut Client) -> bool {
    client.app().open_menu.as_deref() == Some("model-picker")
}

#[test]
fn the_arrows_go_through_the_models_and_enter_picks_one() {
    let mut client = open(&providers());
    assert_eq!(highlighted(&client), "GPT-2", "the model in use");
    let down = walk(&mut client, Key::ArrowDown, 4);
    assert_eq!(down, ["GPT-3", "Legacy models", "GPT-1", "GPT-2"]);
    let up = walk(&mut client, Key::ArrowUp, 3);
    assert_eq!(up, ["GPT-1", "Legacy models", "GPT-3"]);
    client.press(Key::Enter);
    assert!(!is_open(&mut client));
    assert_eq!(chosen(&mut client), ("codex".into(), "gpt-3".into()));
    // It begins again on the model in use.
    client.app().open_menu = Some("model-picker".into());
    client.steps(3);
    assert_eq!(highlighted(&client), "GPT-3");
    client.press(Key::Escape);
    assert!(!is_open(&mut client));
    assert_eq!(chosen(&mut client).1, "gpt-3");
}

#[test]
fn enter_unfolds_the_older_models_without_picking_one_while_it_is_held() {
    let mut client = open(&providers());
    walk(&mut client, Key::ArrowDown, 2);
    hold(&mut client, Key::Enter);
    assert!(is_open(&mut client) && client.shows("OLD-2"));
    assert_eq!(highlighted(&client), "Legacy models");
    assert_eq!(walk(&mut client, Key::ArrowUp, 1), ["OLD-2"]);
    client.press(Key::Enter);
    assert_eq!(chosen(&mut client).1, "old-2");
}

#[test]
fn the_highlight_stays_on_its_model_when_the_list_changes() {
    let mut client = open(&providers());
    walk(&mut client, Key::ArrowDown, 1);
    let mut changed = providers();
    let models = changed[0]["models"].as_array_mut().expect("the models");
    models.insert(0, model("gpt-0", false));
    list(&mut client, &changed);
    assert_eq!(highlighted(&client), "GPT-3");
    client.press(Key::Enter);
    assert_eq!(chosen(&mut client).1, "gpt-3");
    // One that left gives way to the model in use.
    let mut client = open(&providers());
    walk(&mut client, Key::ArrowDown, 1);
    changed[0]["models"]
        .as_array_mut()
        .expect("the models")
        .remove(3);
    list(&mut client, &changed);
    assert_eq!(highlighted(&client), "GPT-2");
}

#[test]
fn a_search_highlights_its_first_match_among_every_provider() {
    let mut client = open(&providers());
    client.type_text("op");
    assert_eq!(highlighted(&client), "OPUS");
    client.press(Key::Backspace);
    assert_eq!(
        highlighted(&client),
        "OLD-1",
        "an older model is not folded away"
    );
    assert_eq!(walk(&mut client, Key::ArrowDown, 2), ["OLD-2", "OPUS"]);
    client.type_text("ld");
    assert_eq!(highlighted(&client), "OLD-1", "a new search begins again");
    // The text's own keys stay the text's.
    client.press(Key::ArrowLeft);
    client.type_text("x");
    assert_eq!(client.app().picker_query, "olxd");
    client.press(Key::Enter);
    assert!(is_open(&mut client), "nothing matches: nothing is picked");
    assert_eq!(chosen(&mut client).1, "gpt-2");
}

#[test]
fn the_rail_is_reached_from_the_search_and_gives_the_keyboard_back() {
    for shift_tab in [false, true] {
        let mut client = open(&providers());
        match shift_tab {
            true => client
                .harness
                .key_press_modifiers(Modifiers::SHIFT, Key::Tab),
            false => client.harness.key_press(Key::ArrowLeft),
        }
        client.steps(2);
        assert_eq!(client.focused().as_deref(), Some("codex"));
        client.ring();
        // The one that is not ready cannot be chosen: it is passed over.
        client.press(Key::ArrowDown);
        assert_eq!(client.focused().as_deref(), Some("claudeAgent"));
        client.press(Key::ArrowDown);
        assert_eq!(client.focused().as_deref(), Some("Favorites"));
        client.press(Key::ArrowUp);
        client.type_text("z");
        assert_eq!(
            client.app().picker_query,
            "",
            "it has the keyboard, not the search"
        );
        hold(&mut client, Key::Enter);
        assert!(is_open(&mut client), "the same press picks no model");
        assert_eq!(highlighted(&client), "OPUS");
        client.type_text("ha");
        assert_eq!(highlighted(&client), "HAIKU");
        client.press(Key::Enter);
        assert_eq!(chosen(&mut client), ("claudeAgent".into(), "haiku".into()));
    }
    let mut client = open(&providers());
    client.press(Key::ArrowLeft);
    // From the lowest one too, which has a model beside it.
    client.press(Key::ArrowDown);
    assert_eq!(client.focused().as_deref(), Some("claudeAgent"));
    client.press(Key::ArrowRight);
    client.type_text("gpt-1");
    assert_eq!(client.app().picker_query, "gpt-1");
}

#[test]
fn a_press_on_the_rail_is_nothing_to_the_search_that_follows() {
    // The provider in use, then another: the first changes nothing in the list.
    for steps in 0..2 {
        for key in [Key::Space, Key::Enter] {
            let mut client = open(&providers());
            client.press(Key::ArrowLeft);
            for _ in 0..steps {
                client.press(Key::ArrowDown);
            }
            hold(&mut client, key);
            assert!(is_open(&mut client), "{key:?}, {steps} down");
            assert_eq!(client.app().picker_query, "", "{key:?}, {steps} down");
            assert_eq!(highlighted(&client), ["GPT-2", "OPUS"][steps]);
            // The search has the keyboard, and its spaces.
            client.type_text("a");
            hold(&mut client, Key::Space);
            client.type_text("b");
            assert_eq!(client.app().picker_query, "a   b");
        }
    }
    // The press that opened the picker is not a word either.
    let mut client = open(&providers());
    client.press(Key::Escape);
    client.app().open_menu = Some("model-picker".into());
    hold(&mut client, Key::Space);
    assert_eq!(client.app().picker_query, "");
}

#[test]
fn a_long_list_scrolls_to_the_highlight() {
    let models: Vec<Value> = (0..40)
        .map(|i| model(&format!("m-{i:02}"), false))
        .collect();
    let mut client = open(&json!([provider("codex", "ready", models)]));
    for i in 1..40 {
        client.press(Key::ArrowDown);
        client.steps(2);
        assert_eq!(highlighted(&client), format!("M-{i:02}"));
    }
    client.press(Key::ArrowDown);
    client.steps(2);
    assert_eq!(highlighted(&client), "M-00");
}

#[test]
fn a_favorite_is_kept_from_the_keyboard() {
    let mut client = open(&providers());
    client.press(Key::Tab);
    assert_eq!(client.focused().as_deref(), Some("Add to favorites"));
    client.ring();
    client.press(Key::Space);
    assert!(client.app().favorite_models.contains("codex/gpt-1"));
    assert!(is_open(&mut client));
    assert_eq!(client.app().picker_query, "");
}

#[test]
fn shift_enter_adds_a_model_to_a_new_thread() {
    let mut client = open(&providers());
    client.app().start_draft(Some("p".into()));
    client.app().state.config["environment"]["capabilities"]["requiredWorktreeBootstrap"] =
        json!(true);
    client.steps(2);
    client.app().open_menu = Some("model-picker".into());
    client.steps(3);
    let before = client.app().composer_model_selection(true).model;
    client.press(Key::ArrowDown);
    client
        .harness
        .key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    client.steps(2);
    assert!(is_open(&mut client));
    let models = client.app().fanout_models(true).expect("two models");
    assert_eq!(models.len(), 2, "{before} and another");
}
