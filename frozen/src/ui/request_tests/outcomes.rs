//! What is left of an agent's request once it ended: a row that says how.

use super::*;

/// The texts that name the outcome of a request.
fn rows(scene: &Scene) -> Vec<String> {
    let shown = scene.texts().into_iter().map(|(text, _)| text);
    shown.filter(|text| text.contains(" · ")).collect()
}

fn ended(mut item: Value, field: &str, status: &str) -> Value {
    item[field] = json!(status);
    item["status"] = json!("completed");
    item
}

#[test]
fn an_answered_request_says_how_it_ended() {
    let mut scene = Scene::new(json!([link("pending")]), json!([]));
    // It waits: its card is enough.
    assert_eq!(rows(&scene), Vec::<String>::new());
    let name = "Link https://studio.example:3773";
    for (status, end) in [
        ("declined", "Declined"),
        ("cancelled", "Request ended"),
        ("expired-for-good", "Unknown status"),
    ] {
        let item = ended(link(status), "linkStatus", status);
        scene.update("turn-item.updated", item);
        assert_eq!(rows(&scene), [format!("{name} · {end}")]);
        assert!(!scene.shows("Codex asks"));
    }
    let mut linked = ended(link("linked"), "linkStatus", "linked");
    linked["linkedLabel"] = json!("Studio");
    linked["linkedAccess"] = json!("full-access");
    scene.update("turn-item.updated", linked);
    assert_eq!(rows(&scene), ["Linked Studio · Full access"]);

    let moved = json!({"label": "Studio", "handoffStatus": "accepted", "acceptedLabel": "Studio"});
    let moved = ended(item("handoff_request", moved), "handoffStatus", "accepted");
    let scene = Scene::new(json!([moved]), json!([]));
    assert_eq!(rows(&scene), ["Move this thread · Accepted for Studio"]);
}

/// A fork brings the request of the thread it left, which answers it.
#[test]
fn a_request_of_another_thread_is_answered_there() {
    let mut asked = link("pending");
    asked["threadId"] = json!("other");
    let scene = Scene::new(json!([asked]), json!([]));
    let row = "Link https://studio.example:3773 · Waiting for an answer in the original thread";
    assert_eq!(rows(&scene), [row]);
    assert!(!scene.shows("Decline"));
    assert!(scene.requests().is_empty());
}

/// Whatever the server puts in it, the row of a secret holds its name and its end.
#[test]
fn the_row_of_a_secret_never_shows_it() {
    for (status, end) in [
        ("saved", "Saved securely and kept private"),
        ("declined", "Declined"),
        ("cancelled", "Request ended"),
        ("rotated", "Unknown status"),
    ] {
        let mut item = ended(secret(json!({})), "secretStatus", status);
        for field in ["value", "reference", "secretReference", "message", "title"] {
            item[field] = json!("op://vault/hunter-2");
        }
        item["values"] = json!({"PASSWORD": "hunter-2"});
        let scene = Scene::new(json!([item]), json!([]));
        assert_eq!(rows(&scene), [format!("Mail account · {end}")]);
        assert!(!scene.shows("hunter-2") && !scene.shows("op://"));
    }
}

/// The rows stay when the turn they belong to folds, as the linked resources do.
#[test]
fn the_rows_outlive_the_turn() {
    let of_run = |mut item: Value, id: &str, order: u32| {
        item["id"] = json!(id);
        item["runId"] = json!("run");
        item["ordinal"] = json!(order);
        item["status"] = json!("completed");
        item["completedAt"] = json!(AT);
        item
    };
    let said = |kind: &str, text: &str| {
        item(
            kind,
            json!({"messageId": text, "text": text, "title": null}),
        )
    };
    let command = item("command_execution", json!({"input": "make all"}));
    let declined = ended(link("declined"), "linkStatus", "declined");
    let items = json!([
        of_run(said("user_message", "Link the studio"), "m1", 1),
        of_run(command, "c", 2),
        of_run(declined, "l", 3),
        of_run(said("assistant_message", "It was declined."), "m2", 4),
    ]);
    let mut scene = Scene::new(json!([]), json!([]));
    scene.show("t", items, json!([]));
    let row = "Link https://studio.example:3773 · Declined";
    assert_eq!(rows(&scene), [row], "{:?}", scene.texts());
    assert!(!scene.shows("make all"), "{:?}", scene.texts());
}
