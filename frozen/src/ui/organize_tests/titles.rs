//! The new title that the user asked for, once the server is done with it.

use super::*;

const AT: &str = "2026-12-01T10:40:00.000Z";

fn client(threads: &[&str]) -> Client {
    let mut capabilities = capabilities();
    capabilities["threadTitleRegeneration"] = json!(true);
    let rows = threads.iter().map(|id| thread(id, 1, json!({})));
    let size = Vec2::new(1440.0, 1000.0);
    Client::with(size, settings(), capabilities, rows.collect())
}

/// Asks for it in the menu of `thread`; the command, which the server takes as its event 5.
fn ask(client: &mut Client, thread: &str) -> String {
    client.menu(thread);
    client.click("Regenerate title");
    let commands = client.commands();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(commands[0]["regenerateTitle"], true);
    let id = commands[0]["commandId"].as_str().expect("an id").to_owned();
    accept(client, &id);
    id
}

fn accept(client: &mut Client, command: &str) {
    let route = Route::Command(command.to_owned());
    client.receive(Event::Data(route, json!({"sequence": 5})));
}

/// The server lists `id` with `fields`, as its event `sequence`.
fn list(client: &mut Client, sequence: u32, id: &str, fields: Value) {
    let event = json!({"kind": "thread.updated", "sequence": sequence, "location": "active",
        "thread": thread(id, 1, fields)});
    client.receive(Event::Data(Route::Shell, event));
}

fn works(command: &str) -> Value {
    json!({"titleRegeneration": {"requestId": command, "startedAt": AT}})
}

fn is_over(command: &str, outcome: Value) -> Value {
    let mut last = json!({"requestId": command, "completedAt": AT});
    for (key, value) in outcome.as_object().expect("an outcome") {
        last[key] = value.clone();
    }
    json!({"titleRegeneration": null, "lastTitleRegeneration": last})
}

#[test]
fn a_title_that_could_not_be_made_again_says_so() {
    for (outcome, told) in [
        (
            json!({"status": "failed", "message": "No quota left."}),
            Some(("Failed to regenerate thread title", "No quota left.")),
        ),
        (
            json!({"status": "failed"}),
            Some((
                "Failed to regenerate thread title",
                "Title generation failed.",
            )),
        ),
        (
            json!({"status": "unchanged"}),
            Some(("Title kept", "The current title already fits this thread.")),
        ),
        (json!({"status": "regenerated"}), None),
        (json!({"status": "something later"}), None),
    ] {
        let mut client = client(&["t"]);
        let command = ask(&mut client, "t");
        list(&mut client, 5, "t", works(&command));
        assert_eq!(client.toasts(), Vec::<String>::new(), "on its way");
        let over = is_over(&command, outcome.clone());
        list(&mut client, 6, "t", over.clone());
        let title: Vec<&str> = told.iter().map(|(title, _)| *title).collect();
        assert_eq!(client.toasts(), title, "{outcome}");
        if let Some((_, why)) = told {
            assert!(client.shows(why), "{why}: {:?}", client.texts());
        }
        // The server says it again with whatever changes later.
        list(&mut client, 7, "t", over);
        assert_eq!(client.toasts(), title, "told once");
    }
}

/// One of another client's, one that the server forgot, and the older server, which never says how
/// it ended.
#[test]
fn nothing_is_told_of_a_title_that_nobody_here_asked_for_or_that_has_no_outcome() {
    let failed = json!({"status": "failed"});
    let mut other = client(&["t"]);
    list(&mut other, 5, "t", is_over("elsewhere", failed.clone()));
    assert_eq!(other.toasts(), Vec::<String>::new());

    let mut client = client(&["t"]);
    let command = ask(&mut client, "t");
    list(&mut client, 5, "t", works(&command));
    list(&mut client, 6, "t", json!({"titleRegeneration": null}));
    // Nobody waits for it any more.
    list(&mut client, 7, "t", is_over(&command, failed));
    assert_eq!(client.toasts(), Vec::<String>::new());
}

/// The list may tell the end before the command is answered.
#[test]
fn an_outcome_that_comes_before_the_answer_is_told_all_the_same() {
    let mut client = client(&["t"]);
    client.menu("t");
    client.click("Regenerate title");
    let command = client.commands()[0]["commandId"]
        .as_str()
        .expect("an id")
        .to_owned();
    // Another event, from before the server took the command.
    list(&mut client, 2, "t", json!({}));
    list(
        &mut client,
        6,
        "t",
        is_over(&command, json!({"status": "failed"})),
    );
    accept(&mut client, &command);
    assert_eq!(client.toasts(), ["Failed to regenerate thread title"]);
}

#[test]
fn the_titles_of_a_selection_are_told_together() {
    let mut client = client(&["a", "b", "c"]);
    client.select(&["a", "b", "c"]);
    client.menu("b");
    client.click("Regenerate titles (3)");
    let commands = client.commands();
    let mut commands: Vec<(String, String)> = commands
        .iter()
        .map(|one| {
            let text = |key: &str| one[key].as_str().expect("a text").to_owned();
            (text("threadId"), text("commandId"))
        })
        .collect();
    commands.sort();
    for (number, (thread, command)) in commands.iter().enumerate() {
        list(&mut client, 5 + number as u32, thread, works(command));
        accept(&mut client, command);
    }
    let outcomes = [
        json!({"status": "failed", "message": "No quota left."}),
        json!({"status": "regenerated"}),
        json!({"status": "failed", "message": "Later."}),
    ];
    for (number, ((thread, command), outcome)) in commands.iter().zip(outcomes).enumerate() {
        assert_eq!(client.toasts(), Vec::<String>::new());
        list(
            &mut client,
            8 + number as u32,
            thread,
            is_over(command, outcome),
        );
    }
    assert_eq!(
        client.toasts(),
        ["Failed to regenerate 2 of 3 thread titles"]
    );
    assert!(client.shows("No quota left."), "{:?}", client.texts());
}
