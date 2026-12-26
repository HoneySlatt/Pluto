//! The questions: which one an answer, its armed choice and its reason belong to, and what is said
//! of an answer once it left.

use super::*;

/// A piece of work of two runs, the later of which asks, and another run that asks.
fn train() -> Value {
    let part = |started: i64, step: &str| json!({"parentRunId": "train", "parentStep": step, "startedAt": at(started)});
    let mut list = listing();
    list["runs"] = json!([
        run("train", "Release train", json!({"updatedAt": at(1)})),
        run("early", "Move the data", part(40, "data")),
        run("late", "Ship the site", part(30, "site")),
        run("ship", "Ship the parser", json!({"detail": "ask approve"})),
    ]);
    list["questions"] = json!([
        question("ship", "Merge the parser?", 9),
        question("late", "Publish?", 5)
    ]);
    list
}

/// Every run, with the train's question on the screen and read.
fn on_the_train() -> Client {
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(train()));
    client.click("Release train");
    assert!(client.shows("Publish?"));
    client.read();
    client.sent();
    client
}

fn closed(run: &str) -> Value {
    json!([{"runId": run, "name": "approve"}])
}

/// A key as a keyboard gives it: with the text that it writes.
fn strike(client: &mut Client, key: Key, text: &str) {
    let press = Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let events = [press, Event::Text(text.to_owned())];
    client.harness.input_mut().events.extend(events);
    client.steps(2);
}

/// `choice` as the server keeps it once it is given.
fn given(choice: &str, session: &str) -> Value {
    json!({"choice": choice, "answeredBy": "Phone", "answeredBySession": session,
        "answeredAt": at(0)})
}

#[test]
fn a_question_that_comes_takes_nothing_meant_for_the_one_on_the_screen() {
    let mut client = on_the_train();
    client.press(Key::R);
    client.type_text("Because ");
    // It comes first in the piece of work.
    let early = json!({"questions": [question("early", "Drop the table?", 0)]});
    client.answer(LIVE, Ok(change(early)));
    client.type_text("it is ready");
    assert!(client.shows("Publish?") && !client.shows("Drop the table?"));
    client.press(Key::Escape);
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (_, payload) = asked(&mut client, "workflows.answer");
    let sent = json!({"runId": "late", "name": "approve", "choice": "Merge",
        "reason": "Because it is ready"});
    assert_eq!(payload, sent);
}

/// The next question shows where the one just answered was: what was pressed twice is not for it.
#[test]
fn the_question_that_follows_takes_no_press_meant_for_the_last() {
    for clicked in [false, true] {
        let pick = |client: &mut Client| {
            if clicked {
                client.click("Merge");
            } else {
                client.press(Key::Num1);
            }
        };
        let mut client = needs_you(WIDE);
        pick(&mut client);
        client.press(Key::Enter);
        let (answer, payload) = asked(&mut client, "workflows.answer");
        assert_eq!(payload["runId"], "ship");
        client.answer(&answer, Ok(Value::Null));
        assert_eq!(picked(&mut client).as_deref(), Some("Write the guide"));
        client.sent();

        pick(&mut client);
        client.press(Key::Enter);
        assert_eq!(changes(&mut client), [], "clicked: {clicked}");
        // Nor was it picked, for a later Enter to send.
        client.read();
        client.press(Key::Enter);
        assert_eq!(changes(&mut client), [], "clicked: {clicked}");

        pick(&mut client);
        client.press(Key::Enter);
        let (_, payload) = asked(&mut client, "workflows.answer");
        assert_eq!(payload["runId"], "docs");
    }
}

#[test]
fn what_is_typed_for_a_question_that_closes_reaches_no_other() {
    let gone = json!({"closed": closed("late"), "removed": ["train", "early", "late"]});
    let early = json!({"closed": closed("late"),
        "questions": [question("early", "Drop the table?", 0)]});
    for (reason, change_to) in [
        ("Fixed in ", gone),
        ("Fixed in ", early.clone()),
        ("", early),
    ] {
        let mut client = on_the_train();
        client.press(Key::R);
        client.type_text(reason);
        client.answer(LIVE, Ok(change(change_to)));
        assert!(client.mentions("closed somewhere else") && client.shows("Publish?"));
        // The user writes on: no key of this moves the page, picks a choice or sends it.
        for (key, text) in [(Key::J, "j"), (Key::Num1, "1"), (Key::Enter, "\n")] {
            strike(&mut client, key, text);
        }
        assert_eq!(client.app().workflows.armed, None);
        assert_eq!(changes(&mut client), []);
        assert!(client.shows("Publish?") && !client.shows("Drop the table?"));
        assert!(client.mentions(reason) && client.toasts().is_empty());
        // Escape leaves the field, and the keys are the list's again.
        client.press(Key::Escape);
        client.press(Key::J);
        assert!(client.shows("Merge the parser?") && !client.shows("Publish?"));
        let said = "\u{201c}Publish?\u{201d} was closed before you answered";
        assert_eq!(client.toasts().contains(&said.into()), !reason.is_empty());
        assert_eq!(
            client.mentions("You had written: Fixed in"),
            !reason.is_empty()
        );
    }
}

#[test]
fn a_reason_goes_with_no_other_question_of_the_same_name() {
    let mut client = needs_you(WIDE);
    client.press(Key::J);
    client.press(Key::R);
    client.type_text("Wait for the index");
    client.press(Key::Escape);
    client.press(Key::K);
    let again = json!({"closed": closed("docs"),
        "questions": [question("docs", "Publish it as it is?", 0)]});
    client.answer(LIVE, Ok(change(again)));
    // What was written is said, since its question is not on the screen.
    let said = "\u{201c}Publish it?\u{201d} was closed before you answered";
    assert_eq!(client.toasts(), [said]);
    assert!(client.mentions("You had written: Wait for the index"));
    client.steps(5);
    assert_eq!(client.toasts().len(), 1, "it is said once");
    client.press(Key::J);
    assert!(client.shows("Publish it as it is?"));
    client.read();
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (_, payload) = asked(&mut client, "workflows.answer");
    assert_eq!(payload.get("reason"), None);
}

#[test]
fn an_answer_is_told_as_its_run_tells_it() {
    let withdrawn = json!({"withdrawn": {"by": "the workflow", "reason": null}});
    for (result, told) in [
        (
            given("Merge", "mine"),
            "Answered Merge. The run goes on without you.",
        ),
        (
            given("Reject", "phone"),
            "Your Merge came too late: Phone said Reject.",
        ),
        (
            given("Merge", "phone"),
            "Your Merge came too late: Phone said Merge.",
        ),
        (
            withdrawn,
            "Your Merge came too late: withdrawn by the workflow.",
        ),
    ] {
        let mut client = opened(WIDE, ALL);
        client.app().workflows.session = Some("mine".into());
        client.answer(LIVE, Ok(listing()));
        client.click("Ship the parser");
        client.read();
        client.press(Key::R);
        client.type_text("The corpus is green");
        client.press(Key::Escape);
        client.press(Key::Num1);
        client.press(Key::Enter);
        let (answer, _) = asked(&mut client, "workflows.answer");
        // The server says so of an answer that changed nothing too.
        client.answer(&answer, Ok(Value::Null));
        assert!(client.mentions("Sent Merge.") && !client.mentions("Answered Merge"));
        assert!(!client.mentions("1 answered"));
        // Read before the run took it, the step says nothing yet.
        read_again(&mut client, "ship", detail("ship", "Ship the parser"));
        assert!(client.mentions("Sent Merge."));
        client.answer(LIVE, Ok(change(json!({}))));
        read_again(
            &mut client,
            "ship",
            decided("ship", "Ship the parser", &result),
        );
        assert!(client.shows(told), "{told}: {:?}", client.texts());
        let mine = told.starts_with("Answered");
        assert_eq!(client.mentions("1 answered"), mine);
        // The reason went with the answer, or is the user's again.
        assert_eq!(client.mentions("The corpus is green"), !mine);
        // Settled, it is not read again for it.
        client.sent();
        client.app().workflows.run = None;
        client.answer(LIVE, Ok(change(json!({}))));
        let reads = requests(&mut client);
        assert_eq!(reads.len(), 1, "the page's own: {reads:?}");
    }
}

#[test]
fn an_answer_that_came_too_late_is_told_wherever_the_user_went() {
    let mut client = needs_you(WIDE);
    client.app().workflows.session = Some("mine".into());
    client.press(Key::R);
    client.type_text("The corpus is green");
    key(&mut client, Key::Enter, CTRL, 0);
    client.press(Key::Escape);
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (answer, _) = asked(&mut client, "workflows.answer");
    client.answer(&answer, Ok(Value::Null));
    assert_eq!(picked(&mut client).as_deref(), Some("Write the guide"));
    let phone = given("Reject", "phone");
    read_again(
        &mut client,
        "ship",
        decided("ship", "Ship the parser", &phone),
    );
    let said = "Your answer to \u{201c}Merge the parser?\u{201d} came too late";
    assert_eq!(client.toasts(), [said]);
    assert!(client.mentions("Phone said Reject.") && client.mentions("The corpus is green"));
    assert!(client.shows("Closed elsewhere") && client.shows("1 waiting"));
}

#[test]
fn an_answer_whose_receipt_was_lost_is_looked_for_in_its_run() {
    let mut client = needs_you(WIDE);
    client.app().workflows.session = Some("mine".into());
    client.press(Key::Num1);
    client.press(Key::Enter);
    asked(&mut client, "workflows.answer");
    client.lose_connection();
    client.reconnect();
    let mut list = listing();
    list["questions"] = json!([question("docs", "Publish it?", 2)]);
    client.answer(LIVE, Ok(list));
    assert!(!client.mentions("closed somewhere else"));
    let mine = given("Merge", "mine");
    let whole = decided("ship", "Ship the parser", &mine);
    read_again(&mut client, "ship", whole.clone());
    assert!(client.shows("Answered Merge. The run goes on without you."));

    // The connection drops again while the run, which is over by then, is read for it.
    let mut client = needs_you(WIDE);
    client.app().workflows.session = Some("mine".into());
    client.press(Key::Num1);
    client.press(Key::Enter);
    let (answer, _) = asked(&mut client, "workflows.answer");
    client.answer(&answer, Ok(Value::Null));
    let over = json!({"closed": closed("ship"),
        "runs": [run("ship", "Ship the parser", ended("completed", 0))]});
    let mut list = listing();
    list["runs"][0] = over["runs"][0].clone();
    list["questions"] = json!([question("docs", "Publish it?", 2)]);
    client.answer(LIVE, Ok(change(over)));
    // The first reading came before the run was over, and says nothing.
    read_again(&mut client, "ship", detail("ship", "Ship the parser"));
    assert!(client.app().workflows.checking.is_some());
    client.lose_connection();
    client.reconnect();
    client.sent();
    client.answer(LIVE, Ok(list));
    read_again(&mut client, "ship", whole);
    assert!(client.shows("1 waiting \u{b7} 1 answered"));
}

#[test]
fn nothing_is_answered_from_a_list_read_before_a_reconnection() {
    let mut client = needs_you(WIDE);
    client.press(Key::Num1);
    client.lose_connection();
    client.reconnect();
    client.read();
    client.press(Key::Enter);
    client.press(Key::Num1);
    client.press(Key::Enter);
    assert_eq!(changes(&mut client), []);
    // Read again, it is the same question.
    client.answer(LIVE, Ok(listing()));
    client.press(Key::Num1);
    client.press(Key::Enter);
    asked(&mut client, "workflows.answer");

    // Nor is a run stopped.
    let mut client = opened(WIDE, ALL);
    client.answer(LIVE, Ok(listing()));
    client.click("Triage of issue 12");
    client.lose_connection();
    client.reconnect();
    for button in ["Resume", "Cancel run"] {
        if client.has_named(button) {
            client.click_named(button);
        }
        assert_eq!(client.app().workflows.dialog, None, "{button}");
    }
}

#[test]
fn a_page_opened_again_calls_no_question_closed_before_the_list_comes() {
    for needs_person in [true, false] {
        let mut client = needs_you(WIDE);
        client.app().workflows.needs_you = needs_person;
        client.steps(2);
        client.app().page = None;
        client.steps(2);
        client.app().open_workflows();
        client.steps(3);
        assert!(!client.mentions("losed somewhere else") && !client.shows("Closed elsewhere"));
        client.answer(LIVE, Ok(listing()));
        assert!(client.shows("Merge the parser?") && client.shows("Merge"));
    }
}

#[test]
fn stopping_a_part_of_a_run_says_what_it_does_to_the_rest() {
    let mut client = on_the_train();
    client.app().workflows.open_run("late");
    client.steps(2);
    client.click_named("Cancel run");
    assert!(client.shows("Cancel Ship the site?"));
    assert!(client.mentions("\u{201c}Release train\u{201d} is told and goes on"));
    assert!(client.mentions("may start agents"));
    client.press(Key::Escape);
    // Nothing goes on above this one.
    client.app().workflows.open_run("train");
    client.steps(2);
    client.click_named("Cancel run");
    assert!(client.shows("Cancel Release train?") && !client.mentions("is told and goes on"));
}

#[test]
fn a_run_that_waits_on_a_question_is_not_drawn_each_second() {
    for (kind, detail_of, ticks) in [
        ("ask", Value::Null, false),
        ("sleep", json!(at(-30)), false),
        ("sleep", json!(at(0)), false),
        ("agent", Value::Null, true),
    ] {
        let mut client = opened(WIDE, ALL);
        let mut list = listing();
        list["runs"] = json!([run("ship", "Ship the parser", json!({}))]);
        list["questions"] = json!([]);
        client.answer(LIVE, Ok(list));
        let (read, _) = asked(&mut client, GET);
        let mut whole = detail("ship", "Ship the parser");
        whole["run"] = run("ship", "Ship the parser", json!({}));
        whole["steps"] = json!([step("last", kind, 9, None, json!({"detail": detail_of}))]);
        client.answer(&read, Ok(whole));
        assert!(client.shows("last"), "{:?}", client.texts());
        let rest = client.rest();
        assert_eq!(rest <= Duration::from_secs(1), ticks, "{kind}: {rest:?}");
    }
}
