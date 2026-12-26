//! A project's action, edited in the window: the saved one is the base of what is sent.

use super::*;

/// An action that another client made, with a field that no client knows yet.
fn clean_up() -> Value {
    json!({"id": "clean", "name": "Clean up", "command": "docker compose down", "icon": "play",
        "runOnWorktreeCreate": false, "runOnSettle": true, "stopOnSettle": true,
        "colour": "green"})
}

fn with_actions(actions: Value) -> Client {
    let mut settings = settings();
    settings["projectSettingsOverrides"] = json!({"p": {"defaultProjectScripts": actions}});
    let threads = vec![thread("fix the menu", 31, json!({}))];
    Client::with(Vec2::new(1440.0, 1000.0), settings, capabilities(), threads)
}

/// The project's actions as saved after `edit` in the editor of `action`.
fn saved(client: &mut Client, action: &Value, edit: impl Fn(&mut Client)) -> Value {
    client.app().open_action_editor("p", Some(action));
    client.harness.run_steps(3);
    edit(client);
    client.click("Save changes");
    let (_, patch) = client.patch();
    patch["projectSettingsOverrides"]["p"]["defaultProjectScripts"].clone()
}

#[test]
fn an_action_keeps_what_its_editor_does_not_show() {
    let mut client = with_actions(json!([clean_up()]));
    let mut renamed = clean_up();
    renamed["name"] = json!("Tidy");
    let saved = saved(&mut client, &clean_up(), |client| {
        client.fill("Clean up", "Tidy");
    });
    assert_eq!(saved, json!([renamed]));
}

/// It is not the header's button, and is still one of its menu's.
#[test]
fn an_action_for_the_settling_alone_is_in_the_headers_menu() {
    let mut client = with_actions(json!([clean_up()]));
    client.app().select_thread(Some("fix the menu".into()));
    client.harness.run_steps(3);
    assert!(!client.shows("Clean up"), "one click away");
    client.click("Actions");
    assert!(client.shows("Clean up"));
    assert!(client.shows("Add action"));
}

/// What the editor shows and the user took away goes, the rest of the action stays.
#[test]
fn what_the_editor_takes_away_goes() {
    let mut action = clean_up();
    action["runOnWorktreeCreate"] = json!(true);
    action["async"] = json!(false);
    action["previewUrl"] = json!("http://localhost:4000");
    action["autoOpenPreview"] = json!(true);
    let mut client = with_actions(json!([action.clone()]));
    let saved = saved(&mut client, &action, |client| {
        client.fill("http://localhost:4000", "");
        client.click_named("Run automatically on worktree creation");
    });
    assert_eq!(saved, json!([clean_up()]));
}

/// Another client changed the action while the editor was open: what the form does not show is the
/// newer one's.
#[test]
fn an_action_changed_elsewhere_meanwhile_keeps_the_newer_fields() {
    let mut client = with_actions(json!([clean_up()]));
    let mut newer = clean_up();
    newer["runOnSettle"] = json!(false);
    newer["colour"] = json!("blue");
    let mut settings = settings();
    settings["projectSettingsOverrides"] = json!({"p": {"defaultProjectScripts": [newer.clone()]}});
    let saved = saved(&mut client, &clean_up(), |client| {
        client.settings_become(&settings);
    });
    assert_eq!(saved, json!([newer]));
}
