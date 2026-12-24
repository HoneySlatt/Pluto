//! The live output of an open command row, through a server that streams it: what is subscribed to
//! and when it ends, what the row shows, and what a huge output costs.

use egui_kittest::kittest::{NodeT, Queryable};

use super::side_by_side::{both, child, content, list};
use super::*;

const METHOD: &str = "orchestration.subscribeCommandOutput";

fn streaming(desk: &mut Desk) {
    desk.app().state.config["environment"]["capabilities"]["commandOutputStreaming"] = json!(true);
}

fn command(thread: &str, id: &str, status: &str) -> Value {
    json!({"id": id, "threadId": thread, "type": "command_execution", "ordinal": 1,
        "status": status, "startedAt": AT, "updatedAt": AT, "input": format!("make {id}")})
}

/// The thread `a` with a running command `c`, its row open.
pub(super) fn watching() -> (Desk, String) {
    let mut desk = Desk::new();
    streaming(&mut desk);
    desk.update("turn-item.updated", command("a", "c", "running"));
    desk.sent();
    press(&mut desk, "make c");
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    (desk, key)
}

/// The streams opened, by key and payload, and the keys of those ended, since the last call.
fn streams(desk: &mut Desk) -> (Vec<(String, Value)>, Vec<String>) {
    let (mut opened, mut ended) = (Vec::new(), Vec::new());
    for action in desk.sent() {
        match action {
            Action::Stream {
                key,
                method: METHOD,
                payload,
            } => opened.push((key, payload)),
            Action::StopStream(key) if key.starts_with("command-output:") => ended.push(key),
            Action::Request { method, .. } => assert_ne!(method, "orchestration.getTurnItem"),
            _ => {}
        }
    }
    (opened, ended)
}

/// The keys of the streams opened since the last call, which are for `commands` and no other.
fn followed(desk: &mut Desk, commands: &[(&str, &str)]) -> Vec<String> {
    let (opened, ended) = streams(desk);
    assert_eq!(ended, [""; 0]);
    let mut payloads: Vec<&Value> = opened.iter().map(|(_, payload)| payload).collect();
    payloads.sort_by_key(|payload| payload["threadId"].to_string());
    let wanted = commands.iter();
    let wanted: Vec<Value> = wanted
        .map(|(thread, item)| json!({"threadId": thread, "itemId": item}))
        .collect();
    assert_eq!(payloads, wanted.iter().collect::<Vec<_>>());
    opened.into_iter().map(|(key, _)| key).collect()
}

pub(super) fn frame(kind: &str, text: &str, running: bool) -> Value {
    json!({"kind": kind, "text": text, "truncated": false, "running": running})
}

pub(super) fn output(desk: &mut Desk, key: &str, frame: Value) {
    desk.receive(Event::Data(Route::Rpc(key.into()), frame));
}

/// `from..to`, one a line.
fn lines(from: usize, to: usize) -> String {
    (from..to).map(|n| format!("line {n}\n")).collect()
}

/// The first and the last line of the output in sight.
fn in_sight(desk: &Desk) -> (usize, usize) {
    let shapes = desk.harness.output().shapes.iter();
    let numbers = shapes.filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => {
            let place = text.galley.rect.translate(text.pos.to_vec2());
            let seen = shape.clip_rect.shrink(2.0).intersects(place);
            let number = text.galley.text().strip_prefix("line ")?;
            seen.then(|| number.trim_matches(['\u{200b}', '\n']).parse().ok())?
        }
        _ => None,
    });
    let numbers: Vec<usize> = numbers.collect();
    let first = numbers.iter().min().expect("a line is in sight");
    (*first, *numbers.iter().max().expect("a line"))
}

fn wheel(desk: &mut Desk, at: egui::Pos2, by: f32) {
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: NONE,
    });
    desk.steps(20);
}

fn place(desk: &Desk, text: &str) -> egui::Rect {
    let texts = desk.texts();
    let found = texts.iter().find(|(shown, _)| shown.contains(text));
    found
        .unwrap_or_else(|| panic!("{text:?} is not shown: {texts:?}"))
        .1
}

/// Clicks the row of a command: the first of its texts, the opened one repeats it.
fn press(desk: &mut Desk, row: &str) {
    let at = place(desk, row).center();
    desk.click_at(at);
}

/// The height of the output, as its handle tells it.
fn height(desk: &Desk) -> f64 {
    let handle = desk.harness.get_by_label("Resize command output");
    handle.accesskit_node().numeric_value().expect("a height")
}

#[test]
fn an_open_row_streams_its_output_and_a_closed_one_does_not() {
    let (mut desk, key) = watching();
    assert!(desk.shows("Loading output…"));
    output(&mut desk, &key, frame("replace", "one\n", true));
    output(&mut desk, &key, frame("append", "two\n", true));
    assert!(desk.shows("one") && desk.shows("two") && !desk.shows("Loading output…"));
    // The command's progress changes its row, not its subscription.
    desk.update("turn-item.updated", command("a", "c", "running"));
    assert_eq!(streams(&mut desk), (vec![], vec![]));

    press(&mut desk, "make c");
    assert_eq!(streams(&mut desk), (vec![], vec![key.clone()]));
    // What was on its way when it closed, and its end, are nobody's.
    output(&mut desk, &key, frame("append", "late\n", true));
    output(&mut desk, &key, Value::Null);
    press(&mut desk, "make c");
    let again = followed(&mut desk, &[("a", "c")]).remove(0);
    assert_ne!(again, key);
    output(&mut desk, &key, frame("append", "late\n", true));
    // What it showed stays until the tail comes.
    assert!(desk.shows("two") && !desk.shows("late"));
    output(&mut desk, &again, frame("replace", "three\n", true));
    assert!(desk.shows("three") && !desk.shows("two"));
}

/// The final output ends the stream, and is there when the row opens again.
#[test]
fn a_finished_output_is_asked_for_once() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", "building\n", true));
    let mut done = command("a", "c", "failed");
    done["exitCode"] = json!(2);
    desk.update("turn-item.updated", done);
    output(&mut desk, &key, frame("replace", "broken\n", false));
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
    assert!(desk.shows("broken") && !desk.shows("building"));
    assert!(desk.shows("exit 2"));
    press(&mut desk, "make c");
    press(&mut desk, "make c");
    assert_eq!(streams(&mut desk), (vec![], vec![]));
    assert!(desk.shows("broken"));
}

#[test]
fn a_server_that_does_not_stream_is_asked_for_the_finished_output() {
    let mut desk = Desk::new();
    let mut done = command("a", "c", "completed");
    done["outputOmitted"] = json!(true);
    desk.update("turn-item.updated", done);
    desk.sent();
    press(&mut desk, "make c");
    let sent = desk.sent();
    let streamed = sent
        .iter()
        .any(|action| matches!(action, Action::Stream { method: METHOD, .. }));
    assert!(!streamed);
    let fetched = sent.iter().any(|action| {
        matches!(action, Action::Request { method: "orchestration.getTurnItem", payload, .. }
            if payload["itemId"] == "c")
    });
    assert!(fetched);
}

/// Another thread and a page over the threads end it; coming back asks for it again.
#[test]
fn an_output_out_of_sight_is_not_followed() {
    let (mut desk, key) = watching();
    desk.select("b");
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
    desk.select("a");
    press(&mut desk, "make c");
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    desk.app().open_settings();
    desk.steps(3);
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
    desk.app().settings_page = None;
    desk.steps(3);
    followed(&mut desk, &[("a", "c")]);
}

#[test]
fn a_connection_that_comes_back_is_asked_once() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", "before\n", true));
    desk.drop_connection();
    // The thread's content is there already, and the row still open.
    let again = followed(&mut desk, &[("a", "c")]).remove(0);
    assert_ne!(again, key);
    assert!(desk.shows("before"));
    output(&mut desk, &again, frame("replace", "after\n", true));
    assert!(desk.shows("after") && !desk.shows("before"));
}

#[test]
fn another_server_gets_nothing_of_the_last_one() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", "secret\n", true));
    desk.app().forget_server();
    desk.connect();
    desk.load();
    desk.open("b", json!({}));
    desk.open("a", json!({}));
    streaming(&mut desk);
    desk.update("turn-item.updated", command("a", "c", "running"));
    streams(&mut desk);
    // The same names, and nothing of what was under them.
    if !desk.shows("Loading output…") {
        press(&mut desk, "make c");
    }
    assert!(desk.shows("Loading output…") && !desk.shows("secret"));
}

/// The three texts that take an output's place, and a refusal.
#[test]
fn a_row_says_why_it_has_no_output() {
    let (mut desk, key) = watching();
    assert!(desk.shows("Loading output…"));
    output(&mut desk, &key, frame("replace", "", true));
    assert!(!desk.shows("Loading output…") && !desk.shows("No output."));
    output(&mut desk, &key, frame("replace", "", false));
    assert!(desk.shows("No output."));

    let (mut desk, key) = watching();
    let route = Route::Rpc(key.clone());
    desk.receive(Event::Failed(route, "Turn item not found.".into()));
    assert!(desk.shows("Couldn't load output: Turn item not found."));
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
    // Asked again when the row opens again, not at each frame.
    desk.steps(5);
    assert_eq!(streams(&mut desk), (vec![], vec![]));
    press(&mut desk, "make c");
    press(&mut desk, "make c");
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    assert!(desk.shows("Loading output…"));
    // A frame of a server to come says so, and keeps nothing half read.
    output(&mut desk, &key, json!({"kind": "patch", "running": true}));
    assert!(desk.shows("Couldn't load output: The server sent output"));
}

/// What came before a failure stays, and the failure is told under it.
#[test]
fn an_output_that_stops_says_so_under_its_text() {
    let (mut desk, key) = watching();
    let next = json!({"id": "n", "threadId": "a", "type": "assistant_message", "messageId": "n",
        "ordinal": 2, "status": "completed", "startedAt": AT, "updatedAt": AT, "text": "Next."});
    desk.update("turn-item.updated", next);
    output(&mut desk, &key, frame("replace", "building\n", true));
    let named = |desk: &Desk, name: &str| desk.harness.get_by_label(name).rect();
    let handle = named(&desk, "Resize command output");
    let room = place(&desk, "Next.").top() - handle.bottom();
    let refused = |key: &str| Event::Failed(Route::Rpc(key.into()), "Too many readers.".into());
    desk.receive(refused(&key));
    let told = "Couldn't load the rest of the output: Too many readers.";
    assert!(place(&desk, "building").bottom() <= place(&desk, told).top());
    let again = named(&desk, "Try again");
    assert!(place(&desk, told).bottom() <= again.top());
    let next = place(&desk, "Next.").top();
    assert!(next - again.bottom() >= room, "what follows makes room");
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
    desk.steps(5);
    assert_eq!(streams(&mut desk), (vec![], vec![]), "not at each frame");
    // Asked again, once, with the pointer then with the keyboard.
    desk.click("Try again");
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    assert!(desk.shows("building") && !desk.shows("Too many readers."));
    assert!(!desk.shows("Try again"));
    desk.receive(refused(&key));
    streams(&mut desk);
    desk.harness.get_by_label("Try again").focus();
    desk.steps(2);
    desk.key(egui::Key::Enter, NONE);
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    output(&mut desk, &key, frame("replace", "built\n", false));
    assert!(desk.shows("built") && !desk.shows("Couldn't load"));
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
}

/// The server always sends a final output: without it, what came is not known to be all.
#[test]
fn a_stream_that_ends_too_soon_is_a_failure() {
    for text in ["", "building\n"] {
        let (mut desk, key) = watching();
        if !text.is_empty() {
            output(&mut desk, &key, frame("replace", text, true));
        }
        output(&mut desk, &key, Value::Null);
        assert!(!desk.shows("Loading output…") && !desk.shows("No output."));
        assert!(desk.shows("The server stopped sending it."));
        assert_eq!(streams(&mut desk), (vec![], vec![key]));
        desk.steps(5);
        assert_eq!(streams(&mut desk), (vec![], vec![]));
        desk.click("Try again");
        let key = followed(&mut desk, &[("a", "c")]).remove(0);
        output(&mut desk, &key, frame("replace", "", false));
        assert!(desk.shows("No output.") && !desk.shows("Try again"));
    }
}

#[test]
fn each_thread_on_screen_shows_its_own_output() {
    let mut desk = both();
    streaming(&mut desk);
    for thread in ["a", "s"] {
        let id = format!("of-{thread}");
        desk.update_of(thread, "turn-item.updated", command(thread, &id, "running"));
    }
    desk.sent();
    press(&mut desk, "make of-a");
    let main = followed(&mut desk, &[("a", "of-a")]).remove(0);
    press(&mut desk, "make of-s");
    let panel = followed(&mut desk, &[("s", "of-s")]).remove(0);
    output(
        &mut desk,
        &panel,
        frame("replace", "from the panel\n", true),
    );
    output(&mut desk, &main, frame("replace", "from the main\n", true));
    assert!(place(&desk, "from the main").right() < place(&desk, "from the panel").left());
    press(&mut desk, "make of-a");
    assert_eq!(streams(&mut desk), (vec![], vec![main]));
    // Its tab in the back, the panel's thread is not drawn.
    desk.app().open_subagents();
    desk.steps(3);
    assert_eq!(streams(&mut desk), (vec![], vec![panel]));
}

/// A fork shows the commands of its source: beside it, one subscription serves both.
#[test]
fn a_command_shown_twice_is_followed_once() {
    let mut desk = Desk::new();
    list(&mut desk, child("s", "a"));
    streaming(&mut desk);
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    let inherited = json!({"visibleTurnItems": [{"position": 0, "visibility": "inherited",
        "sourceThreadId": "a", "sourceItemId": "c", "item": command("a", "c", "running")}]});
    content(&mut desk, "s", inherited);
    desk.update("turn-item.updated", command("a", "c", "running"));
    desk.sent();
    let places: Vec<egui::Rect> = desk
        .texts()
        .into_iter()
        .filter_map(|(text, rect)| (text == "make c").then_some(rect))
        .collect();
    assert_eq!(places.len(), 2);
    desk.click_at(places[0].center());
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    desk.click_at(places[1].center());
    assert_eq!(streams(&mut desk), (vec![], vec![]));
    output(&mut desk, &key, frame("replace", &lines(0, 100), true));
    let shown = |desk: &Desk| {
        let texts = desk.texts().into_iter();
        texts.filter(|(text, _)| text.contains("line 99")).count()
    };
    assert_eq!(shown(&desk), 2);
    // Each keeps its own place in it.
    let over = place(&desk, "line 95").center();
    wheel(&mut desk, over, 300.0);
    assert_eq!(shown(&desk), 1);
    // Closing one keeps it for the other.
    desk.click_at(places[0].center());
    assert_eq!(streams(&mut desk), (vec![], vec![]));
    desk.click_at(places[1].center());
    assert_eq!(streams(&mut desk), (vec![], vec![key]));
}

#[test]
fn an_output_follows_its_end_until_the_reader_scrolls_up() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", &lines(0, 200), true));
    assert_eq!(in_sight(&desk).1, 199);
    output(&mut desk, &key, frame("append", &lines(200, 300), true));
    let (first, last) = in_sight(&desk);
    assert_eq!(last, 299);
    let over = place(&desk, "line 290").center();
    let thread_top = place(&desk, "make c");
    wheel(&mut desk, over, 1000.0);
    let (read, _) = in_sight(&desk);
    assert!(read < first, "{read} {first}");
    // It stays there as more comes, and as the oldest lines go.
    output(&mut desk, &key, frame("append", &lines(300, 400), true));
    assert_eq!(in_sight(&desk).0, read);
    let mut long = lines(400, 430);
    long += &"x".repeat(63_000);
    long.push('\n');
    output(&mut desk, &key, frame("append", &long, true));
    assert_eq!(in_sight(&desk).0, read);
    assert!(!desk.shows("Earlier output not shown"), "it is far above");
    // The thread did not move meanwhile.
    assert_eq!(place(&desk, "make c"), thread_top);
    wheel(&mut desk, over, -1.0e6);
    output(&mut desk, &key, frame("append", &lines(430, 440), true));
    assert_eq!(in_sight(&desk).1, 439);
    // What was cut above is said at the top.
    wheel(&mut desk, over, 1.0e6);
    assert!(desk.shows("Earlier output not shown"));
}

/// The whole tail comes again when this machine was too slow to follow, when the connection comes
/// back, and at the end: who reads further up keeps the line that they read.
#[test]
fn a_tail_that_comes_again_leaves_the_reader_where_they_were() {
    let (mut desk, key) = watching();
    let numbered = |from, to| format!("start\n\n{}", lines(from, to));
    output(&mut desk, &key, frame("replace", &numbered(0, 300), true));
    let over = place(&desk, "line 290").center();
    wheel(&mut desk, over, 1003.0);
    let (read, _) = in_sight(&desk);
    let read = format!("line {read}");
    let seen = place(&desk, &read).top();
    assert!(read != "line 0" && read != "line 299");
    // To the pixel, which the text is aligned on.
    let stayed = |desk: &Desk, what: &str| {
        let now = place(desk, &read).top();
        assert!((now - seen).abs() < 1.0, "{what}: {seen} then {now}");
    };
    // More above, then less: the server dropped the first lines.
    for (from, to) in [(0, 400), (100, 500), (0, 300)] {
        output(&mut desk, &key, frame("replace", &numbered(from, to), true));
        stayed(&desk, &format!("{from}..{to}"));
    }
    let mut cut = frame("replace", &lines(120, 500), true);
    cut["truncated"] = json!(true);
    output(&mut desk, &key, cut);
    stayed(&desk, "cut");
    desk.drop_connection();
    let again = followed(&mut desk, &[("a", "c")]).remove(0);
    output(&mut desk, &again, frame("replace", "", true));
    output(&mut desk, &again, frame("append", &lines(90, 600), true));
    stayed(&desk, "connected again");
    output(
        &mut desk,
        &again,
        frame("replace", &numbered(0, 700), false),
    );
    stayed(&desk, "over");
    // Who follows the end still does.
    wheel(&mut desk, over, -1.0e6);
    assert_eq!(in_sight(&desk).1, 699);
}

/// At its end, the wheel is the thread's again.
#[test]
fn the_wheel_moves_the_thread_past_the_end_of_an_output() {
    let mut desk = Desk::new();
    streaming(&mut desk);
    desk.update("turn-item.updated", super::side_by_side::long("a"));
    let mut call = command("a", "c", "running");
    call["ordinal"] = json!(2);
    desk.update("turn-item.updated", call);
    desk.steps(5);
    desk.sent();
    press(&mut desk, "make c");
    let key = followed(&mut desk, &[("a", "c")]).remove(0);
    output(&mut desk, &key, frame("replace", &lines(300, 360), true));
    let thread = egui::pos2(300.0, 300.0);
    wheel(&mut desk, thread, -1.0e5);
    let row = place(&desk, "make c");
    let over = place(&desk, "line 350").center();
    wheel(&mut desk, over, 200.0);
    assert_eq!(place(&desk, "make c"), row);
    wheel(&mut desk, over, 1.0e5);
    assert_eq!(in_sight(&desk).0, 300);
    assert_eq!(place(&desk, "make c"), row);
    wheel(&mut desk, over, 60.0);
    let texts = desk.texts();
    let moved = texts.iter().find(|(text, _)| text == "make c");
    assert_ne!(moved.map(|(_, rect)| *rect), Some(row));
}

#[test]
fn an_output_is_read_and_resized_with_the_keyboard() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", &lines(0, 200), true));
    desk.harness.get_by_label("Output").focus();
    desk.steps(2);
    desk.key(egui::Key::Home, NONE);
    assert_eq!(in_sight(&desk).0, 0);
    desk.key(egui::Key::PageDown, NONE);
    let page = in_sight(&desk).0;
    assert!(page > 10, "{page}");
    desk.key(egui::Key::ArrowUp, NONE);
    assert!((1..page).contains(&in_sight(&desk).0));
    desk.key(egui::Key::End, NONE);
    assert_eq!(in_sight(&desk).1, 199);

    assert_eq!(height(&desk), 320.0);
    desk.harness.get_by_label("Resize command output").focus();
    desk.steps(2);
    desk.key(egui::Key::ArrowUp, NONE);
    assert_eq!(height(&desk), 304.0);
    desk.key(egui::Key::ArrowDown, NONE);
    desk.key(egui::Key::ArrowDown, NONE);
    assert_eq!(height(&desk), 336.0);
    assert_eq!(in_sight(&desk).1, 199, "it still follows its end");
    desk.key(egui::Key::End, NONE);
    let tallest = height(&desk);
    assert!(tallest > 400.0 && tallest <= 640.0, "{tallest}");
    desk.key(egui::Key::Home, NONE);
    assert_eq!(height(&desk), 16.0);
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(height(&desk), 320.0);
    // The keys were its own: the thread's row did not close.
    assert_eq!(streams(&mut desk), (vec![], vec![]));
}

#[test]
fn an_outputs_handle_is_dragged() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", &lines(0, 200), true));
    let row = place(&desk, "make c");
    let from = desk.harness.get_by_label("Resize command output").rect();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    let from = from.center();
    let to = from + egui::vec2(3.0, -100.0);
    desk.harness.event(egui::Event::PointerMoved(from));
    desk.steps(1);
    desk.harness.event(button(from, true));
    desk.steps(1);
    for step in 1..=5 {
        let at = from.lerp(to, step as f32 / 5.0);
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(1);
    }
    desk.harness.event(button(to, false));
    desk.steps(3);
    assert_eq!(height(&desk), 220.0);
    assert_eq!(place(&desk, "make c"), row, "the text above stayed");
    // Each event is a step of a quarter of a second here.
    let patient = |options: &mut egui::Options| {
        options.input_options.max_double_click_delay = 2.0;
    };
    desk.harness.ctx.options_mut(patient);
    desk.click_at(to);
    desk.click_at(to);
    assert_eq!(height(&desk), 320.0);
}

/// Megabytes without an end of line, thousands of frames at once: a bounded part is kept, and it is
/// wrapped once and laid out for the rows in sight alone, however many frames came.
#[test]
fn a_huge_output_costs_what_is_in_sight() {
    let (mut desk, key) = watching();
    output(&mut desk, &key, frame("replace", "", true));
    let chunk = format!("{}\u{1b}[32mé\u{fffd}\u{0}", "0123456789abcdef".repeat(64));
    for round in 0..3 {
        let before = desk.app().command_outputs.cost();
        for _ in 0..2000 {
            let more = frame("append", &chunk, true);
            desk.app().rpc_result(key.clone(), Ok(more));
        }
        desk.steps(1);
        let after = desk.app().command_outputs.cost();
        let [wrapped, rows, bytes] = [0, 1, 2].map(|n| after[n] - before[n]);
        assert!(wrapped <= 2 * 64 * 1024, "round {round}: {wrapped} wrapped");
        assert!(
            rows <= 20 && bytes <= 8 * 1024,
            "{rows} rows of {bytes} bytes"
        );
        assert!(rows > 10, "{rows} rows");
    }
    desk.steps(5);
    let before = desk.app().command_outputs.cost();
    desk.steps(1);
    let after = desk.app().command_outputs.cost();
    assert_eq!(after[0], before[0], "nothing came: nothing is read again");
    assert!(
        after[3] - before[3] <= 20,
        "nor walked, but what is in sight"
    );
    let causes = desk.harness.ctx.repaint_causes();
    let mine = |cause: &egui::RepaintCause| cause.file.contains("command_output");
    assert!(!causes.iter().any(mine), "{causes:?}");
}

/// What the next frames put on the clipboard, `Copy` being asked in the first one.
fn copied(desk: &mut Desk) -> Vec<String> {
    desk.harness.input_mut().events.push(egui::Event::Copy);
    let mut copied = Vec::new();
    for _ in 0..3 {
        desk.steps(1);
        let commands = &desk.harness.output().platform_output.commands;
        copied.extend(commands.iter().filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }));
    }
    copied
}

/// All of it is copied, as the command wrote it, without being laid out.
#[test]
fn select_all_takes_the_whole_output_and_lays_out_what_is_in_sight() {
    let (mut desk, key) = watching();
    let long = format!("{}\n", "word ".repeat(200));
    let whole = lines(0, 3000) + &long;
    output(&mut desk, &key, frame("replace", &whole, true));
    let select = |desk: &mut Desk, on: bool| {
        let plugin = desk.harness.ctx.plugin::<crate::ui::widgets::CopyCleanup>();
        plugin.lock().select_all = on;
    };
    select(&mut desk, true);
    desk.steps(2);
    let before = desk.app().command_outputs.cost();
    desk.steps(1);
    let after = desk.app().command_outputs.cost();
    let rows = after[1] - before[1];
    assert!((10..=20).contains(&rows), "{rows} rows laid out");
    let walked = after[3] - before[3];
    assert!(walked <= 20, "{walked} lines walked");
    let [text] = copied(&mut desk).try_into().expect("one copy");
    assert!(text.contains(whole.trim_end()), "{} bytes", text.len());
    assert_eq!(text.matches("line 2999").count(), 1);
    assert!(text.contains("make c"), "with the rest of the thread");
}

/// A selection that goes out of sight is still whole: its lines are the command's, however they
/// are wrapped.
#[test]
fn a_selection_survives_the_wheel() {
    let (mut desk, key) = watching();
    let long = "word ".repeat(40);
    let selected = format!("line 398\nline 399\n{long}\nlast");
    let text = lines(0, 400) + &format!("{long}\nlast\n");
    output(&mut desk, &key, frame("replace", &text, true));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    let from = place(&desk, "line 398").left_center();
    let to = place(&desk, "last").right_center();
    desk.harness.event(egui::Event::PointerMoved(from));
    desk.harness.event(button(from, true));
    desk.steps(1);
    for at in [from.lerp(to, 0.5), to] {
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(1);
    }
    desk.harness.event(button(to, false));
    desk.steps(2);
    assert_eq!(copied(&mut desk), [selected.as_str()]);
    wheel(&mut desk, from, 3000.0);
    assert!(in_sight(&desk).1 < 398);
    assert_eq!(copied(&mut desk), [selected]);
}

/// Rows closed or scrolled away keep their last output, up to a few.
#[test]
fn only_the_last_outputs_are_kept() {
    let mut desk = Desk::new();
    streaming(&mut desk);
    for n in 0..12 {
        let id = format!("c{n}");
        let shown = json!({"visibleTurnItems": [{"position": 0, "visibility": "local",
            "sourceThreadId": "a", "sourceItemId": id, "item": command("a", &id, "running")}]});
        content(&mut desk, "a", shown);
        for _ in 0..2 {
            press(&mut desk, &format!("make {id}"));
        }
        let (opened, ended) = streams(&mut desk);
        assert_eq!((opened.len(), ended.len()), (1, 1));
    }
    assert_eq!(desk.app().command_outputs.kept(), 8);
}
