//! The model's effort, where the server names no default: OpenCode's models of DeepSeek, say.

use super::*;

/// A new thread on a model whose efforts are `efforts`, none of them the default.
fn draft_with(efforts: Value) -> Desk {
    let mut desk = Desk::new();
    let config = &mut desk.app().state.config;
    config["providers"] = json!([
        {"instanceId": "opencode", "driver": "opencode", "displayName": "OpenCode", "enabled": true,
            "installed": true, "status": "ready", "auth": {"status": "authenticated"},
            "models": [{"slug": "deepseek/deepseek-flash", "name": "DeepSeek Flash",
                "capabilities": {"optionDescriptors": [{"id": "variant", "label": "Reasoning",
                    "type": "select", "options": efforts}]}}]},
    ]);
    config["settings"] = json!({"defaultModelSelection":
        {"instanceId": "opencode", "model": "deepseek/deepseek-flash"}});
    desk.app().start_draft(Some("p".into()));
    desk.steps(3);
    desk.sent();
    desk
}

#[test]
fn an_effort_without_a_default_is_chosen_and_sent() {
    let mut desk =
        draft_with(json!([{"id": "low", "label": "Low"}, {"id": "max", "label": "Max"}]));
    assert!(desk.shows("Reasoning"), "{:?}", desk.texts());
    desk.click("Reasoning");
    desk.click("Max");
    assert!(desk.shows("Max"), "{:?}", desk.texts());
    desk.send("a task");
    let requests = desk.requests();
    let launch = requests.iter().find(|(key, ..)| key.starts_with("launch:"));
    let sent = &launch.expect("a launch").2["modelSelection"];
    assert_eq!(sent["options"], json!({"variant": "max"}), "{sent}");
}

/// Nothing is chosen for the owner, and a model with no effort offers none.
#[test]
fn no_effort_is_sent_unless_chosen() {
    let mut desk = draft_with(json!([{"id": "low", "label": "Low"}]));
    desk.send("a task");
    let requests = desk.requests();
    let launch = requests.iter().find(|(key, ..)| key.starts_with("launch:"));
    let sent = &launch.expect("a launch").2["modelSelection"];
    assert!(
        sent.get("options")
            .is_none_or(|o| o.is_null() || *o == json!([])),
        "{sent}"
    );
    assert!(!draft_with(json!([])).shows("Reasoning"));
}
