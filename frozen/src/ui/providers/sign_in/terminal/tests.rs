//! The terminal of a sign-in, whose program is what each test has the server say.
use eframe::egui::{Event, Key, Modifiers, Rect};
use serde_json::{Value, json};

use super::super::tests::{
    asked, browser, grok_build, idle, opened, pages, unnamed, waiting, with,
};
use super::{FULL, PART, Program, REFUSED, WAITING};
use crate::protocol::Action;
use crate::ui::providers::testing::Client;

const SECRET: &str = "hunter2";

/// The program of flow `f` wrote `output`, the end of `offset` units.
fn wrote(output: &str, offset: u64) -> Value {
    let step = json!({"type": "terminal", "id": "step", "output": output, "outputOffset": offset});
    waiting("f", step)
}

/// A sign-in begun here whose program wrote `output`; the subscription's key.
#[track_caller]
fn running(output: &str) -> (Client, String) {
    let (mut client, stream) = opened(grok_build(), idle("cursor"));
    client.click("Sign in");
    let start = asked(&mut client).remove(0);
    assert_eq!(start.1, "provider.auth.start");
    client.answer(&start.0, Ok(json!({})));
    let state = wrote(output, output.encode_utf16().count() as u64);
    client.answer(&stream, Ok(state));
    client.assert_shows("Complete sign-in in the terminal below.");
    (client, stream)
}

/// The same, once the program was told its size.
#[track_caller]
fn sized(output: &str) -> (Client, String) {
    let (mut client, stream) = running(output);
    let (key, answer) = answered(&mut client);
    assert!(answer["size"].is_object());
    client.answer(&key, Ok(json!({})));
    (client, stream)
}

/// What was written to the program since the last look, nothing else having been asked.
#[track_caller]
fn answers(client: &mut Client) -> Vec<(String, Value)> {
    let mut answers = Vec::new();
    for (key, method, payload) in asked(client) {
        assert_eq!(method, "provider.auth.respond");
        let place = [
            &payload["instanceId"],
            &payload["flowId"],
            &payload["interactionId"],
        ];
        assert_eq!(place, ["cursor", "f", "step"]);
        assert_eq!(payload["response"]["type"], "terminal");
        answers.push((key, payload["response"].clone()));
    }
    answers
}

#[track_caller]
fn answered(client: &mut Client) -> (String, Value) {
    let mut answers = answers(client);
    assert_eq!(answers.len(), 1, "{answers:?}");
    answers.remove(0)
}

/// The rows of the terminal: it draws each character by itself.
fn screen(client: &Client) -> Vec<String> {
    let mut cells = client.texts();
    cells.retain(|(text, _)| text.chars().count() == 1);
    let row = |rect: &Rect| rect.top().round() as i64;
    cells.sort_by_key(|(_, rect)| (row(rect), rect.left() as i64));
    let mut rows: Vec<(i64, String)> = Vec::new();
    for (text, rect) in cells {
        match rows.last_mut() {
            Some((at, line)) if *at == row(&rect) => line.push_str(&text),
            _ => rows.push((row(&rect), text)),
        }
    }
    rows.into_iter().map(|(_, line)| line).collect()
}

#[track_caller]
fn terminal(client: &Client) -> Rect {
    use egui_kittest::kittest::Queryable;
    client
        .harness
        .get_by_label("Provider sign-in terminal")
        .rect()
}

/// Presses in the terminal, which has the keyboard then.
fn focus(client: &mut Client) {
    let at = terminal(client).center();
    client.click_at(at);
    assert!(client.harness.state().terminal_focused());
}

fn type_text(client: &mut Client, text: &str) {
    client.harness.event(Event::Text(text.to_owned()));
    client.harness.run_steps(2);
}

/// Whether `text` waits for the program, or is anywhere on screen.
fn holds(client: &Client, text: &str) -> bool {
    let followed = client.harness.state().provider_sign_in.followed.as_ref();
    let program = followed.and_then(|followed| followed.program.as_ref());
    program.is_some_and(|program| program.waiting.contains(text))
        || client.texts().iter().any(|(shown, _)| shown.contains(text))
        || screen(client).iter().any(|line| line.contains(text))
}

#[test]
fn what_is_typed_goes_to_the_program_one_part_after_the_other() {
    let (mut client, stream) = running("Password:");
    assert!(screen(&client).contains(&"Password:".to_owned()));
    // The program knows the size of the terminal first.
    let (key, answer) = answered(&mut client);
    assert_eq!(answer["data"], "");
    let columns = answer["size"]["cols"].as_u64().expect("columns");
    let rows = answer["size"]["rows"].as_u64().expect("rows");
    assert!(
        (60..=120).contains(&columns) && (12..=20).contains(&rows),
        "{answer}"
    );

    // The server refuses two parts at once: the next waits for its answer.
    focus(&mut client);
    type_text(&mut client, "hunt");
    type_text(&mut client, "er2");
    client.press(Modifiers::NONE, Key::Enter);
    assert_eq!(answers(&mut client), []);
    client.answer(&key, Ok(json!({})));
    let (key, answer) = answered(&mut client);
    assert_eq!(answer, json!({"type": "terminal", "data": "hunter2\r"}));
    // It is forgotten as it leaves.
    assert!(!holds(&client, SECRET));
    client.answer(&key, Ok(json!({})));
    assert_eq!(answers(&mut client), []);

    // What the program writes is added to the screen.
    client.answer(&stream, Ok(wrote("Password:\r\nWelcome", 18)));
    let shown = screen(&client);
    assert!(shown.contains(&"Welcome".to_owned()), "{shown:?}");
    assert_eq!(shown.iter().filter(|line| *line == "Password:").count(), 1);
    // The start of the output is gone, and with it a part that this page never had.
    client.answer(&stream, Ok(wrote("Again", 900)));
    let shown = screen(&client);
    assert!(shown.contains(&"Again".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"Welcome".to_owned()), "{shown:?}");
}

#[test]
fn a_part_the_server_refuses_is_dropped_and_its_words_are_not_shown() {
    let (mut client, _) = sized("Password:");
    focus(&mut client);
    type_text(&mut client, SECRET);
    let (key, _) = answered(&mut client);
    type_text(&mut client, "more hunter2");
    assert!(holds(&client, SECRET));
    let words = json!({"_tag": "Fail", "error": {"_tag": "ProviderSetupError",
        "detail": "Expected less than \"hunter2\"."}});
    client.fail(&key, words);
    client.assert_shows(REFUSED);
    assert!(!holds(&client, SECRET));
    assert_eq!(client.harness.state().toasts.titles(), [""; 0]);
    assert_eq!(answers(&mut client), []);

    // The next part goes, and takes the message away once taken.
    type_text(&mut client, "y");
    let (key, answer) = answered(&mut client);
    assert_eq!(answer["data"], "y");
    client.answer(&key, Ok(json!({})));
    client.assert_hides(REFUSED);

    type_text(&mut client, "z");
    let (key, _) = answered(&mut client);
    client.fail(&key, unnamed());
    client.assert_shows(REFUSED);
}

#[test]
fn the_program_s_questions_are_answered_once() {
    // Where is the cursor?
    let (mut client, stream) = running("> \x1b[6n");
    let (key, answer) = answered(&mut client);
    assert_eq!(answer["data"], "\x1b[1;3R");
    client.answer(&key, Ok(json!({})));
    assert_eq!(answers(&mut client), []);
    client.answer(&stream, Ok(wrote("> \x1b[6nok", 8)));
    assert_eq!(answers(&mut client), []);

    // A page that finds the program running has what another answered already.
    let (mut client, stream) = opened(grok_build(), wrote("> \x1b[6n", 6));
    let (key, answer) = answered(&mut client);
    assert_eq!(answer["data"], "");
    client.answer(&key, Ok(json!({})));
    client.answer(&stream, Ok(wrote("> \x1b[6n\x1b[6n", 10)));
    let (_, answer) = answered(&mut client);
    assert_eq!(answer["data"], "\x1b[1;3R");
}

#[test]
fn a_sign_in_that_ends_takes_its_terminal_and_has_the_provider_read_again() {
    for phase in ["succeeded", "failed", "cancelled"] {
        let (mut client, stream) = sized("Password:");
        focus(&mut client);
        type_text(&mut client, "a");
        let (key, _) = answered(&mut client);
        type_text(&mut client, SECRET);
        // The program is over, its account is looked at.
        let checking = json!({"phase": "verifying", "flowId": "f"});
        client.answer(&stream, Ok(with(idle("cursor"), checking)));
        assert!(!holds(&client, SECRET));
        assert!(!client.harness.state().terminal_focused());
        assert_eq!(client.sent().len(), 0);
        client.answer(&key, Ok(json!({})));
        assert_eq!(client.sent().len(), 0, "typed for a program that is over");

        let over = with(idle("cursor"), json!({"phase": phase, "flowId": "f"}));
        client.answer(&stream, Ok(over.clone()));
        assert_eq!(refreshed(&mut client), ["server.refreshProviders"]);
        // Once: the server may say the same again.
        client.answer(&stream, Ok(over));
        assert_eq!(refreshed(&mut client), [""; 0]);
    }
}

/// The requests that left since the last look, those about the provider naming it.
#[track_caller]
fn refreshed(client: &mut Client) -> Vec<&'static str> {
    let sent = client.sent().into_iter().filter_map(|action| match action {
        Action::Request {
            method, payload, ..
        } => {
            assert_eq!(payload["instanceId"], "cursor");
            Some(method)
        }
        Action::StopStream(_) => Some("stop"),
        _ => None,
    });
    sent.collect()
}

#[test]
fn the_program_ends_with_the_page() {
    let left = ["provider.auth.cancel", "stop", "server.refreshProviders"];
    let (mut client, _) = sized("Password:");
    focus(&mut client);
    type_text(&mut client, "a");
    let (key, _) = answered(&mut client);
    type_text(&mut client, SECRET);
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(3);
    assert_eq!(refreshed(&mut client), left);
    // A late answer sends nothing of what was typed.
    client.answer(&key, Ok(json!({})));
    assert_eq!(client.sent().len(), 0);

    // Another provider's page.
    let (mut client, _) = sized("Password:");
    client.harness.state_mut().providers_selected = Some("codex".into());
    client.harness.run_steps(3);
    let sent = refreshed(&mut client);
    assert_eq!(sent[..3], left, "{sent:?}");

    // Another server, which is told nothing of this one's.
    let (mut client, _) = sized("Password:");
    client.harness.state_mut().change_server();
    assert_eq!(refreshed(&mut client), left);
    client.harness.run_steps(2);
    client.change_server();
    let to_the_next = refreshed(&mut client);
    assert!(!to_the_next.contains(&"provider.auth.cancel"));

    // A sign-in in the browser goes on without the page.
    let (mut client, stream) = opened(grok_build(), idle("cursor"));
    let page = json!({"type": "browser", "id": "step", "url": "https://a.example/",
        "requiresConsent": false});
    client.answer(&stream, Ok(waiting("f", page)));
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(3);
    assert_eq!(refreshed(&mut client), ["stop"]);
}

#[test]
fn a_dropped_connection_forgets_what_was_typed() {
    let (mut client, _) = sized("Password:");
    focus(&mut client);
    type_text(&mut client, "a");
    answered(&mut client);
    type_text(&mut client, SECRET);
    client.disconnect();
    assert!(!holds(&client, SECRET));
    client.reconnect();
    // The page asks for the state again, and for nothing else.
    let methods: Vec<_> = asked(&mut client).into_iter().map(|(_, m, _)| m).collect();
    assert_eq!(methods, ["provider.auth.subscribe"]);
}

#[test]
fn a_provider_checked_meanwhile_does_not_end_the_program() {
    let (mut client, _) = sized("Password:");
    let checked = json!({"setup": {"canAuthenticate": false, "canInstall": false}});
    client.providers(json!([with(grok_build(), checked)]));
    assert_eq!(asked(&mut client), []);
    client.assert_shows("Complete sign-in in the terminal below.");
}

#[test]
fn tab_leaves_the_terminal_and_escape_is_the_program_s() {
    let (mut client, _) = sized("Password:");
    focus(&mut client);
    client.press(Modifiers::NONE, Key::Escape);
    let (key, answer) = answered(&mut client);
    assert_eq!(answer["data"], "\x1b");
    client.answer(&key, Ok(json!({})));
    assert!(client.harness.state().settings_page.is_some());

    client.press(Modifiers::NONE, Key::Tab);
    assert!(!client.harness.state().terminal_focused());
    assert_eq!(answers(&mut client), []);
    // It is reached the same way.
    client.press(Modifiers::SHIFT, Key::Tab);
    assert!(client.harness.state().terminal_focused());
    type_text(&mut client, "a");
    assert_eq!(answered(&mut client).1["data"], "a");
}

#[test]
fn only_a_web_address_opens_from_the_terminal_and_on_a_press() {
    let link = |uri: &str| format!("\x1b]8;;{uri}\x1b\\go\x1b]8;;\x1b\\");
    let at = |client: &Client| terminal(client).left_top() + eframe::egui::Vec2::new(8.0, 10.0);

    let (mut client, _) = sized(&link("https://login.example/device"));
    let place = at(&client);
    client.harness.event(Event::PointerMoved(place));
    client.harness.run_steps(3);
    assert_eq!(pages(&client), [""; 0]);
    client.click_at(place);
    assert_eq!(pages(&client), ["https://login.example/device"]);

    // What it shows is what it opens: this name only looks like another.
    let written = "https://\u{430}pple.example/";
    let (mut client, _) = sized(&link(written));
    let place = at(&client);
    client.harness.event(Event::PointerMoved(place));
    // A tooltip waits for the pointer to rest.
    client.harness.run_steps(60);
    client.assert_shows("https://xn--pple-43d.example/");
    client.assert_hides(written);
    client.click_at(place);
    assert_eq!(pages(&client), ["https://xn--pple-43d.example/"]);

    for refused in ["file:///etc/passwd", "vscode://open", "mailto:a@b.example"] {
        let (mut client, _) = sized(&link(refused));
        let place = at(&client);
        client.harness.event(Event::PointerMoved(place));
        client.harness.run_steps(60);
        client.assert_hides(refused);
        client.click_at(place);
        assert_eq!(pages(&client), [""; 0], "{refused}");
    }
    // A path is no page's to open.
    let (mut client, _) = sized("/etc/passwd");
    let place = at(&client);
    client.click_at(place);
    assert_eq!(client.harness.state().toasts.titles(), [""; 0]);
}

#[test]
fn a_long_paste_goes_in_parts_and_more_than_the_room_is_refused() {
    let mut program = Program::new("f:step".into(), false);
    let long = "\u{1f600}".repeat(PART / 2 + 1);
    assert!(program.push(&long));
    let part = program.next().expect("a part");
    let units = part["data"]
        .as_str()
        .map(|data| data.encode_utf16().count());
    assert_eq!(units, Some(PART));
    assert_eq!(program.next().expect("the rest")["data"], "\u{1f600}");
    assert!(program.next().is_none());

    let (mut client, _) = sized("$");
    focus(&mut client);
    client.paste(&"a".repeat(WAITING + 1));
    client.assert_shows(FULL);
    assert_eq!(answers(&mut client), []);
}

#[test]
fn nothing_of_the_screen_is_kept_once_the_step_or_the_page_is_left() {
    let once = |client: &Client| {
        let shown = screen(client);
        let mut lines = shown.iter().filter(|line| line.contains("Password:"));
        assert_eq!(lines.next().map(String::as_str), Some("Password:"));
        assert_eq!(lines.next(), None);
    };
    let (mut client, stream) = sized("Password:");
    let checking = json!({"phase": "verifying", "flowId": "f"});
    client.answer(&stream, Ok(with(idle("cursor"), checking)));
    // The same step again, which writes on a screen of its own.
    client.answer(&stream, Ok(wrote("Password:", 9)));
    once(&client);

    client.sent();
    client.open_page("codex");
    client.sent();
    client.open_page("cursor");
    let stream = asked(&mut client).remove(0).0;
    client.answer(&stream, Ok(wrote("Password:", 9)));
    once(&client);
}

#[test]
fn a_size_the_server_refused_is_told_with_the_next_change() {
    let (mut client, _) = running("Password:");
    let (key, answer) = answered(&mut client);
    let size = answer["size"].clone();
    assert!(size.is_object());
    client.fail(&key, unnamed());
    client.harness.run_steps(20);
    assert_eq!(answers(&mut client), [], "it is asked again and again");
    focus(&mut client);
    type_text(&mut client, "a");
    let (key, answer) = answered(&mut client);
    assert_eq!((&answer["data"], &answer["size"]), (&json!("a"), &size));
    client.answer(&key, Ok(json!({})));
    type_text(&mut client, "b");
    assert_eq!(answered(&mut client).1["size"], Value::Null);
}

/// The page of a sign-in just asked for, where the server offers `methods`; the subscription's key
/// and the request's.
#[track_caller]
fn begun(methods: Value) -> (Client, String, String) {
    let state = with(idle("cursor"), json!({"methods": methods}));
    let (mut client, stream) = opened(grok_build(), state);
    client.click("Sign in");
    let start = asked(&mut client).remove(0);
    assert_eq!(start.1, "provider.auth.start");
    (client, stream, start.0)
}

fn starting(methods: Value) -> Value {
    let changes = json!({"phase": "starting", "flowId": "f", "methods": methods});
    with(idle("cursor"), changes)
}

fn leave(client: &mut Client) {
    client.harness.state_mut().settings_page = None;
    client.harness.run_steps(3);
}

/// What was cancelled since the last look.
fn cancelled(client: &mut Client) -> Vec<Value> {
    let asked = asked(client).into_iter();
    let cancels = asked.filter(|(_, method, _)| *method == "provider.auth.cancel");
    cancels.map(|(_, _, payload)| payload).collect()
}

#[test]
fn a_sign_in_left_before_its_terminal_shows_ends_with_the_page() {
    let terminal = json!([{"id": "cli", "name": "Its own command", "type": "terminal"}]);
    let flow = json!({"instanceId": "cursor", "flowId": "f"});
    // A server that names no method may still open a terminal.
    for methods in [terminal, json!([])] {
        // Its flow is known.
        let (mut client, stream, _) = begun(methods.clone());
        client.answer(&stream, Ok(starting(methods.clone())));
        leave(&mut client);
        assert_eq!(cancelled(&mut client), std::slice::from_ref(&flow));

        // Only the answer to the request tells it, after the page is left.
        let (mut client, _, start) = begun(methods.clone());
        leave(&mut client);
        assert_eq!(cancelled(&mut client), [] as [Value; 0]);
        client.answer(&start, Ok(starting(methods.clone())));
        assert_eq!(cancelled(&mut client), std::slice::from_ref(&flow));
        client.answer(&start, Ok(starting(methods)));
        assert_eq!(cancelled(&mut client), [] as [Value; 0]);
    }
}

#[test]
fn a_sign_in_without_a_terminal_goes_on_from_its_start_without_the_page() {
    let agent = json!({"id": "web", "name": "In the browser", "type": "agent"});
    let command = json!({"id": "cli", "name": "Its own command", "type": "terminal"});
    let methods = json!([agent, command]);
    let (mut client, stream, start) = begun(methods.clone());
    leave(&mut client);
    client.answer(&start, Ok(starting(methods.clone())));
    client.answer(&stream, Ok(starting(methods.clone())));
    assert_eq!(cancelled(&mut client), [] as [Value; 0]);
    let (mut client, stream, _) = begun(methods.clone());
    client.answer(&stream, Ok(starting(methods.clone())));
    leave(&mut client);
    assert_eq!(cancelled(&mut client), [] as [Value; 0]);

    // The step it came to says that it has no terminal, whatever its method is.
    let (mut client, stream, start) = begun(json!([]));
    let page = waiting("f", browser(json!({})));
    client.answer(&stream, Ok(page.clone()));
    leave(&mut client);
    client.answer(&start, Ok(page));
    assert_eq!(cancelled(&mut client), [] as [Value; 0]);

    // The settings or the user chose the other one.
    let (mut client, stream, _) = begun(methods.clone());
    client.answer(&stream, Ok(starting(methods.clone())));
    let config = &mut client.harness.state_mut().state.config;
    config["settings"]["providerInstances"]["cursor"]["config"] = json!({"authMethodId": "cli"});
    leave(&mut client);
    assert_eq!(cancelled(&mut client).len(), 1);
    let state = with(idle("cursor"), json!({"methods": methods}));
    let (mut client, stream) = opened(grok_build(), state);
    client.click("Provider default");
    client.click("Its own command");
    client.click("Sign in");
    client.answer(&stream, Ok(starting(methods)));
    leave(&mut client);
    assert_eq!(cancelled(&mut client).len(), 1);
}

#[test]
fn a_sign_in_asked_for_again_or_of_a_lost_server_is_not_cancelled() {
    // The page is back and asks for it again: the server gives the same one.
    let (mut client, _, start) = begun(json!([]));
    leave(&mut client);
    client.open_page("cursor");
    let stream = asked(&mut client).into_iter().rfind(|(_, method, _)| {
        assert_ne!(*method, "provider.auth.cancel");
        *method == "provider.auth.subscribe"
    });
    client.answer(&stream.expect("a subscription").0, Ok(idle("cursor")));
    client.click("Sign in");
    client.answer(&start, Ok(starting(json!([]))));
    assert_eq!(cancelled(&mut client), [] as [Value; 0]);

    let lost: [fn(&mut Client); 2] = [
        |client| {
            client.disconnect();
            client.reconnect();
        },
        Client::change_server,
    ];
    for lost in lost {
        for left in [true, false] {
            let (mut client, _, start) = begun(json!([]));
            if left {
                leave(&mut client);
            }
            lost(&mut client);
            client.answer(&start, Ok(starting(json!([]))));
            assert_eq!(cancelled(&mut client), [] as [Value; 0]);
        }
    }
    // A refused one has nothing to cancel.
    let (mut client, _, start) = begun(json!([]));
    leave(&mut client);
    client.answer(&start, Err("Provider setup is already in progress.".into()));
    assert_eq!(cancelled(&mut client), [] as [Value; 0]);
    assert_eq!(client.harness.state().toasts.titles(), [""; 0]);
}
