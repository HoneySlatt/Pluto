//! The commands that step the effort, go round the terminals and find on the browser's page, by
//! the keys T3 gives them.

use super::*;
use crate::preview::{FakeBrowser, Found, Outcome};
use crate::ui::settings_parts::testing::{Client, Sent};
use crate::ui::terminal_drawer::{Drawer, Group};

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// T3's default bindings of these commands, as its server resolves them.
fn bindings() -> Value {
    let name = |name: &str| json!({"type": "identifier", "name": name});
    let not = |node: Value| json!({"type": "not", "node": node});
    let both = |left: Value, right: Value| json!({"type": "and", "left": left, "right": right});
    let either = json!({"type": "or", "left": not(name("editableFocus")),
        "right": name("composerFocus")});
    let effort = both(
        both(not(name("terminalFocus")), not(name("previewFocus"))),
        either,
    );
    let terminal = both(name("terminalFocus"), not(name("isMac")));
    let find = both(not(name("terminalFocus")), not(name("previewFocus")));
    let key = |command: &str, key: &str, held: &[&str], when: &Value| {
        let mut shortcut = json!({"key": key, "metaKey": false, "ctrlKey": false,
            "shiftKey": false, "altKey": false, "modKey": false});
        for held in held {
            shortcut[held] = json!(true);
        }
        json!({"command": command, "shortcut": shortcut, "whenAst": when})
    };
    json!([
        key("terminal.previous", "[", &["ctrlKey", "altKey"], &terminal),
        key("terminal.next", "]", &["ctrlKey", "altKey"], &terminal),
        key("preview.find", "f", &["modKey"], &name("previewFocus")),
        key("chat.find", "f", &["modKey"], &find),
        key(
            "composer.decreaseEffort",
            ",",
            &["ctrlKey", "shiftKey"],
            &effort
        ),
        key(
            "composer.increaseEffort",
            ".",
            &["ctrlKey", "shiftKey"],
            &effort
        ),
    ])
}

fn levels() -> Value {
    json!([
        {"id": "context", "label": "Context", "type": "select", "options": [
            {"id": "200k", "label": "200k", "isDefault": true}, {"id": "1m", "label": "1M"}]},
        {"id": "reasoningEffort", "label": "Reasoning", "type": "select",
            "promptInjectedValues": ["ultra"], "options": [
                {"id": "low", "label": "Low"},
                {"id": "medium", "label": "Medium", "isDefault": true},
                {"id": "high", "label": "High"},
                {"id": "ultra", "label": "Ultra"}]},
    ])
}

/// The thread `a` open on a model of `codex` with [`levels`].
fn client() -> Client {
    let mut client = Client::new("", egui::Vec2::new(1440.0, 900.0), None);
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [
        {"id": "p", "title": "App", "workspaceRoot": "/srv/app",
            "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z"}],
        "threads": [{"id": "a", "projectId": "p", "title": "Fix the build",
            "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z",
            "modelSelection": {"instanceId": "codex", "model": "gpt-6"}}]}});
    let app = client.app();
    app.state.shell(&shell).expect("the shell loads");
    app.state.config["keybindings"] = bindings();
    app.state.config["providers"] = json!([{"instanceId": "codex", "driver": "codex",
        "enabled": true, "installed": true, "status": "ready", "models": [
            {"slug": "gpt-6", "name": "GPT-6", "capabilities": {"optionDescriptors": levels()}}]}]);
    app.select_thread(Some("a".into()));
    client.steps(4);
    client
}

/// A press of `key`, which the layout has where a US keyboard has `physical`.
fn press(client: &mut Client, key: Key, physical: Option<Key>, modifiers: Modifiers) {
    for pressed in [true, false] {
        client.harness.event(egui::Event::Key {
            key,
            physical_key: physical,
            pressed,
            repeat: false,
            modifiers,
        });
    }
    client.steps(3);
}

fn up(client: &mut Client) {
    press(
        client,
        Key::Period,
        Some(Key::Period),
        CTRL | Modifiers::SHIFT,
    );
}

fn down(client: &mut Client) {
    press(
        client,
        Key::Comma,
        Some(Key::Comma),
        CTRL | Modifiers::SHIFT,
    );
}

fn options(client: &mut Client) -> Value {
    let selection = client.app().composer_model_selection(false);
    selection.options.unwrap_or_default()
}

#[test]
fn a_press_is_found_by_the_layouts_character_and_the_keys_own_symbol() {
    let shift = CTRL | Modifiers::SHIFT;
    let keys = |key, physical, modifiers| event_keys(key, physical, modifiers);
    // A US keyboard, whose Shift gives characters that egui may not name.
    assert_eq!(keys(Key::Comma, Some(Key::Comma), shift), [","]);
    let bracket = keys(Key::OpenCurlyBracket, Some(Key::OpenBracket), shift);
    assert_eq!(bracket, ["{", "["]);
    // Not every system says which key it is.
    assert_eq!(keys(Key::OpenCurlyBracket, None, shift), ["{", "["]);
    assert_eq!(keys(Key::CloseCurlyBracket, None, shift), ["}", "]"]);
    // A French one: "." is on the comma's key, "/" on the period's, "&" on the digit's.
    assert_eq!(keys(Key::Period, Some(Key::Comma), shift), [","]);
    assert_eq!(keys(Key::Slash, Some(Key::Period), shift), ["/", "."]);
    assert_eq!(keys(Key::Minus, Some(Key::Num6), CTRL), ["-", "6"]);
    // Letters are the layout's, never the place of the key.
    assert_eq!(keys(Key::A, Some(Key::Q), CTRL), ["a"]);
    assert_eq!(keys(Key::M, Some(Key::Semicolon), CTRL), ["m"]);
    // A zoom key of its own, and a named one.
    assert_eq!(keys(Key::Plus, Some(Key::CloseBracket), CTRL), ["+"]);
    assert_eq!(keys(Key::ArrowUp, Some(Key::Num8), CTRL), ["arrowup"]);
    assert_eq!(keys(Key::Insert, None, CTRL), Vec::<String>::new());
}

#[test]
fn the_effort_steps_through_the_levels_and_round_the_ends() {
    let mut client = client();
    let chosen = json!({"instanceId": "codex", "model": "gpt-6", "options": {"context": "1m"}});
    let chosen = serde_json::from_value(chosen).expect("a selection");
    client.app().composer_selection.insert("a".into(), chosen);
    let mut reached = Vec::new();
    for _ in 0..3 {
        up(&mut client);
        reached.push(options(&mut client)["reasoningEffort"].clone());
    }
    // From the default; the level that words in the message give is passed over.
    assert_eq!(reached, ["high", "low", "medium"]);
    for _ in 0..2 {
        down(&mut client);
        reached.push(options(&mut client)["reasoningEffort"].clone());
    }
    assert_eq!(reached[3..], ["low", "high"]);
    assert_eq!(options(&mut client)["context"], "1m", "the rest stays");

    // On a French keyboard the two are the same two keys.
    press(
        &mut client,
        Key::Period,
        Some(Key::Comma),
        CTRL | Modifiers::SHIFT,
    );
    assert_eq!(options(&mut client)["reasoningEffort"], "medium");
    press(
        &mut client,
        Key::Slash,
        Some(Key::Period),
        CTRL | Modifiers::SHIFT,
    );
    assert_eq!(options(&mut client)["reasoningEffort"], "high");
}

#[test]
fn the_effort_steps_from_the_composer_or_the_list_and_from_no_other_field() {
    let mut client = client();
    let editor = client.app().cite.editor_id.expect("the composer");
    client.harness.ctx.memory_mut(|m| m.request_focus(editor));
    client.steps(2);
    up(&mut client);
    assert_eq!(
        options(&mut client)["reasoningEffort"],
        "high",
        "the composer"
    );

    client.harness.ctx.memory_mut(|m| m.surrender_focus(editor));
    client.named("Fix the build, App").focus();
    client.steps(3);
    assert_eq!(client.focused().as_deref(), Some("Fix the build, App"));
    up(&mut client);
    assert_eq!(
        options(&mut client)["reasoningEffort"],
        "low",
        "a line of the list"
    );

    client.app().state.config["threadFind"] = json!(true);
    client.app().open_thread_find();
    client.steps(3);
    assert!(client.harness.ctx.text_edit_focused());
    up(&mut client);
    assert_eq!(
        options(&mut client)["reasoningEffort"],
        "low",
        "another field"
    );
}

/// The message that the level would be for is not the composer's then.
#[test]
fn the_effort_waits_for_the_composer_to_have_a_message() {
    let mut client = client();
    let ctx = client.harness.ctx.clone();
    let queued = crate::ui::queue::QueuedRun {
        run_id: "queued".into(),
        text: "Then the docs".into(),
        attachments: Vec::new(),
    };
    client.app().begin_queued_edit(&ctx, "a", &queued);
    up(&mut client);
    assert_eq!(options(&mut client), Value::Null, "a message of the queue");
    client.app().end_queued_edit(&ctx);

    let at = "2026-12-01T10:00:00Z";
    let asked = json!({"id": "i", "threadId": "a", "type": "user_input_request", "ordinal": 1,
        "status": "waiting", "startedAt": at, "updatedAt": at, "requestId": "r", "questions": [
            {"id": "q", "header": "Tests", "question": "Which tests?",
                "options": [{"label": "Unit"}, {"label": "Interface"}]}]});
    let holds = |client: &mut Client, status: &str| {
        let detail = json!({"kind": "snapshot", "snapshotSequence": 3, "projection": {
            "thread": {"id": "a"}, "turnItems": [asked], "visibleTurnItems": [asked],
            "runtimeRequests": [{"id": "r", "kind": "user_input", "status": status,
                "createdAt": at, "responseCapability": {"type": "live"}}]}});
        let state = &mut client.app().state;
        state.thread("a", &detail).expect("the thread loads");
        client.steps(3);
    };
    holds(&mut client, "pending");
    assert!(client.mentions("Which tests?"), "{:?}", client.texts());
    up(&mut client);
    assert_eq!(options(&mut client), Value::Null, "a question");
    holds(&mut client, "resolved");
    up(&mut client);
    assert_eq!(options(&mut client)["reasoningEffort"], "high");
}

#[test]
fn a_model_without_two_levels_keeps_its_effort() {
    let selection = crate::model::ModelSelection::default();
    let model = |descriptor: Value| json!({"capabilities": {"optionDescriptors": [descriptor]}});
    let select =
        |id: &str, options: Value| model(json!({"id": id, "type": "select", "options": options}));
    let step = |model: &Value| crate::ui::pickers::reasoning_step(model, &selection, true);
    let two = json!([{"id": "low"}, {"id": "high"}]);
    for strange in [
        Value::Null,
        json!({"capabilities": {"optionDescriptors": "none"}}),
        select("context", two.clone()),
        select("effort", json!([{"id": "low"}])),
        select("effort", json!([])),
        model(json!({"id": "thinking", "type": "boolean"})),
    ] {
        assert!(step(&strange).is_none(), "{strange}");
    }
    // Without a level chosen or by default, the first.
    let next = step(&select("effort", two.clone())).expect("a level");
    assert_eq!(next.options, Some(json!({"effort": "low"})));
    let mut told = select("depth", two);
    told["capabilities"]["optionDescriptors"][0]["role"] = json!("reasoning");
    assert!(step(&told).is_some(), "an agent that says which it is");
}

#[test]
fn the_keys_go_round_the_terminals_of_the_drawer_then_of_the_panel() {
    let mut client = client();
    let group = |ids: &[&str]| Group {
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        vertical: false,
    };
    let drawer = Drawer {
        open: true,
        height: 300.0,
        groups: vec![group(&["one", "two"]), group(&["three"])],
        active: "one".into(),
    };
    let app = client.app();
    app.drawers.insert("a".into(), drawer);
    app.focus_drawer("a");
    client.steps(4);
    let alt = CTRL | Modifiers::ALT;
    let next = |client: &mut Client| {
        press(client, Key::CloseBracket, Some(Key::CloseBracket), alt);
        client.app().focused_terminal()
    };
    let previous = |client: &mut Client| {
        press(client, Key::OpenBracket, Some(Key::OpenBracket), alt);
        client.app().focused_terminal()
    };
    assert_eq!(client.app().focused_terminal().as_deref(), Some("one"));
    let reached = [(); 3].map(|()| next(&mut client).expect("a terminal"));
    assert_eq!(reached, ["two", "three", "one"]);
    assert_eq!(previous(&mut client).as_deref(), Some("three"));

    // The panel's terminals have their own round, over its tabs.
    let terminal = |id: &str, number, split: &[&str]| PanelTab::Terminal {
        id: id.into(),
        number,
        split: split.iter().map(|id| (*id).to_owned()).collect(),
        active: 0,
        vertical: false,
    };
    let panel = client.app().panel_mut().expect("the thread's panel");
    panel.open = true;
    panel.tabs = vec![
        terminal("four", 1, &["five"]),
        PanelTab::Diff,
        terminal("six", 2, &[]),
    ];
    panel.active = 0;
    client.app().focus_panel_terminal();
    client.steps(4);
    let reached = [(); 3].map(|()| next(&mut client).expect("a terminal"));
    assert_eq!(reached, ["five", "six", "four"]);
    assert_eq!(client.app().panel().active, 0);
    assert_eq!(previous(&mut client).as_deref(), Some("six"));
    let active = client.app().drawers["a"].active.clone();
    assert_eq!(active, "three", "the drawer stays where it was");
}

#[test]
fn the_terminals_keys_are_nothing_to_the_rest_of_the_window() {
    let mut client = client();
    let drawer = Drawer {
        open: true,
        height: 300.0,
        groups: vec![Group {
            ids: vec!["one".into(), "two".into()],
            vertical: false,
        }],
        active: "one".into(),
    };
    client.app().drawers.insert("a".into(), drawer);
    client.steps(3);
    let editor = client.app().cite.editor_id.expect("the composer");
    client.harness.ctx.memory_mut(|m| m.request_focus(editor));
    client.steps(2);
    let alt = CTRL | Modifiers::ALT;
    press(&mut client, Key::CloseBracket, Some(Key::CloseBracket), alt);
    assert_eq!(client.app().drawers["a"].active, "one");
}

/// A thread's keys are for its own terminals, whichever has the keyboard.
#[test]
fn a_terminal_of_another_thread_is_not_gone_round_from() {
    let mut client = client();
    let two = json!({"kind": "thread.updated", "sequence": 3, "thread": {"id": "b",
        "projectId": "p", "title": "Another", "createdAt": "2026-12-01T10:00:00Z",
        "updatedAt": "2026-12-01T10:00:00Z",
        "modelSelection": {"instanceId": "codex", "model": "gpt-6"}}});
    client.app().load_offline_shell(&two).expect("the item");
    let drawer = Drawer {
        open: true,
        height: 300.0,
        groups: vec![Group {
            ids: vec!["one".into(), "two".into()],
            vertical: false,
        }],
        active: "one".into(),
    };
    client.app().drawers.insert("a".into(), drawer);
    client.app().focus_drawer("a");
    client.steps(4);
    assert_eq!(client.app().focused_terminal().as_deref(), Some("one"));
    // Before the next frame takes the keyboard from it.
    client.app().select_thread(Some("b".into()));
    assert!(client.app().terminal_focused());
    assert_eq!(client.app().focused_terminal(), None);
}

/// The panel open on a page of the browser, which has the keyboard.
fn browsing() -> (Client, FakeBrowser) {
    let mut client = client();
    let (preview, browser) = FakeBrowser::new();
    let app = client.app();
    app.preview.engine = Some(preview);
    let panel = app.panel_mut().expect("the thread's panel");
    panel.open = true;
    panel.show(PanelTab::Browser { id: 1 }, |_| false);
    browser.show(1, "http://localhost:5173/");
    client.steps(3);
    client.click_at(egui::Pos2::new(1300.0, 500.0));
    browser.searches();
    (client, browser)
}

#[test]
fn ctrl_f_on_the_page_finds_in_it() {
    let (mut client, browser) = browsing();
    press(&mut client, Key::F, Some(Key::F), CTRL);
    assert!(client.shows("Find in page"), "{:?}", client.texts());
    assert_eq!(browser.searches(), [], "nothing to find yet");
    client.type_text("cart");
    let asked = browser.searches();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (first, query, from, step) = asked[0].clone();
    assert_eq!((query.as_str(), from, step), ("cart", 0, 0));

    // The page answers one search at a time: what is typed meanwhile is searched after it.
    client.type_text("s");
    client.type_text("!");
    assert_eq!(browser.searches(), []);
    browser.answer_search(1, first, 1, 3);
    client.steps(2);
    let asked = browser.searches();
    let [(second, query, 0, 0)] = &asked[..] else {
        panic!("{asked:?}")
    };
    assert_eq!(query, "carts!");
    browser.answer_search(1, *second, 2, 3);
    client.steps(2);
    assert!(client.shows("2/3"), "{:?}", client.texts());

    // Enter goes on, Shift+Enter back, and presses add up while the page searches.
    press(&mut client, Key::Enter, None, Modifiers::NONE);
    press(&mut client, Key::Enter, None, Modifiers::NONE);
    client
        .harness
        .key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    client.steps(2);
    press(&mut client, Key::Enter, None, Modifiers::NONE);
    let asked = browser.searches();
    let [(third, _, 2, 1)] = asked[..] else {
        panic!("{asked:?}")
    };
    browser.answer_search(1, third, 3, 3);
    client.steps(2);
    let asked = browser.searches();
    assert!(matches!(asked[..], [(_, _, 3, 1)]), "{asked:?}");
    browser.answer_search(1, asked[0].0, 1, 3);
    client.steps(2);
    assert!(client.shows("1/3"));

    // An answer to another search is not this one's.
    browser.answer_search(1, first, 9, 9);
    client.steps(2);
    assert!(client.shows("1/3"));
}

#[test]
fn escape_closes_the_find_and_gives_the_page_the_keyboard_back() {
    let (mut client, browser) = browsing();
    press(&mut client, Key::F, Some(Key::F), CTRL);
    client.type_text("cart");
    let asked = browser.searches();
    browser.answer_search(1, asked[0].0, 0, 0);
    client.steps(2);
    assert!(client.shows("0/0"));
    client.press(Key::Escape);
    assert!(!client.shows("0/0"));
    let asked = browser.searches();
    let [(_, query, 0, 0)] = &asked[..] else {
        panic!("the marks stay: {asked:?}")
    };
    assert!(query.is_empty());
    let ctx = client.harness.ctx.clone();
    assert!(
        client.app().web_page_focused(&ctx),
        "the page has the keyboard"
    );
    // The next one opens it again.
    press(&mut client, Key::F, Some(Key::F), CTRL);
    assert!(client.shows("Find in page"));
}

/// Both finds are open: the key closes the one that has the keyboard.
#[test]
fn escape_in_the_pages_find_leaves_the_threads_open() {
    let (mut client, _browser) = browsing();
    client.app().state.config["threadFind"] = json!(true);
    client.app().open_thread_find();
    client.steps(3);
    client.app().find_on_page();
    client.steps(3);
    client.press(Key::Escape);
    assert!(!client.shows("Find in page"));
    assert!(client.app().find.is_open());
    // The page has the keyboard now, and its keys.
    let ctx = client.harness.ctx.clone();
    assert!(client.app().web_page_focused(&ctx));
}

#[test]
fn a_press_on_the_find_is_not_the_pages() {
    let (mut client, browser) = browsing();
    client.app().find_on_page();
    client.steps(3);
    let texts = client.texts();
    let hint = texts.iter().find(|(text, _)| text == "Find in page");
    let bar = hint.expect("the bar").1.center();
    client.click_at(bar);
    assert!(!browser.pressed(), "on the bar");
    client.click_at(bar + egui::vec2(0.0, 100.0));
    assert!(browser.pressed(), "beside it");
}

#[test]
fn a_page_that_fails_has_nothing_to_find_in() {
    let (mut client, browser) = browsing();
    client.app().find_on_page();
    client.steps(3);
    client.type_text("cart");
    browser.searches();
    browser.change(1, |state| state.error = Some("The page is gone".into()));
    client.steps(3);
    assert!(client.shows("The page is gone") && !client.shows("cart"));
    // Nor does the bar come back, or take Escape, with a page that loads.
    browser.change(1, |state| state.error = None);
    client.steps(3);
    assert!(!client.shows("cart") && !client.app().page_find_takes_escape());
}

/// Neither is a page without a match.
#[test]
fn a_search_without_an_answer_is_told_and_made_again() {
    for (outcome, said) in [
        (Outcome::Late, "Took too long"),
        (Outcome::Failed, "Search failed"),
    ] {
        let (mut client, browser) = browsing();
        press(&mut client, Key::F, Some(Key::F), CTRL);
        client.type_text("cart");
        browser.end_search(1, browser.searches()[0].0, outcome);
        client.steps(2);
        assert!(client.shows(said), "{:?}", client.texts());
        assert!(!client.shows("0/0"));
        // There is no match to go to: Enter searches too.
        let mut asked = Vec::new();
        for key in [true, false] {
            if key {
                press(&mut client, Key::Enter, None, Modifiers::NONE);
            } else {
                client.click("Retry");
            }
            asked = browser.searches();
            assert!(
                matches!(&asked[..], [(_, query, 0, 0)] if query == "cart"),
                "{asked:?}"
            );
            browser.end_search(1, asked[0].0, outcome);
            client.steps(2);
            assert_eq!(browser.searches(), []);
        }
        client.click("Retry");
        browser.answer_search(1, asked[0].0 + 1, 1, 3);
        client.steps(2);
        assert!(client.shows("1/3") && !client.shows(said));
    }
}

/// `editableFocus`: a page may be writing, so that a key for the rest of the window is not taken
/// from it.
#[test]
fn a_page_with_the_keyboard_is_a_field_to_the_shortcuts() {
    let (mut client, _browser) = browsing();
    let editable = json!({"type": "identifier", "name": "editableFocus"});
    let bound = json!({"command": "preview.find", "shortcut": {"key": "g", "modKey": true},
        "whenAst": {"type": "not", "node": editable}});
    client.app().state.config["keybindings"] = json!([bound]);
    press(&mut client, Key::G, Some(Key::G), CTRL);
    assert!(!client.shows("Find in page"));
    let page = client
        .harness
        .ctx
        .memory(|m| m.focused())
        .expect("the page");
    client.harness.ctx.memory_mut(|m| m.surrender_focus(page));
    client.steps(2);
    press(&mut client, Key::G, Some(Key::G), CTRL);
    assert!(client.shows("Find in page"));
}

/// The window's shortcuts wait while a page has the keyboard: the key is the page's.
#[test]
fn a_page_with_the_keyboard_gets_the_keys_of_shortcuts() {
    let (mut client, browser) = browsing();
    let bound = json!({"command": "sidebar.toggle", "shortcut": {"key": "b", "modKey": true}});
    client.app().state.config["keybindings"] = json!([bound]);
    let open = client.app().sidebar_open;
    press(&mut client, Key::B, Some(Key::B), CTRL);
    assert_eq!(client.app().sidebar_open, open, "the sidebar stays");
    let keys = browser.keys();
    let told: Vec<_> = keys.iter().map(|k| (k.key.as_str(), k.pressed)).collect();
    assert_eq!(told, [("b", true), ("b", false)]);
    let zoom = client.harness.ctx.zoom_factor();
    press(&mut client, Key::Minus, Some(Key::Minus), CTRL);
    client.steps(2);
    assert_eq!(client.harness.ctx.zoom_factor(), zoom, "the window's size");
    assert_eq!(browser.keys().len(), 2);

    // Shift+Escape gives the keyboard back: the shortcut is Pluto's again.
    press(&mut client, Key::Escape, None, Modifiers::SHIFT);
    press(&mut client, Key::B, Some(Key::B), CTRL);
    assert_ne!(client.app().sidebar_open, open);
    assert!(browser.keys().is_empty());
}

/// A page that loses the keyboard while a key is down hears it go up.
#[test]
fn a_key_does_not_stay_down_on_a_page_left() {
    let (mut client, browser) = browsing();
    client.harness.event(egui::Event::Key {
        key: Key::W,
        physical_key: Some(Key::W),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    client.steps(2);
    assert_eq!(browser.keys().len(), 1);
    client.app().panel_mut().expect("the panel").open = false;
    client.steps(3);
    let keys = browser.keys();
    let told: Vec<_> = keys.iter().map(|k| (k.key.as_str(), k.pressed)).collect();
    assert_eq!(told, [("w", false)]);
}

#[test]
fn a_page_that_reloads_is_searched_again() {
    let (mut client, browser) = browsing();
    press(&mut client, Key::F, Some(Key::F), CTRL);
    client.type_text("cart");
    let asked = browser.searches();
    browser.answer_search(1, asked[0].0, 2, 3);
    client.steps(2);
    browser.load(1, true);
    client.steps(2);
    press(&mut client, Key::Enter, None, Modifiers::NONE);
    assert_eq!(browser.searches(), [], "not while it loads");
    browser.load(1, false);
    client.steps(2);
    let asked = browser.searches();
    assert!(
        matches!(&asked[..], [(_, query, 0, 0)] if query == "cart"),
        "{asked:?}"
    );
}

#[test]
fn the_find_closes_with_the_tab_it_searches() {
    let (mut client, browser) = browsing();
    press(&mut client, Key::F, Some(Key::F), CTRL);
    client.type_text("cart");
    browser.searches();
    let panel = client.app().panel_mut().expect("the panel");
    panel.show(PanelTab::Browser { id: 2 }, |_| false);
    browser.show(2, "http://localhost:4000/");
    client.steps(3);
    assert!(!client.shows("cart"));
    let asked = browser.searches();
    assert!(matches!(&asked[..], [(_, query, 0, 0)] if query.is_empty()));

    client.app().find_on_page();
    client.steps(2);
    assert!(client.shows("Find in page"));
    client.app().panel_mut().expect("the panel").open = false;
    client.steps(3);
    client.app().panel_mut().expect("the panel").open = true;
    client.steps(3);
    assert!(!client.shows("Find in page"), "the panel closed on it");
}

#[test]
fn ctrl_f_in_the_composer_leaves_the_page_alone() {
    let (mut client, _browser) = browsing();
    client.app().state.config["threadFind"] = json!(true);
    let editor = client.app().cite.editor_id.expect("the composer");
    client.harness.ctx.memory_mut(|m| m.request_focus(editor));
    client.steps(2);
    press(&mut client, Key::F, Some(Key::F), CTRL);
    assert!(!client.shows("Find in page"));
    assert!(client.app().find.is_open(), "the thread's find");
}

#[test]
fn a_page_that_cannot_be_searched_says_so() {
    let (mut client, browser) = browsing();
    browser.show(1, "about:blank");
    client.steps(2);
    client.app().find_on_page();
    client.steps(2);
    let said = "Find on page isn't available for this page";
    assert_eq!(client.toasts(), [said]);
    assert_eq!(browser.searches(), []);
}

#[test]
fn the_palette_has_the_find_while_the_browser_is_open() {
    const FIND: &str = "Find on page in browser";
    let (mut client, _browser) = browsing();
    press(&mut client, Key::K, Some(Key::K), CTRL);
    client.app().toggle_palette(View::Root);
    client.steps(3);
    client.type_text("find on page");
    assert!(client.shows(FIND), "{:?}", client.texts());
    assert!(client.shows("Ctrl+F"));
    client.press(Key::Enter);
    client.steps(2);
    assert!(client.shows("Find in page"), "{:?}", client.texts());

    client.app().panel_mut().expect("the panel").open = false;
    client.app().toggle_palette(View::Root);
    client.steps(3);
    client.type_text("find on page");
    assert!(!client.shows(FIND));
}

/// The rows of the shortcuts' page that a server which sent `bindings` has.
fn rows(bindings: &Value) -> Vec<crate::ui::keybindings::KbRow> {
    crate::ui::keybindings::build_rows(bindings, crate::ui::settings::when_expression)
}

#[test]
fn the_page_of_shortcuts_has_each_command_that_the_server_knows() {
    let all = rows(&bindings());
    let of = |command: &str| all.iter().find(|row| row.command == command);
    for (command, key) in [
        ("terminal.previous", "ctrl+alt+["),
        ("terminal.next", "ctrl+alt+]"),
        ("preview.find", "mod+f"),
        ("composer.decreaseEffort", "ctrl+shift+,"),
        ("composer.increaseEffort", "ctrl+shift+."),
        ("thread.toggleRead", ""),
        ("thread.regenerateTitle", ""),
        ("thread.stop", ""),
    ] {
        let row = of(command).unwrap_or_else(|| panic!("no {command}"));
        assert_eq!(row.key, key, "{command}");
        assert!(!row.custom, "{command} is a default: {}", row.when);
    }
    // One from before them would refuse a shortcut for them.
    let older = rows(&json!([{"command": "terminal.new", "shortcut": {"key": "n"}}]));
    assert!(older.iter().any(|row| row.command == "thread.stop"));
    assert!(!older.iter().any(|row| row.command == "thread.toggleRead"));
    assert!(!older.iter().any(|row| row.command == "preview.find"));
}

#[test]
fn a_command_without_a_shortcut_is_found_and_given_one_in_place() {
    let mut client = client();
    client.open(2);
    client.sent();
    client.app().settings_search = "toggle read".into();
    client.steps(3);
    let title = "Thread: Toggle Read/Unread";
    client.click(title);
    client.steps(6);
    let name = "Shortcut for Thread: Toggle Read/Unread: Unassigned";
    client.click_named(name);
    press(&mut client, Key::U, Some(Key::U), CTRL | Modifiers::ALT);
    client.click_named("Save");
    let sent = client.sent();
    let saved = sent.iter().find_map(|sent| match sent {
        Sent::Request("server.upsertKeybinding", _, payload) => Some(payload.clone()),
        _ => None,
    });
    let wanted = json!({"command": "thread.toggleRead", "key": "mod+alt+u"});
    assert_eq!(saved, Some(wanted), "{sent:?}");
}

#[test]
fn a_search_finds_only_the_commands_that_the_server_knows() {
    let mut client = client();
    let titles = |client: &mut Client| {
        let found = client.app().search_settings("effort");
        let titles = found.into_iter().map(|found| found.title);
        titles
            .filter(|title| title.starts_with("Composer:"))
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&mut client).len(), 3);
    client.app().state.config["keybindings"] = json!([]);
    assert_eq!(titles(&mut client), ["Composer: Effort"]);
}

impl FakeBrowser {
    fn answer_search(&self, tab: u64, asked: u64, active: usize, matches: usize) {
        self.end_search(tab, asked, Outcome::Matches { active, matches });
    }

    fn end_search(&self, tab: u64, asked: u64, outcome: Outcome) {
        self.change(tab, |state| state.found = Some(Found { asked, outcome }));
    }

    fn show(&self, tab: u64, url: &str) {
        self.change(tab, |state| state.url = url.into());
    }

    fn load(&self, tab: u64, loading: bool) {
        self.change(tab, |state| state.loading = loading);
    }
}
