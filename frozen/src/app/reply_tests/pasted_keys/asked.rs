//! A key pasted while an agent asks: for an answer, whose text it stays out of, or for the very
//! secret, whose hidden field it fills.

use super::*;

const SHIFT: egui::Modifiers = egui::Modifiers::SHIFT;

/// `q` asked by an agent, with these fields.
fn asked(fields: Value) -> Value {
    let mut asked = json!({"id": "q", "header": "Key", "question": "Which key?", "options": []});
    for (key, value) in fields.as_object().expect("fields") {
        asked[key] = value.clone();
    }
    asked
}

fn options() -> Value {
    json!([{"label": "Unit"}, {"label": "Interface"}])
}

/// The answer to an agent's question waits for its keys, by Submit, Enter or a pick.
#[test]
fn an_answer_waits_for_its_keys() {
    for (thread, _) in TURNS {
        let mut desk = desk();
        paste_in(&mut desk, thread, &format!("MINE={}", github(0)));
        ask_in(&mut desk, thread, &asked(json!({"options": options()})));
        assert!(!desk.shows("MINE"), "the prompt's");
        press_in(&mut desk, thread);
        write(&mut desk, "this one");
        paste(&mut desk, &google(0));
        assert!(desk.shows("GOOGLE_API_KEY") && desk.shows("Secure key"));
        is_out_of_sight(&mut desk, &google(0));
        desk.key(ENTER, NONE);
        assert!(desk.shows(PENDING));
        desk.click("Submit");
        desk.click("Unit");
        desk.wait_for_a_pick();
        assert_eq!(desk.commands(), [] as [Value; 0]);

        press_in(&mut desk, thread);
        write(&mut desk, "this one");
        desk.click("Secure key");
        let request = storing(&mut desk);
        assert_eq!(
            request[0].1,
            json!({"threadId": thread, "value": google(0)})
        );
        kept(&mut desk, &request[0].0, &file(1));
        desk.click("Submit");
        let sent = desk.commands_of("runtime-request.respond");
        assert_eq!(sent.len(), 1);
        let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
        let answer = sent[0]["answers"]["q"].as_str().expect("words");
        assert_eq!(answer, format!("this one {reference}"));
        assert_eq!(text_of(&mut desk, thread), "");
        assert_eq!(names(&mut desk), ["MINE"]);
    }
}

/// The question ends before its keys were secured: they join the prompt, a reply on its way too.
#[test]
fn a_question_that_ends_leaves_its_keys_to_the_prompt() {
    let mut desk = desk();
    desk.ask(asked(json!({})));
    press_in(&mut desk, "a");
    paste(&mut desk, &google(0));
    desk.click("Secure key");
    let request = storing(&mut desk);
    desk.question_is("expired");
    desk.steps(3);
    assert!(desk.shows("GOOGLE_API_KEY"));
    kept(&mut desk, &request[0].0, &file(1));
    let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
    assert_eq!(text_of(&mut desk, "a"), format!("{reference} "));
}

/// A request that holds no question has no answer to write: the field is still the prompt's.
#[test]
fn a_request_without_a_question_leaves_the_prompt_its_keys() {
    let mut desk = desk();
    let item = json!({"id": "i", "threadId": "a", "type": "user_input_request", "ordinal": 1,
        "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": "r", "questions": []});
    desk.update("turn-item.updated", item);
    desk.question_is("pending");
    desk.steps(3);
    assert!(desk.shows("This question cannot be answered here"));
    paste_in(&mut desk, "a", &google(0));
    assert!(desk.shows("GOOGLE_API_KEY"));
    is_out_of_sight(&mut desk, &google(0));
    desk.click("Secure key");
    let request = storing(&mut desk);
    kept(&mut desk, &request[0].0, &file(1));
    let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
    assert_eq!(text_of(&mut desk, "a"), format!("{reference} "));
}

/// Text cannot stand in for the options that such a question asks for: the key waits in the prompt.
#[test]
fn a_key_does_not_answer_a_question_of_options() {
    let mut desk = desk();
    let required = json!({"options": options(), "multiSelect": true, "required": true,
        "minSelections": 1});
    desk.ask(asked(required));
    press_in(&mut desk, "a");
    paste(&mut desk, &format!("words\n{}", google(0)));
    assert!(!desk.shows("GOOGLE_API_KEY"));
    assert!(desk.shows("This answer requires a selection. Review the pasted keys in your draft"));
    desk.click("Unit");
    desk.click("Submit");
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 1);
    desk.question_is("resolved");
    desk.steps(3);
    assert!(desk.shows("GOOGLE_API_KEY"));
}

/// An agent asks for a secret in the thread `a`.
pub(super) fn ask_secret(desk: &mut Desk, id: &str, ordinal: u64, fields: Value) {
    let mut item = json!({"id": id, "threadId": "a", "type": "secret_request",
        "ordinal": ordinal, "status": "waiting", "startedAt": AT, "updatedAt": AT,
        "label": format!("Secret {id}"), "secretStatus": "pending"});
    for (key, value) in fields.as_object().expect("fields") {
        item[key] = value.clone();
    }
    desk.update("turn-item.updated", item);
}

fn answers(desk: &mut Desk) -> Vec<Value> {
    let requests = desk.requests().into_iter();
    let answers = requests.filter(|(_, method, _)| *method == "secrets.answerRequest");
    answers.map(|(.., payload)| payload).collect()
}

/// One key alone fills the newest card's hidden field that is still empty, on a server that keeps
/// no pasted key too; the owner saves it.
#[test]
fn a_pasted_key_fills_the_field_an_agent_waits_for() {
    for keeps in [false, true] {
        let mut desk = two();
        if keeps {
            keeps_keys(&mut desk);
        }
        ask_secret(&mut desk, "old", 1, json!({}));
        let fields = json!({"fields": [{"name": "user", "secret": false},
            {"name": "token"}, {"name": "second"}]});
        ask_secret(&mut desk, "new", 2, fields);
        desk.steps(3);
        press_in(&mut desk, "a");
        write(&mut desk, "words");
        paste(&mut desk, &format!("KEY={}", google(0)));
        assert_eq!(names(&mut desk), [] as [&str; 0]);
        assert_eq!(text_of(&mut desk, "a"), "words");
        assert_eq!(answers(&mut desk), [] as [Value; 0], "saved by itself");
        is_out_of_sight(&mut desk, &google(0));
        // The keyboard is in its field, the second: from there to the others, then Enter saves.
        for value in ["other", "user"] {
            desk.key(egui::Key::Tab, if value == "user" { SHIFT } else { NONE });
            if value == "user" {
                desk.key(egui::Key::Tab, SHIFT);
            }
            write(&mut desk, value);
        }
        desk.key(ENTER, NONE);
        let values = json!({"user": "user", "token": google(0), "second": "other"});
        let answer = json!({"type": "save", "values": values});
        let sent = answers(&mut desk);
        assert_eq!(
            sent,
            [json!({"threadId": "a", "turnItemId": "new", "answer": answer})]
        );
    }
}

/// Nothing else fills a field: several keys, other words, a card that has its value, one that is
/// being saved, another thread's.
#[test]
fn only_a_key_alone_fills_an_empty_field() {
    let two_keys = format!("{}\n{}", google(0), github(0));
    let with_words = format!("words\n{}", google(0));
    for (text, waits) in [(two_keys, 2), (with_words, 1)] {
        let mut desk = desk();
        ask_secret(&mut desk, "i", 1, json!({}));
        paste_in(&mut desk, "a", &text);
        assert_eq!(names(&mut desk).len(), waits);
        let ctx = desk.harness.ctx.clone();
        assert!(desk.app().empty_secret_field(&ctx).is_some());
    }

    let mut desk = desk();
    ask_secret(&mut desk, "i", 1, json!({}));
    paste_in(&mut desk, "s", &google(1));
    assert_eq!(names(&mut desk).len(), 1, "the other thread's");
    paste_in(&mut desk, "a", &google(0));
    assert_eq!(names(&mut desk).len(), 1);
    paste_in(&mut desk, "a", &github(0));
    assert_eq!(names(&mut desk).len(), 2, "it has one already");
    desk.click("Save securely");
    let sent = answers(&mut desk);
    assert_eq!(
        sent[0]["answer"],
        json!({"type": "save", "secret": google(0)})
    );
    paste_in(&mut desk, "a", &github(1));
    assert_eq!(names(&mut desk).len(), 3, "it is being saved");

    // A field left empty takes nothing more once the others are on their way.
    let mut desk = self::desk();
    let fields = json!({"fields": [{"name": "token"}, {"name": "second", "optional": true}]});
    ask_secret(&mut desk, "i", 1, fields);
    paste_in(&mut desk, "a", &google(0));
    desk.click("Save securely");
    assert_eq!(answers(&mut desk).len(), 1);
    paste_in(&mut desk, "a", &github(0));
    assert_eq!(names(&mut desk), ["GITHUB_TOKEN"]);
}

/// A message can be written while a command waits for its approval: a key pasted in it is kept out
/// of it as in any other, and declines nothing before it is secured.
#[test]
fn a_message_over_an_approval_waits_for_its_keys() {
    for (thread, _) in TURNS {
        let mut desk = desk();
        command_waits_in(&mut desk, thread);
        desk.steps(2);
        press_in(&mut desk, thread);
        write(&mut desk, "use this");
        paste(&mut desk, &google(0));
        assert!(desk.shows("GOOGLE_API_KEY") && desk.shows("Secure key"));
        is_out_of_sight(&mut desk, &google(0));
        desk.key(ENTER, NONE);
        assert!(desk.shows(PENDING), "in {thread}");
        assert_eq!(desk.commands(), [] as [Value; 0]);

        desk.click("Secure key");
        let request = storing(&mut desk);
        kept(&mut desk, &request[0].0, &file(1));
        let reference = pasted_secrets::reference("GOOGLE_API_KEY", &file(1));
        assert!(text_of(&mut desk, thread).contains(&reference));
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        let answers = desk.commands_of("runtime-request.respond");
        assert_eq!(answers.len(), 1, "in {thread}");
        assert_eq!(answers[0]["decision"], "decline");
    }
}
