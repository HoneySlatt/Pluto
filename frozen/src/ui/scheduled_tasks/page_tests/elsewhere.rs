//! What becomes of an open form when its task changes on the server, or when the connection drops.

use super::*;

const CHANGED: &str = "This task changed on the server while the form was open.";

/// `task` once another device changed what `more` holds of it.
fn since(mut task: Value, more: Value) -> Value {
    let fields = task.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    task
}

fn save(client: &mut Client) -> Value {
    client.click("Save task");
    asked(client, SAVE).1
}

#[test]
fn a_save_keeps_what_changed_elsewhere_and_was_not_touched() {
    let mut client = page();
    edit(&mut client, "issues");
    let mut now = since(
        issues(),
        json!({"title": "Renamed on the phone", "prompt": "Another prompt", "enabled": false,
            "projectId": "q", "threadId": "t", "workspaceStrategy": {"type": "worktree",
                "baseRef": "dev", "startFromOrigin": false},
            "modelSelection": {"instanceId": "codex", "model": "gpt-5", "options": null},
            "runtimeMode": "approval-required", "interactionMode": "plan"}),
    );
    now["schedule"]["maxDeliveryAgeMinutes"] = json!(5);
    now["schedule"]["signature"] = json!({"header": "x-other", "encoding": "base64", "prefix": ""});
    now["schedule"]["filters"] = json!([]);
    list(&mut client, &[now.clone()]);
    assert!(client.shows("Yuna"), "the project stayed the old one");
    fill(&mut client, "Coalesce window", "60");
    // Changed again since.
    now["title"] = json!("Renamed twice");
    list(&mut client, &[now.clone()]);
    assert!(!client.mentions(CHANGED));
    let input = save(&mut client);
    for key in [
        "title",
        "prompt",
        "enabled",
        "projectId",
        "threadId",
        "workspaceStrategy",
        "modelSelection",
        "runtimeMode",
        "interactionMode",
    ] {
        assert_eq!(input[key], now[key], "{key}");
    }
    let schedule = json!({"type": "webhook", "maxDeliveryAgeMinutes": 5,
        "signature": {"header": "x-other", "encoding": "base64", "prefix": ""},
        "dedupe": {"replayKey": "{{headers.x-github-delivery}}", "coalesceWindowSeconds": 60}});
    assert_eq!(input["schedule"], schedule);
}

#[test]
fn the_older_kinds_follow_the_server_too() {
    for (first, then) in [
        (
            json!({"type": "fixed_time", "timeOfDay": "09:00"}),
            json!({"type": "fixed_time", "timeOfDay": "10:30", "weekdays": [1, 2]}),
        ),
        (
            json!({"type": "interval", "everyMs": 900_000}),
            json!({"type": "interval", "everyMs": 3_600_000}),
        ),
        (
            json!({"type": "once", "runAt": "2027-01-31T09:00:30+02:00"}),
            json!({"type": "once", "runAt": "2027-02-01T09:00:30+02:00"}),
        ),
        (
            json!({"type": "on_full_moon", "phase": 4}),
            json!({"type": "on_full_moon", "phase": 1}),
        ),
        // Another kind was chosen.
        (
            json!({"type": "fixed_time", "timeOfDay": "09:00"}),
            json!({"type": "interval", "everyMs": 3_600_000}),
        ),
    ] {
        let mut client = page_of(TALL, None, &[since(daily(), json!({"schedule": first}))]);
        edit(&mut client, "daily");
        fill(&mut client, "Name", "Mine");
        let now = json!({"schedule": then});
        list(&mut client, &[since(daily(), now)]);
        assert!(!client.mentions(CHANGED));
        let input = save(&mut client);
        assert_eq!(input["schedule"], then);
        assert_eq!(input["title"], "Mine");
    }
}

#[test]
fn what_both_changed_stays_the_users_and_is_named_before_the_save() {
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Name", "Mine");
    client.click_named("Remove filter 2");
    fill(&mut client, "Signature prefix", "v1=");
    let mut now = since(issues(), json!({"title": "Theirs", "prompt": "Theirs"}));
    now["schedule"]["filters"][1]["value"] = json!("pull_request");
    now["schedule"]["signature"]["header"] = json!("x-theirs");
    list(&mut client, &[now.clone()]);
    let said = format!("{CHANGED} Saving replaces its name, filters and signature with yours.");
    assert!(client.shows(&said), "{:?}", client.texts());
    // It is no difference any more once both say the same.
    fill(&mut client, "Name", "Theirs");
    assert!(client.mentions("Saving replaces its filters and signature with yours."));
    fill(&mut client, "Name", "Mine");
    assert!(client.shows(&said));
    let input = save(&mut client);
    assert_eq!(
        (&input["title"], &input["prompt"]),
        (&json!("Mine"), &json!("Theirs"))
    );
    let schedule = &input["schedule"];
    assert_eq!(schedule["filters"].as_array().unwrap().len(), 1);
    let signature = json!({"header": "x-hub-signature-256", "encoding": "hex", "prefix": "v1="});
    assert_eq!(schedule["signature"], signature);
    assert!(schedule.get("dedupe").is_none());
}

#[test]
fn a_kind_and_a_workspace_that_both_changed_are_named_too() {
    let mut client = page();
    edit(&mut client, "daily");
    client.click("Every interval");
    client.click_named("Workspace");
    client.click("Create a new worktree");
    fill(&mut client, "Base branch", "dev");
    let mut now = since(
        daily(),
        json!({"workspaceStrategy": {"type": "existing_worktree", "worktreePath": "/x"}}),
    );
    now["schedule"]["timeOfDay"] = json!("10:00");
    list(&mut client, &[now]);
    assert!(client.mentions("Saving replaces its workspace and schedule with yours."));
    let input = save(&mut client);
    let place = json!({"type": "worktree", "baseRef": "dev", "startFromOrigin": true});
    assert_eq!(input["workspaceStrategy"], place);
    assert_eq!(
        input["schedule"],
        json!({"type": "interval", "everyMs": 900_000})
    );

    // Each field of one kind goes alone.
    let place = |branch: &str, origin: bool| {
        json!({"workspaceStrategy":
            {"type": "worktree", "baseRef": branch, "startFromOrigin": origin}})
    };
    let mut client = page_of(TALL, None, &[since(daily(), place("main", true))]);
    edit(&mut client, "daily");
    fill(&mut client, "Base branch", "dev");
    fill(&mut client, "Run at", "11:00");
    let mut now = since(daily(), place("main", false));
    now["schedule"]["weekdays"] = json!([3]);
    list(&mut client, &[now.clone()]);
    assert!(!client.mentions(CHANGED));
    let input = save(&mut client);
    assert_eq!(
        input["workspaceStrategy"],
        place("dev", false)["workspaceStrategy"]
    );
    let schedule = json!({"type": "fixed_time", "timeOfDay": "11:00", "weekdays": [3]});
    assert_eq!(input["schedule"], schedule);
    // The other way round.
    let mut client = page_of(TALL, None, &[since(daily(), place("main", true))]);
    edit(&mut client, "daily");
    client.click_named("Start from origin");
    client.click("We");
    let mut now = since(daily(), place("dev", true));
    now["schedule"]["timeOfDay"] = json!("10:00");
    list(&mut client, &[now]);
    assert!(!client.mentions(CHANGED));
    let input = save(&mut client);
    assert_eq!(
        input["workspaceStrategy"],
        place("dev", false)["workspaceStrategy"]
    );
    let schedule = json!({"type": "fixed_time", "timeOfDay": "10:00",
        "weekdays": [0, 1, 2, 4, 5, 6]});
    assert_eq!(input["schedule"], schedule);
}

#[test]
fn a_task_that_became_a_webhook_elsewhere_stays_one_or_says_what_a_save_ends() {
    let mut hooked = since(daily(), json!({"schedule": issues()["schedule"]}));
    hooked["webhook"] = endpoint("other");
    let ends = "Saving ends this task's webhook URL, its secret and its filters.";
    // Nothing of the schedule was touched: the form is the webhook's.
    let mut client = page();
    edit(&mut client, "daily");
    fill(&mut client, "Name", "Mine");
    list(&mut client, &[hooked.clone()]);
    assert!(client.has_named("Copy the webhook URL") && !client.mentions(ends));
    assert_eq!(draft(&mut client).webhook.filters.len(), 2);
    assert_eq!(save(&mut client)["schedule"]["type"], "webhook");
    // The time was: it stays, and the warning is the live task's.
    let mut client = page();
    edit(&mut client, "daily");
    fill(&mut client, "Run at", "10:00");
    list(&mut client, &[hooked]);
    assert!(client.mentions(ends), "{:?}", client.texts());
    assert!(client.mentions("Saving replaces its schedule with yours."));
    assert_eq!(save(&mut client)["schedule"]["type"], "fixed_time");
}

#[test]
fn a_webhook_that_became_a_daily_task_elsewhere_ends_nothing_twice() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("Every interval");
    let mut now = since(issues(), json!({"schedule": daily()["schedule"]}));
    now.as_object_mut().unwrap().remove("webhook");
    assert!(client.mentions("Saving ends this task's webhook URL"));
    list(&mut client, &[now.clone()]);
    assert!(!client.mentions("Saving ends this task's webhook URL"));
    // What was typed of the webhook is kept whole, and becomes another one.
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Filter 1 path", "body.kind");
    fill(&mut client, "Signature secret", "hunter2");
    list(&mut client, &[now]);
    assert!(client.mentions("Saving replaces its schedule with yours."));
    assert!(client.shows("The URL appears after you save. Edit the task again to copy it."));
    let schedule = &save(&mut client)["schedule"];
    assert_eq!(schedule["signature"]["secret"], "hunter2");
    assert_eq!(schedule["filters"].as_array().unwrap().len(), 2);
    assert_eq!(schedule["filters"][0]["path"], "body.kind");
    let keys = json!({"replayKey": "{{headers.x-github-delivery}}"});
    assert_eq!(schedule["dedupe"], keys);
}

#[test]
fn what_the_form_saved_itself_is_no_change_made_elsewhere() {
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Name", " Triage ");
    fill(&mut client, "Signature header", "X-Mine");
    fill(&mut client, "Filter 1 value", "opened,edited");
    client.click("Save task");
    let (key, input) = asked(&mut client, SAVE);
    let mut saved = since(issues(), json!({"title": input["title"]}));
    let filters = &input["schedule"]["filters"];
    assert_eq!(filters[0]["value"], json!(["opened", "edited"]));
    saved["schedule"]["filters"] = filters.clone();
    // The server spells a header in small letters.
    saved["schedule"]["signature"]["header"] = json!("x-mine");
    // The list comes before the answer, which does not.
    list(&mut client, &[saved.clone()]);
    assert!(!client.mentions(CHANGED));
    client.answer(&key, Err(NO_RECEIPT));
    assert!(client.mentions("What you asked may have been done"));
    list(&mut client, &[saved]);
    assert!(!client.mentions(CHANGED), "{:?}", client.texts());
    // A new secret is never in the list: the form cannot see that it is the one it sends.
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Signature header", "X-Mine");
    fill(&mut client, "Signature secret", "hunter2");
    client.click("Save task");
    asked(&mut client, SAVE);
    let mut saved = issues();
    saved["schedule"]["signature"]["header"] = json!("x-mine");
    list(&mut client, &[saved]);
    assert!(!client.mentions(CHANGED), "{:?}", client.texts());
}

#[test]
fn a_secret_that_a_dropped_connection_takes_is_asked_for_again() {
    let again = "Type it again before you save.";
    // Before a save, during one, and once the answer to one is given up, as the client does first.
    for step in 0..3 {
        let mut client = page();
        edit(&mut client, "issues");
        fill(&mut client, "Signature secret", "hunter2");
        if step > 0 {
            client.click("Save task");
            let (key, _) = asked(&mut client, SAVE);
            if step > 1 {
                client.answer(&key, Err(NO_RECEIPT));
            }
        }
        assert!(!client.mentions(again));
        client.lose_connection();
        assert!(draft(&mut client).webhook.secret.is_empty());
        assert!(client.mentions(again), "{step}: {:?}", client.texts());
        let unsure = client.mentions("What you asked may have been done");
        assert_eq!(unsure, step > 0, "{step}");
        client.reconnect();
        list(&mut client, &[issues()]);
        assert!(client.mentions(again));
        assert!(!client.shows("Unchanged"), "{step}: as if it were stored");
        client.click("Save task");
        assert_eq!(client.sent(), [], "{step}: saved without the secret");
        fill(&mut client, "Signature secret", "hunter3");
        assert!(!client.mentions(again));
        let input = save(&mut client);
        assert_eq!(input["schedule"]["signature"]["secret"], "hunter3");
    }
    // It is of no use to a task that is no longer signed.
    let mut client = page();
    edit(&mut client, "issues");
    fill(&mut client, "Signature secret", "hunter2");
    client.lose_connection();
    client.reconnect();
    list(&mut client, &[issues()]);
    client.click("Every interval");
    assert!(!client.mentions(again) && usable(&client, "Save task"));
    client.click("On webhook");
    assert!(client.mentions(again) && !usable(&client, "Save task"));
    client.click_named("Require signature");
    assert!(!client.mentions(again));
    assert_eq!(save(&mut client)["schedule"]["signature"], Value::Null);
}

#[test]
fn a_question_goes_with_its_reason() {
    let rotating = "Rotate this webhook URL?";
    let mut client = page();
    edit(&mut client, "issues");
    client.click_named("Rotate the webhook URL");
    client.lose_connection();
    assert!(!client.shows(rotating));
    client.reconnect();
    assert!(!client.shows(rotating) && editing(&mut client));
    // Another device made it a daily task, or deleted it.
    let mut turned = since(issues(), json!({"schedule": daily()["schedule"]}));
    turned.as_object_mut().unwrap().remove("webhook");
    for now in [vec![turned], vec![]] {
        list(&mut client, &[issues()]);
        client.press(Key::Escape);
        edit(&mut client, "issues");
        client.click_named("Rotate the webhook URL");
        assert!(client.shows(rotating));
        list(&mut client, &now);
        assert!(!client.shows(rotating), "{now:?}");
    }
    // The organization refuses these tasks since.
    list(&mut client, &[issues()]);
    client.press(Key::Escape);
    edit(&mut client, "issues");
    client.click_named("Rotate the webhook URL");
    assert!(client.shows(rotating));
    let policy = json!({"organization": "Acme", "limits": {"webhookTasks": false}});
    configure(&mut client, json!({}), policy);
    assert!(!client.shows(rotating));
    assert_eq!(client.sent(), []);
}

#[test]
fn a_form_is_held_while_its_save_is_on_its_way() {
    let mut client = page();
    edit(&mut client, "issues");
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    for name in ["Name", "Prompt", "Filter 1 value", "Signature secret"] {
        client.click_named(name);
        client.type_text("typed after");
    }
    client.click("Every interval");
    client.click_named("Enabled");
    client.click_named("Remove filter 1");
    for name in ["Name", "Project", "Enabled", "Add filter"] {
        assert!(!usable(&client, name), "{name}");
    }
    client.answer(&key, Err("Unknown project."));
    // It is as it was sent, and free again.
    client.click("Save task");
    let (_, input) = asked(&mut client, SAVE);
    assert_eq!(input["title"], "Triage new issues");
    assert_eq!(input["prompt"], "Triage {{body.issue.title}}");
    assert_eq!(input["enabled"], true);
    assert_eq!(input["schedule"]["type"], "webhook");
    assert!(input["schedule"].get("filters").is_none());
    assert!(input["schedule"]["signature"].get("secret").is_none());
}

#[test]
fn a_task_cannot_be_saved_over_a_list_that_failed() {
    let mut client = page();
    edit(&mut client, "issues");
    client.answer(STREAM, Err("The stream ended."));
    assert!(client.shows("Could not load scheduled tasks."));
    client.click("Save task");
    assert_eq!(client.sent(), []);
    assert!(editing(&mut client));
}
