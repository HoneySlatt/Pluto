//! The fallback model: a new thread starts on it while its default model has no usage left, and a
//! thread that its limit stopped resumes with it on a click.

use super::side_by_side::list;
use super::side_chats::two_composers::{TURNS, box_of, of, text_of, two_with};
use super::work_locally::toasts;
use super::*;
use crate::model::ModelSelection;

const LATER: &str = "2099-12-24T18:00:00.000Z";

fn agents() -> Value {
    json!([
        {"instanceId": "codex", "driver": "codex", "displayName": "Codex", "enabled": true,
            "installed": true, "status": "ready", "auth": {"status": "authenticated"},
            "models": [{"slug": "gpt", "name": "GPT"}],
            "usageLimits": {"windows": [
                {"id": "primary", "kind": "session", "usedPercent": 100, "resetsAt": LATER}]}},
        {"instanceId": "work", "driver": "claudeAgent", "displayName": "Claude", "enabled": true,
            "installed": true, "status": "ready", "auth": {"status": "authenticated"},
            "models": [{"slug": "opus", "name": "Opus"}],
            "usageLimits": {"windows": [{"id": "five_hour", "kind": "session", "usedPercent": 1}]}},
    ])
}

fn settings() -> Value {
    json!({"defaultModelSelection": {"instanceId": "codex", "model": "gpt"},
        "fallbackModelSelection": fallback()})
}

fn fallback() -> Value {
    json!({"instanceId": "work", "model": "opus", "options": [{"id": "effort", "value": "high"}]})
}

fn configured(desk: &mut Desk) {
    let config = &mut desk.app().state.config;
    config["providers"] = agents();
    config["settings"] = settings();
}

/// A new thread of the project, whose default model has no usage left.
fn draft() -> Desk {
    let mut desk = Desk::new();
    configured(&mut desk);
    desk.app().start_draft(Some("p".into()));
    desk.steps(3);
    desk.sent();
    desk
}

fn chosen(desk: &mut Desk, draft: bool) -> ModelSelection {
    desk.app().composer_model_selection(draft)
}

fn launch(desk: &mut Desk) -> Value {
    let requests = desk.requests();
    let launch = requests
        .into_iter()
        .find(|(key, ..)| key.starts_with("launch:"));
    launch.expect("a launch").2
}

#[test]
fn a_new_thread_starts_on_the_fallback_and_says_so() {
    let mut desk = draft();
    assert!(desk.shows("Using Opus"), "{:?}", desk.texts());
    assert!(desk.shows("Codex is out of usage · resets"));
    desk.send("a task");
    let sent = launch(&mut desk);
    assert_eq!(sent["modelSelection"], fallback(), "{sent}");
}

/// "Use GPT" picks the default for this draft, and starts nothing.
#[test]
fn the_default_is_one_click_away() {
    let mut desk = draft();
    desk.click("Use GPT");
    assert!(!desk.shows("Using Opus"));
    assert_eq!(chosen(&mut desk, true).model, "gpt");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    desk.send("a task");
    assert_eq!(launch(&mut desk)["modelSelection"]["model"], "gpt");
    // The next draft starts as the owner configured it.
    desk.app().start_draft(Some("p".into()));
    desk.steps(3);
    assert_eq!(chosen(&mut desk, true).model, "opus");
}

/// The setting and the state of both agents, and the model that the draft starts on.
#[test]
fn the_default_stays_unless_the_fallback_can_run() {
    type Change = fn(&mut Value);
    let cases: [(&str, Change); 14] = [
        ("none", |c| {
            c["settings"]["fallbackModelSelection"] = json!(null)
        }),
        ("an older server", |c| {
            let settings = c["settings"].as_object_mut().expect("settings");
            settings.remove("fallbackModelSelection");
        }),
        ("malformed", |c| {
            c["settings"]["fallbackModelSelection"] = json!("opus")
        }),
        ("no model", |c| {
            c["settings"]["fallbackModelSelection"]["model"] = json!("")
        }),
        ("an unknown agent", |c| {
            c["settings"]["fallbackModelSelection"]["instanceId"] = json!("gone")
        }),
        ("off", |c| c["providers"][1]["enabled"] = json!(false)),
        ("not installed", |c| {
            c["providers"][1]["installed"] = json!(false)
        }),
        ("signed out", |c| {
            c["providers"][1]["auth"]["status"] = json!("unauthenticated")
        }),
        ("unavailable", |c| {
            c["providers"][1]["availability"] = json!("unavailable")
        }),
        ("limited too", |c| {
            c["providers"][1]["usageLimits"]["windows"][0]["usedPercent"] = json!(100)
        }),
        ("refused by the project", |c| {
            c["settings"]["projectSettingsOverrides"] =
                json!({"p": {"providerInstances": {"work": {"enabled": false}}}})
        }),
        ("not limited", |c| {
            c["providers"][0]["usageLimits"]["windows"][0]["usedPercent"] = json!(99)
        }),
        ("reset since", |c| {
            c["providers"][0]["usageLimits"]["windows"][0]["resetsAt"] =
                json!("2026-01-01T00:00:00.000Z")
        }),
        ("limits not read", |c| {
            c["providers"][0]["usageLimits"] = json!({"unavailable": {"reason": "probeFailed"}})
        }),
    ];
    for (name, change) in cases {
        let mut desk = draft();
        change(&mut desk.app().state.config);
        desk.steps(2);
        assert_eq!(chosen(&mut desk, true).model, "gpt", "{name}");
        assert!(!desk.shows("Using"), "{name}");
    }
}

/// Without a default model, the last one picked decides, limited or not; before any pick, the first
/// one of the first agent.
#[test]
fn a_model_someone_picked_is_kept() {
    let mut desk = draft();
    desk.app().state.config["settings"]["defaultModelSelection"] = json!(null);
    desk.steps(2);
    assert_eq!(chosen(&mut desk, true).model, "opus");
    let picked = ModelSelection {
        instance_id: "codex".into(),
        model: "gpt".into(),
        options: None,
    };
    let sticky = crate::ui::pickers::StickyModel {
        by_provider: [("codex".to_owned(), picked.clone())].into(),
        active: Some("codex".into()),
    };
    desk.app().sticky_models.insert("code".into(), sticky);
    desk.steps(2);
    assert_eq!(chosen(&mut desk, true).model, "gpt");
    assert!(!desk.shows("Using"));

    let mut desk = draft();
    desk.app().use_model(true, picked.clone());
    desk.steps(2);
    assert_eq!(chosen(&mut desk, true).model, "gpt");
    assert!(!desk.shows("Using"));

    // Several models picked at once are the draft's own.
    let mut desk = draft();
    let key = desk.app().draft_key.clone();
    let other = serde_json::from_value(fallback()).expect("a model");
    desk.app().fanout.insert(key, vec![picked, other]);
    desk.steps(2);
    assert!(!desk.shows("Using"));
}

/// A new chat, in a chat space whose default model has no usage left. Its models have an effort.
fn chat() -> Desk {
    let mut desk = Desk::new();
    configured(&mut desk);
    let config = &mut desk.app().state.config;
    config["scratchWorkspaceRoot"] = json!("/fixture/scratch");
    with_efforts(config);
    let space = &mut desk.app().state.projects[0];
    space.workspace_root = "/fixture/chats".into();
    space.default_model_selection = Some(json!({"instanceId": "codex", "model": "gpt"}));
    desk.app().start_draft(Some("p".into()));
    desk.steps(3);
    desk.sent();
    desk
}

fn with_efforts(config: &mut Value) {
    let effort = json!({"optionDescriptors": [{"id": "effort", "label": "Reasoning",
        "type": "select", "options": [{"id": "low", "label": "Low", "isDefault": true},
            {"id": "high", "label": "High"}, {"id": "max", "label": "Max"}]}]});
    for agent in [0, 1] {
        config["providers"][agent]["models"][0]["capabilities"] = effort.clone();
    }
}

/// Sends the draft: the model it starts on, and the models that its space takes for default.
fn started(desk: &mut Desk) -> (Value, Vec<Value>) {
    desk.send("hello");
    let (mut launched, mut defaults) = (None, Vec::new());
    for action in desk.sent() {
        match action {
            Action::Request {
                method: "projects.mutate",
                payload,
                ..
            } => defaults.push(payload["defaultModelSelection"].clone()),
            Action::Request { key, payload, .. } if key.starts_with("launch:") => {
                launched = Some(payload["modelSelection"].clone());
            }
            _ => {}
        }
    }
    (launched.expect("a launch"), defaults)
}

fn effort(level: &str) -> Value {
    json!({"instanceId": "work", "model": "opus", "options": [{"id": "effort", "value": level}]})
}

/// The next chat asks the default model again, once its plan has room.
#[test]
fn a_chat_on_the_fallback_keeps_the_default_of_its_space() {
    let mut desk = chat();
    assert!(desk.shows("Using Opus"));
    assert_eq!(started(&mut desk), (fallback(), vec![]));
    assert!(desk.app().sticky_models.is_empty());

    // Its effort changed, the model is still not a choice.
    let mut desk = chat();
    desk.app().step_effort(true);
    desk.steps(2);
    assert!(desk.shows("Using Opus"));
    assert_eq!(started(&mut desk), (effort("max"), vec![]));
    assert!(desk.app().sticky_models.is_empty());
    // It was changed for that chat alone.
    desk.app().start_draft(Some("p".into()));
    desk.steps(2);
    let next = serde_json::to_value(chosen(&mut desk, true)).expect("a model");
    assert_eq!(next["options"], fallback()["options"]);

    // With room again, the options of the fallback are not the default's.
    let mut desk = chat();
    desk.app().step_effort(true);
    desk.app().state.config["providers"][0]["usageLimits"] = json!({});
    desk.steps(2);
    assert_eq!(chosen(&mut desk, true).model, "gpt");
}

/// Picked by hand, the same model is a choice as any other.
#[test]
fn the_fallback_someone_picks_becomes_the_default_of_the_space() {
    let mut desk = chat();
    desk.app().open_menu = Some("model-picker".into());
    desk.app().picker_provider = Some("work".into());
    desk.steps(3);
    desk.click("Opus");
    desk.steps(2);
    assert!(!desk.shows("Using Opus"));
    let (launched, defaults) = started(&mut desk);
    assert_eq!(launched["model"], "opus");
    assert_eq!(defaults, [launched]);
    let sticky = &desk.app().sticky_models["chat"];
    assert_eq!(sticky.active.as_deref(), Some("work"));
}

/// A thread that runs on the fallback: a change of its effort is not a pick of its model.
#[test]
fn the_effort_of_a_thread_on_the_fallback_picks_no_model() {
    let mut desk = Desk::new();
    configured(&mut desk);
    with_efforts(&mut desk.app().state.config);
    let mut thread = row("a");
    thread["modelSelection"] = fallback();
    list(&mut desk, thread);
    desk.app().step_effort(true);
    let model = |desk: &mut Desk| serde_json::to_value(chosen(desk, false)).expect("a model");
    assert_eq!(model(&mut desk), effort("max"));
    assert!(desk.app().sticky_models.is_empty());

    // Once it is the last model picked, its effort is remembered with it.
    let picked = crate::ui::pickers::StickyModel {
        by_provider: [("work".to_owned(), chosen(&mut desk, false))].into(),
        active: Some("work".into()),
    };
    desk.app().sticky_models.insert("code".into(), picked);
    desk.app().step_effort(false);
    let remembered = &desk.app().sticky_models["code"].by_provider["work"];
    let remembered = serde_json::to_value(remembered).expect("a model");
    assert_eq!(remembered, effort("high"));

    // The effort of any other model is, as in T3.
    let mut desk = Desk::new();
    configured(&mut desk);
    with_efforts(&mut desk.app().state.config);
    desk.app().step_effort(true);
    let sticky = &desk.app().sticky_models["code"];
    assert_eq!(sticky.active.as_deref(), Some("codex"));
}

/// A second model added to a draft on the fallback, then taken out, leaves it as it started.
#[test]
fn several_models_tried_and_left_pick_nothing() {
    let mut desk = draft();
    let gpt = ModelSelection {
        instance_id: "codex".into(),
        model: "gpt".into(),
        options: None,
    };
    let current = chosen(&mut desk, true);
    desk.app().toggle_fanout(gpt.clone(), &current);
    desk.app().toggle_fanout(gpt.clone(), &current);
    desk.steps(2);
    assert!(desk.shows("Using Opus"));
    assert!(desk.app().sticky_models.is_empty());
    // The other one kept instead is a choice.
    desk.app().toggle_fanout(gpt, &current);
    desk.app().toggle_fanout(current.clone(), &current);
    desk.steps(2);
    assert_eq!(chosen(&mut desk, true).model, "gpt");
    let sticky = &desk.app().sticky_models["code"];
    assert_eq!(sticky.active.as_deref(), Some("codex"));
}

#[test]
fn a_dismissed_notice_is_until_the_next_window() {
    let mut desk = draft();
    let texts = desk.texts();
    let button = texts.iter().find(|(text, _)| text == "Use GPT");
    let button = button.expect("the button shows").1;
    desk.click_at(button.right_center() + egui::vec2(8.0 + 2.0 + 12.0, 0.0));
    assert!(!desk.shows("Using Opus"));
    assert_eq!(chosen(&mut desk, true).model, "opus");
    let windows = &mut desk.app().state.config["providers"][0]["usageLimits"]["windows"];
    windows[0]["resetsAt"] = json!("2099-12-25T18:00:00.000Z");
    desk.steps(2);
    assert!(desk.shows("Using Opus"));
}

/// The row of a thread that its limit stopped.
fn stopped() -> Value {
    json!({"latestRunId": "r1", "status": "failed", "lastError": "Limit reached",
        "lastErrorClass": "usage_limit", "usageLimitResetAt": LATER,
        "latestRunCompletedAt": AT, "providerInstanceId": "codex"})
}

/// Its content, in which the server can hand it to another agent.
fn failed_run(thread: &str) -> Value {
    json!({"runs": [{"id": "r1", "threadId": thread, "ordinal": 1, "status": "failed",
            "requestedAt": AT, "completedAt": AT, "rootNodeId": "n"}],
        "turnItems": [{"id": "e", "threadId": thread, "runId": "r1", "nodeId": "n", "type": "error",
            "ordinal": 1, "status": "failed", "updatedAt": AT,
            "failure": {"class": "usage_limit", "message": "Limit reached"}}],
        "providerSessions": [{"id": "ps", "status": "ready", "providerInstanceId": "codex",
            "capabilities": {"sessions": {"supportsProviderSwitchingViaHandoff": true}}}]})
}

/// Both threads on screen, each stopped by its limit.
fn both_stopped() -> Desk {
    let mut desk = two_with(stopped(), failed_run);
    configured(&mut desk);
    desk.steps(3);
    desk.sent();
    desk
}

const RESUME: &str = "Resume with Opus";

fn click_in(desk: &mut Desk, thread: &str, label: &str) {
    let composer = box_of(desk, thread);
    let texts = desk.texts();
    let mut buttons = texts.iter().filter(|(text, at)| {
        text == label && at.center().x > composer.left() && at.center().x < composer.right()
    });
    let button = buttons.next().unwrap_or_else(|| {
        panic!("{label} is not over {thread}'s composer: {texts:?}");
    });
    desk.click_at(button.1.center());
}

#[test]
fn a_stopped_thread_resumes_with_the_fallback_on_a_click() {
    for (thread, other) in TURNS {
        let mut desk = both_stopped();
        for each in [thread, other] {
            of(&mut desk, each, |app| {
                app.composer = format!("words in {}", app.selected.clone().unwrap_or_default())
            });
        }
        desk.steps(3);
        assert_eq!(
            desk.commands(),
            [] as [Value; 0],
            "nothing starts by itself"
        );
        click_in(&mut desk, thread, RESUME);
        let sent = desk.commands_of("message.dispatch");
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0]["threadId"], thread);
        assert_eq!(sent[0]["modelSelection"], fallback());
        assert_eq!(sent[0]["manualContinuationOfRunId"], "r1");
        assert_eq!(
            sent[0]["dispatchMode"],
            json!({"type": "start_immediately"})
        );
        assert_eq!(text_of(&mut desk, thread), format!("words in {thread}"));
        let model = |desk: &mut Desk, id| of(desk, id, |app| app.composer_model_selection(false));
        assert_eq!(model(&mut desk, thread).model, "opus");
        assert_eq!(model(&mut desk, other).model, "gpt");
        // The model of new threads is as it was.
        assert!(desk.app().sticky_models.is_empty());

        desk.answer(&sent[0], Some("This thread can no longer be resumed."));
        let titles = toasts(&mut desk);
        assert_eq!(titles, ["This thread can no longer be resumed."]);
    }
}

/// Where the button would lead nowhere, it is not there.
#[test]
fn it_is_offered_only_where_the_thread_can_go_on() {
    type Change = fn(&mut Desk);
    let cases: [(&str, Change); 6] = [
        ("an older server", |desk| {
            let settings = desk.app().state.config["settings"].as_object_mut();
            settings.expect("settings").remove("fallbackModelSelection");
        }),
        ("its agent keeps it", |desk| {
            let mut fields = failed_run("a");
            fields["providerSessions"][0]["capabilities"] = json!({});
            desk.open("a", fields);
        }),
        ("another run since", |desk| {
            let mut fields = failed_run("a");
            fields["runs"].as_array_mut().expect("runs").push(
                json!({"id": "r2", "threadId": "a", "ordinal": 2, "status": "completed",
                    "requestedAt": AT, "completedAt": "2026-12-24T11:00:00.000Z"}),
            );
            desk.open("a", fields);
        }),
        ("only its queue waits", |desk| {
            let mut fields = failed_run("a");
            let runs = fields["runs"].as_array_mut().expect("runs");
            runs.push(
                json!({"id": "r2", "threadId": "a", "ordinal": 2, "status": "completed",
                "requestedAt": AT, "completedAt": "2026-12-24T11:00:00.000Z"}),
            );
            runs.push(
                json!({"id": "r3", "threadId": "a", "ordinal": 3, "status": "queued",
                "requestedAt": AT, "queueHeld": true, "queuePosition": 1}),
            );
            desk.open("a", fields);
            assert!(desk.app().can_resume());
        }),
        ("limited too", |desk| {
            let providers = &mut desk.app().state.config["providers"];
            providers[1]["usageLimits"]["windows"][0]["usedPercent"] = json!(100);
        }),
        ("already chosen", |desk| {
            let chosen = serde_json::from_value(fallback()).expect("a model");
            desk.app().use_model(false, chosen);
        }),
    ];
    let mut desk = alone();
    assert!(desk.shows("Usage limit reached") && desk.shows(RESUME));
    for (name, change) in cases {
        desk = alone();
        change(&mut desk);
        desk.steps(3);
        assert!(desk.shows("Usage limit reached"), "{name}");
        assert!(!desk.shows(RESUME), "{name}");
    }
    // The same agent needs no hand over.
    desk = alone();
    let mut fields = failed_run("a");
    fields["providerSessions"][0]["capabilities"] = json!({});
    desk.open("a", fields);
    desk.app().state.config["providers"][1]["driver"] = json!("codex");
    desk.steps(3);
    assert!(desk.shows(RESUME));
}

/// The thread `a`, stopped by its limit.
fn alone() -> Desk {
    let mut desk = Desk::new();
    let mut thread = row("a");
    for (key, value) in stopped().as_object().expect("fields") {
        thread[key] = value.clone();
    }
    list(&mut desk, thread);
    desk.open("a", failed_run("a"));
    configured(&mut desk);
    desk.steps(3);
    desk
}

/// In a small window the buttons take the lines under the title: all are whole and can be pressed.
#[test]
fn the_buttons_wrap_where_the_window_is_narrow() {
    let mut desk = alone();
    let place = |desk: &Desk, label: &str| {
        let texts = desk.texts();
        let found = texts.iter().find(|(text, _)| text == label);
        found
            .unwrap_or_else(|| panic!("{label} is not whole: {texts:?}"))
            .1
    };
    let labels = ["Resume at reset", "Snooze until reset", RESUME];
    let title = place(&desk, "Usage limit reached");
    for label in labels {
        let below = place(&desk, label).center().y - title.center().y;
        assert!(below.abs() < 4.0, "{label} is beside the title: {below}");
    }
    for width in [720.0, 360.0] {
        desk.harness.set_size(egui::vec2(width, 800.0));
        desk.steps(4);
        let title = place(&desk, "Usage limit reached");
        let composer = desk.app().composer_rect.expect("a composer");
        for label in labels {
            let at = place(&desk, label);
            assert!(at.left() > 0.0 && at.right() < width, "{label} at {width}");
            assert!(at.bottom() <= composer.top(), "{label} at {width}");
            assert!(!at.intersects(title), "{label} at {width}");
        }
    }
    desk.commands();
    desk.click(RESUME);
    assert_eq!(desk.commands_of("message.dispatch").len(), 1);
}

fn patches(desk: &mut Desk) -> Vec<Value> {
    let requests = desk.requests().into_iter();
    let patches = requests.filter(|(_, method, _)| *method == "server.updateSettings");
    patches.map(|(_, _, payload)| payload).collect()
}

#[test]
fn the_setting_is_picked_and_taken_back() {
    let mut desk = Desk::new();
    configured(&mut desk);
    desk.app().state.config["settings"]["fallbackModelSelection"] = json!(null);
    desk.app().open_settings_page(0);
    desk.steps(4);
    assert!(desk.shows("Fallback model"));
    desk.sent();
    desk.click("None");
    desk.steps(2);
    // The picker opens on the default model's agent; the other one is on its rail.
    desk.app().picker_provider = Some("work".into());
    desk.steps(3);
    desk.click("Opus");
    let patch =
        json!({"patch": {"fallbackModelSelection": {"instanceId": "work", "model": "opus"}}});
    assert_eq!(patches(&mut desk), [patch]);
    desk.steps(2);
    let reset = crate::ui::settings::RowAction::Reset;
    desk.app().apply_general("fallback-model", reset);
    let patch = json!({"patch": {"fallbackModelSelection": null}});
    assert_eq!(patches(&mut desk), [patch]);

    // A project has none of its own.
    desk.app().settings_scope.project = Some("p".into());
    desk.steps(3);
    assert!(!desk.shows("Fallback model"));
    desk.app().settings_scope.project = None;
    // An older server has none at all.
    let settings = desk.app().state.config["settings"].as_object_mut();
    settings.expect("settings").remove("fallbackModelSelection");
    desk.steps(3);
    assert!(!desk.shows("Fallback model") && desk.shows("Permissions"));
    assert!(desk.app().search_settings("fallback model").is_empty());
}
