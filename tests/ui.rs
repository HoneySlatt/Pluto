//! Interaction checks against synthetic data, rendered headlessly.
use eframe::egui;
use egui_kittest::Harness;
use pluto::app::{App, Options};
use serde_json::{Value, json};

fn at(minutes_ago: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(minutes_ago))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn thread(id: &str, title: &str, minutes_ago: i64) -> Value {
    json!({"id": id, "projectId": "p", "title": title, "createdAt": at(minutes_ago),
        "updatedAt": at(minutes_ago), "latestUserMessageAt": at(minutes_ago), "branch": "main",
        "modelSelection": {"instanceId": "codex", "model": "gpt"}, "runtimeMode": "full-access",
        "hasPendingApprovals": false, "hasPendingUserInput": false})
}

/// Frames until no image the UI asked for is still decoding, then one more to draw them: egui's
/// image loader decodes each on a thread of its own (Antigravity's mark, a PNG among SVGs), so a
/// fixed count of frames races it on a loaded machine.
fn run_until_images_decode(harness: &mut Harness<'static, App>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while harness.ctx.has_pending_images() {
        assert!(
            std::time::Instant::now() < deadline,
            "images still decoding after 10 s"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        harness.step();
    }
    harness.step();
}

fn harness() -> Harness<'static, App> {
    harness_with(
        json!([{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}]),
        json!([
            thread("a", "Newest thread", 5),
            thread("b", "Older thread", 90)
        ]),
    )
}

fn harness_with(projects: Value, threads: Value) -> Harness<'static, App> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|cc| {
            App::new(
                cc,
                Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: true,
                },
            )
        });
    let config = json!({"type": "snapshot", "config": {"providers": [], "settings": {}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": projects, "threads": threads}});
    harness.state_mut().load_offline(&config, &shell).unwrap();
    harness.run_steps(3);
    harness
}

/// The texts drawn last frame, with where they were drawn.
fn shown_texts(harness: &Harness<'static, App>) -> Vec<(String, egui::Rect)> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

fn find_text(harness: &Harness<'static, App>, label: &str) -> Option<egui::Rect> {
    shown_texts(harness)
        .into_iter()
        .find(|(text, _)| text == label)
        .map(|(_, rect)| rect)
}

fn click(harness: &mut Harness<'static, App>, pos: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(pos));
    harness.run_steps(1);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run_steps(2);
}

#[test]
fn clicking_a_sidebar_card_opens_its_thread() {
    let mut harness = harness();
    // Cards start at y = 210 and repeat every 83px; the newest thread leads.
    click(&mut harness, egui::pos2(60.0, 210.0 + 83.0 + 40.0));
    assert_eq!(harness.state().selected_thread_id(), Some("b"));
    click(&mut harness, egui::pos2(60.0, 248.0));
    assert_eq!(harness.state().selected_thread_id(), Some("a"));
}

#[test]
fn sidebar_cards_draw_provider_marks_for_all_supported_drivers() {
    let drivers = [
        "codex",
        "claudeAgent",
        "cursor",
        "grok",
        "opencode",
        "antigravity",
        "kimiCode",
        "mistralVibe",
        "zcode",
    ];
    let providers: Vec<Value> = drivers
        .iter()
        .map(|driver| json!({"instanceId": format!("custom-{driver}"), "driver": driver}))
        .collect();
    let threads: Vec<Value> = drivers
        .iter()
        .enumerate()
        .map(|(i, driver)| {
            let mut thread = thread(driver, driver, i as i64 + 1);
            thread["modelSelection"]["instanceId"] = json!(format!("custom-{driver}"));
            thread
        })
        .collect();
    let mut harness = harness();
    // Nine cards from y = 176 run past 900px; the window grows to show them all.
    harness.set_size(egui::vec2(1440.0, 1100.0));
    let config = json!({"type": "snapshot", "config": {"providers": providers, "settings": {}}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": threads}});
    harness.state_mut().load_offline(&config, &shell).unwrap();
    harness.run_steps(5);
    run_until_images_decode(&mut harness);
    for (i, driver) in drivers.iter().enumerate() {
        let slot = egui::Rect::from_min_size(
            egui::pos2(216.0, 224.0 + i as f32 * 83.0),
            egui::vec2(28.0, 25.0),
        );
        assert!(
            harness.output().shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect)
                    if rect.brush.is_some() && slot.contains_rect(rect.rect))
            }),
            "missing sidebar provider mark for {driver}"
        );
    }
}

#[test]
fn dragging_the_sidebar_edge_resizes_it() {
    let mut harness = harness();
    assert_eq!(harness.state().sidebar_width(), 256.0);
    // The handle straddles the edge at x = 256; drag it 64px right.
    harness.event(egui::Event::PointerMoved(egui::pos2(257.0, 400.0)));
    harness.run_steps(1);
    harness.event(egui::Event::PointerButton {
        pos: egui::pos2(257.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(1);
    for x in [280.0, 300.0, 320.0] {
        harness.event(egui::Event::PointerMoved(egui::pos2(x, 400.0)));
        harness.run_steps(1);
    }
    harness.event(egui::Event::PointerButton {
        pos: egui::pos2(320.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    assert_eq!(harness.state().sidebar_width(), 320.0);
    // Past the maximum it stops at 420px.
    harness.event(egui::Event::PointerMoved(egui::pos2(321.0, 400.0)));
    harness.run_steps(1);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: egui::pos2(321.0, 400.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        if pressed {
            harness.run_steps(1);
            harness.event(egui::Event::PointerMoved(egui::pos2(700.0, 400.0)));
        }
        harness.run_steps(1);
    }
    assert_eq!(harness.state().sidebar_width(), 420.0);
}

#[test]
fn worked_for_row_toggles_the_turn_fold() {
    let mut harness = harness();
    click(&mut harness, egui::pos2(60.0, 248.0));
    let item = |id: &str, kind: &str, minutes_ago: i64, extra: Value| {
        let mut item = json!({"id": id, "threadId": "a", "runId": "t", "ordinal": 0,
            "status": "completed", "startedAt": at(minutes_ago), "updatedAt": at(minutes_ago),
            "type": kind});
        for (key, value) in extra.as_object().unwrap() {
            item[key] = value.clone();
        }
        json!({"position": 0, "visibility": "local", "sourceThreadId": "a",
            "sourceItemId": id, "item": item})
    };
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "visibleTurnItems": [
            item("u", "user_message", 10, json!({"messageId": "u", "text": "Hi",
                "inputIntent": "turn_start", "attachments": []})),
            item("x", "command_execution", 8, json!({"input": "ls"})),
            item("m", "assistant_message", 6, json!({"messageId": "m", "text": "Done",
                "streaming": false})),
        ],
        "updatedAt": at(5)}});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(3);
    // The fold row sits under the user bubble (y ≈ 74..149) at y ≈ 165..201.
    click(&mut harness, egui::pos2(500.0, 180.0));
    assert_eq!(harness.state().expanded_turns(), 1);
    click(&mut harness, egui::pos2(500.0, 180.0));
    assert_eq!(harness.state().expanded_turns(), 0);
}

#[test]
fn double_clicking_a_card_starts_renaming() {
    let mut harness = harness();
    // egui counts clicks against time since start; let the clock pass the
    // double-click window first.
    harness.run_steps(60);
    let pos = egui::pos2(60.0, 248.0);
    harness.event(egui::Event::PointerMoved(pos));
    harness.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run_steps(1);
    }
    harness.run_steps(2);
    assert_eq!(harness.state().renaming_thread(), Some("a"));
}

#[test]
fn project_scope_filters_the_thread_list() {
    let mut other = thread("c", "Other project thread", 30);
    other["projectId"] = json!("q");
    let mut harness = harness_with(
        json!([{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"},
            {"id": "q", "title": "Second", "workspaceRoot": "/fixture/second"}]),
        json!([thread("a", "Newest thread", 5), other]),
    );
    // Scope row, then the second project row: "All projects" spans
    // y = 218..246 and project rows (most recent first) follow every 32px.
    click(&mut harness, egui::pos2(40.0, 152.0));
    click(&mut harness, egui::pos2(100.0, 294.0));
    click(&mut harness, egui::pos2(60.0, 248.0));
    assert_eq!(harness.state().selected_thread_id(), Some("c"));
    // Back to all projects: the newest thread leads again.
    click(&mut harness, egui::pos2(40.0, 152.0));
    click(&mut harness, egui::pos2(100.0, 232.0));
    click(&mut harness, egui::pos2(60.0, 248.0));
    assert_eq!(harness.state().selected_thread_id(), Some("a"));
}

#[test]
fn drafts_start_on_their_project_default_model() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_eframe(|cc| {
            App::new(
                cc,
                Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: true,
                },
            )
        });
    let model = |slug: &str| json!({"instanceId": "codex", "model": slug});
    let config = json!({"type": "snapshot", "config": {
    "providers": [{"instanceId": "codex", "driver": "codex", "enabled": true, "status": "ready"}],
    "settings": {
        "defaultModelSelection": model("environment"),
        "projectSettingsOverrides": {"overridden": {"defaultModelSelection": model("override")}},
    }}});
    let projects = json!([
        {"id": "plain", "title": "Plain", "workspaceRoot": "/fixture/plain"},
        {"id": "overridden", "title": "Overridden", "workspaceRoot": "/fixture/overridden"},
        {"id": "legacy", "title": "Legacy", "workspaceRoot": "/fixture/legacy",
         "defaultModelSelection": model("legacy")},
    ]);
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": projects, "threads": []}});
    let app = harness.state_mut();
    app.load_offline(&config, &shell).unwrap();
    assert_eq!(app.draft_model_in("plain"), "codex/environment");
    assert_eq!(app.draft_model_in("overridden"), "codex/override");
    assert_eq!(app.draft_model_in("legacy"), "codex/legacy");
}

#[test]
fn a_bounded_thread_offers_its_earlier_turns() {
    let mut harness = harness();
    click(&mut harness, egui::pos2(60.0, 248.0));
    let item = json!({"id": "u", "threadId": "a", "runId": "t", "ordinal": 40,
        "status": "completed", "startedAt": at(10), "updatedAt": at(10),
        "type": "user_message", "messageId": "u", "text": "Hi", "inputIntent": "turn_start",
        "attachments": []});
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "turnItems": [item],
        "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": "a",
            "sourceItemId": "u", "item": item}],
        "updatedAt": at(5)},
        "historyCursor": "c1", "hasMoreHistory": true, "latestLocalTurnOrdinal": 40});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(3);
    let texts = |harness: &Harness<'static, App>| -> Vec<(String, egui::Rect)> {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    };
    let (_, button) = texts(&harness)
        .into_iter()
        .find(|(text, _)| text == "Load earlier turns")
        .expect("the load-earlier control is drawn");
    // Offline, the load fails and says why; the control stays to retry.
    click(&mut harness, button.center());
    harness.run_steps(2);
    let shown: Vec<String> = texts(&harness).into_iter().map(|(text, _)| text).collect();
    assert!(
        shown.iter().any(|t| t == "Environment is not connected."),
        "{shown:?}"
    );
    assert!(shown.iter().any(|t| t == "Load earlier turns"));
}

#[test]
fn find_in_thread_marks_and_counts_the_server_matches() {
    let mut harness = harness();
    let config = json!({"type": "snapshot", "config": {"providers": [], "settings": {},
        "threadFind": true, "threadFindProgressive": true,
        "keybindings": [{"command": "chat.find", "shortcut": {"key": "f", "modKey": true},
            "whenAst": {"type": "not", "node": {"type": "identifier", "name": "terminalFocus"}}}]}});
    harness
        .state_mut()
        .load_offline(
            &config,
            &json!({"kind": "snapshot", "snapshot": {
        "snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": [thread("a", "Newest thread", 5)]}}),
        )
        .unwrap();
    click(&mut harness, egui::pos2(60.0, 248.0));
    let item = |id: &str, kind: &str, ordinal: u64, extra: Value| {
        let mut item = json!({"id": id, "threadId": "a", "runId": "t", "ordinal": ordinal,
            "status": "completed", "startedAt": at(10), "updatedAt": at(10), "type": kind});
        for (key, value) in extra.as_object().unwrap() {
            item[key] = value.clone();
        }
        json!({"position": 0, "visibility": "local", "sourceThreadId": "a",
            "sourceItemId": id, "item": item})
    };
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "runs": [{"id": "t", "threadId": "a", "ordinal": 1, "providerInstanceId": "codex",
            "modelSelection": {"instanceId": "codex", "model": "gpt"}, "userMessageId": "u",
            "status": "completed", "requestedAt": at(10)}],
        "visibleTurnItems": [
            item("u", "user_message", 1, json!({"messageId": "u", "text": "Write a plan",
                "inputIntent": "turn_start", "attachments": []})),
            item("m", "assistant_message", 2, json!({"messageId": "m",
                "text": "Here is the plan.", "streaming": false})),
        ],
        "updatedAt": at(5)}});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(3);
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl, egui::Key::F);
    harness.run_steps(2);
    harness.event(egui::Event::Text("plan".into()));
    // Past the 100ms debounce, the search goes out.
    harness.run_steps(12);
    harness.state_mut().load_offline_reply(
        "thread-find:1",
        json!({"snapshotSequence": 2, "totalMatches": 2, "activeIndex": 1,
            "match": {"entryId": "m", "runId": "t", "occurrence": 0},
            "navigation": [{"entryId": "u", "runId": "t", "startIndex": 0, "count": 1},
                {"entryId": "m", "runId": "t", "startIndex": 1, "count": 1}]}),
    );
    harness.run_steps(3);
    let output = harness.output();
    let texts: Vec<String> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "2/2"), "{texts:?}");
    let fills: Vec<egui::Color32> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => Some(rect.fill),
            _ => None,
        })
        .collect();
    // The active occurrence and the other one.
    assert!(fills.contains(&egui::Color32::from_rgb(238, 165, 43)));
    assert!(fills.contains(&egui::Color32::from_rgb(140, 108, 31)));
}

#[test]
fn an_opened_tool_call_loads_the_images_it_returned() {
    let mut harness = harness();
    click(&mut harness, egui::pos2(60.0, 248.0));
    let item = |id: &str, kind: &str, ordinal: u64, extra: Value| {
        let mut item = json!({"id": id, "threadId": "a", "runId": "t", "ordinal": ordinal,
            "status": "completed", "startedAt": at(10), "updatedAt": "2026-10-28T12:00:00.000Z",
            "type": kind});
        for (key, value) in extra.as_object().unwrap() {
            item[key] = value.clone();
        }
        json!({"position": 0, "visibility": "local", "sourceThreadId": "a",
            "sourceItemId": id, "item": item})
    };
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "visibleTurnItems": [
            item("u", "user_message", 1, json!({"messageId": "u", "text": "Look",
                "inputIntent": "turn_start", "attachments": []})),
            item("x", "dynamic_tool", 2, json!({"toolName": "mcp__t3-code__preview_snapshot",
                "title": "Preview snapshot", "input": {}, "outputOmitted": true})),
            item("m", "assistant_message", 3, json!({"messageId": "m", "text": "Done",
                "streaming": false})),
        ],
        "updatedAt": at(5)}});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(3);
    let texts = |harness: &Harness<'static, App>| -> Vec<(String, egui::Rect)> {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    };
    // The turn is folded under its "Worked for" row.
    let (_, fold) = texts(&harness)
        .into_iter()
        .find(|(text, _)| text.starts_with("Worked"))
        .unwrap_or_else(|| panic!("fold row in {:?}", texts(&harness)));
    click(&mut harness, fold.center());
    let (_, call) = texts(&harness)
        .into_iter()
        .find(|(text, _)| text.to_lowercase().contains("snapshot"))
        .unwrap_or_else(|| panic!("tool row in {:?}", texts(&harness)));
    click(&mut harness, call.center());
    harness.run_steps(2);
    let shown: Vec<String> = texts(&harness).into_iter().map(|(t, _)| t).collect();
    assert!(shown.iter().any(|t| t == "Loading output…"), "{shown:?}");
    harness.state_mut().load_offline_reply(
        "turn-item:x@2026-10-28T12:00:00.000Z",
        json!({"item": {"id": "x", "type": "dynamic_tool",
            "output": {"content": [{"type": "image", "mimeType": "image/png"},
                {"type": "text", "text": "{}"}]}}}),
    );
    harness.run_steps(3);
    let shown: Vec<String> = texts(&harness).into_iter().map(|(t, _)| t).collect();
    assert!(!shown.iter().any(|t| t == "Loading output…"), "{shown:?}");
    // The image's slot (still loading without a server): a 180px tall frame.
    assert!(
        harness
            .output()
            .shapes
            .iter()
            .any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(rect) if (rect.rect.height() - 180.0).abs() < 0.5))
    );
}

#[test]
fn queued_messages_list_above_the_composer_and_open_in_it() {
    let mut harness = harness();
    click(&mut harness, egui::pos2(60.0, 248.0));
    let run = |id: &str, ordinal: u64, status: &str, message: &str| {
        json!({"id": id, "threadId": "a", "ordinal": ordinal, "status": status,
            "providerInstanceId": "codex", "queuePosition": ordinal, "userMessageId": message,
            "requestedAt": at(5)})
    };
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "runs": [run("r1", 1, "running", "m1"), run("r2", 2, "queued", "m2"),
            run("r3", 3, "queued", "m3")],
        "messages": [
            {"id": "m1", "text": "Start", "attachments": []},
            {"id": "m2", "text": "First follow-up", "attachments": []},
            {"id": "m3", "text": "Second follow-up", "attachments": []},
        ],
        "providerSessions": [{"id": "s", "status": "running",
            "capabilities": {"turns": {"supportsQueuedMessages": true}}}],
        "updatedAt": at(5)}});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(3);
    let texts = |harness: &Harness<'static, App>| -> Vec<(String, egui::Rect)> {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    };
    let shown = texts(&harness);
    let find = |shown: &[(String, egui::Rect)], label: &str| {
        shown
            .iter()
            .filter(|(text, _)| text == label)
            .map(|(_, rect)| *rect)
            .collect::<Vec<_>>()
    };
    assert_eq!(find(&shown, "Queued").len(), 1, "{shown:?}");
    assert_eq!(find(&shown, "2").len(), 1);
    assert_eq!(find(&shown, "Steer").len(), 2);
    let second = find(&shown, "Second follow-up")[0];
    let first = find(&shown, "First follow-up")[0];
    assert!(first.top() < second.top(), "queue order");
    // The pencil sits left of the row's Steer button.
    let steer = find(&shown, "Steer")[1];
    click(
        &mut harness,
        egui::pos2(steer.left() - 37.0, steer.center().y),
    );
    let shown = texts(&harness);
    assert_eq!(find(&shown, "Cancel").len(), 1, "{shown:?}");
    assert_eq!(
        find(&shown, "Second follow-up").len(),
        2,
        "the row and the composer"
    );
    let cancel = find(&shown, "Cancel")[0];
    click(&mut harness, cancel.center());
    let shown = texts(&harness);
    assert!(find(&shown, "Cancel").is_empty());
    assert_eq!(find(&shown, "Second follow-up").len(), 1);
    // Collapsing keeps the header only.
    let header = find(&shown, "Queued")[0];
    click(&mut harness, header.center());
    let shown = texts(&harness);
    assert!(find(&shown, "First follow-up").is_empty());
    assert_eq!(find(&shown, "Queued").len(), 1);
}

#[test]
fn a_draft_can_start_in_a_new_worktree() {
    let mut harness = harness_with(
        json!([{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}]),
        json!([]),
    );
    let texts = |harness: &Harness<'static, App>| -> Vec<(String, egui::Rect)> {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    };
    let find = |harness: &Harness<'static, App>, label: &str| {
        texts(harness)
            .into_iter()
            .filter(|(text, _)| text == label)
            .map(|(_, rect)| rect)
            .next_back()
    };
    let current =
        find(&harness, "Current checkout").unwrap_or_else(|| panic!("{:?}", texts(&harness)));
    click(&mut harness, current.center());
    let worktree = find(&harness, "New worktree").expect("the workspace menu");
    click(&mut harness, worktree.center());
    harness.run_steps(2);
    assert!(find(&harness, "Current checkout").is_none());
    assert!(find(&harness, "New worktree").is_some());
}

#[test]
fn a_new_worktree_picks_its_base_ref() {
    let mut harness = harness_with(
        json!([{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}]),
        json!([]),
    );
    let texts = |harness: &Harness<'static, App>| -> Vec<(String, egui::Rect)> {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    };
    let find = |harness: &Harness<'static, App>, label: &str| {
        texts(harness)
            .into_iter()
            .filter(|(text, _)| text == label)
            .map(|(_, rect)| rect)
            .next_back()
    };
    let current = find(&harness, "Current checkout").expect("the workspace selector");
    click(&mut harness, current.center());
    let worktree = find(&harness, "New worktree").expect("the workspace menu");
    click(&mut harness, worktree.center());
    harness.run_steps(2);
    harness.state_mut().load_offline_reply(
        "branch-refs:/fixture/demo\0\0",
        json!({"refs": [
            {"name": "dev", "current": true, "isDefault": false, "isRemote": false, "worktreePath": "/fixture/demo"},
            {"name": "main", "current": false, "isDefault": true, "isRemote": false, "worktreePath": null},
            {"name": "origin/feature", "current": false, "isDefault": false, "isRemote": true, "worktreePath": null},
        ], "isRepo": true, "hasPrimaryRemote": true, "nextCursor": null, "totalCount": 3}),
    );
    harness.run_steps(3);
    // The repository's default branch is the base until one is picked.
    let base = find(&harness, "From main").unwrap_or_else(|| panic!("{:?}", texts(&harness)));
    click(&mut harness, base.center());
    harness.run_steps(2);
    let shown: Vec<String> = texts(&harness).into_iter().map(|(t, _)| t).collect();
    assert!(shown.iter().any(|t| t == "Start from origin"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "remote"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "current"), "{shown:?}");
    let feature = find(&harness, "origin/feature").expect("the remote ref");
    click(&mut harness, feature.center());
    harness.run_steps(2);
    assert!(find(&harness, "From origin/feature").is_some());
    assert!(find(&harness, "Start from origin").is_none());
}

#[test]
fn a_failed_workspace_preparation_offers_a_retry() {
    let mut harness = harness();
    click(&mut harness, egui::pos2(60.0, 248.0));
    let item = |id: &str, kind: &str, status: &str, extra: Value| {
        let mut item = json!({"id": id, "threadId": "a", "runId": "r", "ordinal": 1,
            "status": status, "startedAt": at(10), "updatedAt": at(10), "type": kind});
        for (key, value) in extra.as_object().unwrap() {
            item[key] = value.clone();
        }
        json!({"position": 0, "visibility": "local", "sourceThreadId": "a",
            "sourceItemId": id, "item": item})
    };
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "runs": [{"id": "r", "threadId": "a", "ordinal": 1, "status": "failed",
            "userMessageId": "u", "requestedAt": at(10), "workspacePreparation": {}}],
        "visibleTurnItems": [
            item("u", "user_message", "completed", json!({"messageId": "u", "text": "Go",
                "inputIntent": "turn_start", "attachments": []})),
            item("e", "error", "failed", json!({"failure": {"code": "workspace_preparation_failed",
                "class": "workspace", "message": "git worktree add failed"}})),
        ],
        "updatedAt": at(5)}});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(3);
    let shown: Vec<String> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(shown.iter().any(|t| t == "Retry"), "{shown:?}");
}

#[test]
fn a_thread_error_shows_until_dismissed() {
    let mut failed = thread("a", "Newest thread", 5);
    failed["status"] = json!("failed");
    failed["latestRunId"] = json!("r");
    failed["lastError"] = json!("Synthetic provider failure");
    let mut harness = harness_with(
        json!([{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}]),
        json!([failed]),
    );
    click(&mut harness, egui::pos2(60.0, 248.0));
    let shown = |harness: &Harness<'static, App>| -> Vec<String> {
        harness
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    };
    assert!(
        shown(&harness)
            .iter()
            .any(|t| t == "Synthetic provider failure"),
        "{:?}",
        shown(&harness)
    );
    // The dismiss button sits on the banner's first line, at its right end:
    // walk left along that line until a click hides the banner.
    let y = harness
        .output()
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Synthetic provider failure" => {
                Some(text.pos.y)
            }
            _ => None,
        })
        .unwrap();
    let dismissed = (0..90).any(|step| {
        click(
            &mut harness,
            egui::pos2(1440.0 - step as f32 * 12.0, y + 2.0),
        );
        !shown(&harness)
            .iter()
            .any(|t| t == "Synthetic provider failure")
    });
    assert!(dismissed);
}

#[test]
fn a_settled_thread_says_so_under_its_last_message() {
    let mut settled = thread("a", "Newest thread", 5);
    settled["settledOverride"] = json!("settled");
    settled["settledAt"] = json!(at(120));
    let mut harness = harness_with(
        json!([{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}]),
        json!([settled]),
    );
    // A settled thread lives on the collapsed Settled shelf.
    let shelf = find_text(&harness, "Settled").expect("the Settled shelf");
    click(&mut harness, shelf.center());
    let card = find_text(&harness, "Newest thread").expect("the settled card");
    click(&mut harness, card.center());
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "a", "projectId": "p", "title": "Newest thread"},
        "visibleTurnItems": [], "updatedAt": at(5)}});
    harness.state_mut().load_offline_thread(&detail).unwrap();
    harness.run_steps(4);
    let shown: Vec<String> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(shown.iter().any(|t| t == "Settled 2h ago"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Un-settle"), "{shown:?}");
}

#[test]
fn without_projects_the_hero_offers_to_add_one() {
    let harness = harness_with(json!([]), json!([]));
    assert!(find_text(&harness, "Add a project to start your first thread.").is_some());
    assert!(find_text(&harness, "Add project").is_some());
    assert!(find_text(&harness, "Start without a project").is_none());
}

/// A thread's detail of `count` user messages, `Message 0` first.
fn long_detail(thread: &str, title: &str, count: usize) -> Value {
    let items: Vec<Value> = (0..count)
        .map(|n| {
            json!({"id": format!("{thread}-u{n}"), "threadId": thread,
                "runId": format!("{thread}-r{n}"), "ordinal": n, "status": "completed",
                "startedAt": at(60), "updatedAt": at(60), "type": "user_message",
                "messageId": format!("{thread}-u{n}"), "text": format!("Message {n}"),
                "inputIntent": "turn_start", "attachments": []})
        })
        .collect();
    let visible: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(n, item)| {
            json!({"position": n, "visibility": "local", "sourceThreadId": thread,
                "sourceItemId": item["id"], "item": item})
        })
        .collect();
    json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": thread, "projectId": "p", "title": title},
        "turnItems": items, "visibleTurnItems": visible, "updatedAt": at(5)},
        "hasMoreHistory": false, "latestLocalTurnOrdinal": count})
}

/// Thread b open at its end, both threads 60 messages long.
fn two_long_threads() -> Harness<'static, App> {
    let mut harness = harness();
    for (id, title) in [("a", "Newest thread"), ("b", "Older thread")] {
        assert!(harness.state_mut().open_thread_titled(title));
        harness
            .state_mut()
            .load_offline_thread(&long_detail(id, title, 60))
            .unwrap();
        harness.run_steps(3);
    }
    assert!(
        find_text(&harness, "Message 59").is_some(),
        "b opens at its end"
    );
    harness
}

/// Turns the wheel by `dy` points over the chat.
fn wheel(harness: &mut Harness<'static, App>, dy: f32) {
    harness.event(egui::Event::PointerMoved(egui::pos2(900.0, 450.0)));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
}

#[test]
fn a_wheel_still_gliding_does_not_scroll_the_thread_opened_next() {
    let mut harness = two_long_threads();
    // egui spreads a wheel step over a few frames; the thread changes
    // (by a shortcut, the pointer still over the chat) before it ends.
    wheel(&mut harness, 3000.0);
    harness.run_steps(2);
    assert!(harness.state_mut().open_thread_titled("Newest thread"));
    harness.run_steps(30);
    assert!(
        find_text(&harness, "Message 59").is_some(),
        "a opens at its end"
    );
    // A step taken on the new thread does scroll it.
    wheel(&mut harness, 3000.0);
    harness.run_steps(30);
    assert!(find_text(&harness, "Message 59").is_none(), "a scrolls up");
}

#[test]
fn a_wheel_step_while_a_thread_loads_leaves_it_at_its_end() {
    let mut harness = harness();
    // The thread opens empty; a step toward the end is still gliding when
    // its messages arrive.
    assert!(harness.state_mut().open_thread_titled("Newest thread"));
    harness.run_steps(2);
    wheel(&mut harness, -120.0);
    harness.run_steps(1);
    harness
        .state_mut()
        .load_offline_thread(&long_detail("a", "Newest thread", 60))
        .unwrap();
    harness.run_steps(30);
    assert!(
        find_text(&harness, "Message 59").is_some(),
        "a stays at its end"
    );
}

#[test]
fn the_palette_finds_threads_by_their_messages() {
    let mut harness = harness();
    // The server's binding for the palette.
    let config = json!({"type": "snapshot", "config": {"providers": [], "settings": {},
        "keybindings": [{"command": "commandPalette.toggle",
            "shortcut": {"key": "k", "modKey": true}}]}});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
        "threads": [thread("a", "Newest thread", 5), thread("b", "Older thread", 90)]}});
    harness.state_mut().load_offline(&config, &shell).unwrap();
    harness.run_steps(3);
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..egui::Modifiers::NONE
    };
    harness.key_press_modifiers(ctrl, egui::Key::K);
    harness.run_steps(2);
    harness.event(egui::Event::Text("parser".into()));
    // Past the 200ms pause, the server is asked.
    harness.run_steps(20);
    harness.state_mut().load_offline_reply(
        "thread-search:parser",
        json!({"matches": [{"threadId": "b", "projectId": "p", "source": "user",
            "snippet": "fix the parser first", "messageCreatedAt": null}]}),
    );
    harness.run_steps(3);
    let shown: Vec<String> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(shown.iter().any(|t| t == "Older thread"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "You:"), "{shown:?}");
    assert!(
        shown.iter().any(|t| t == "fix the parser first"),
        "{shown:?}"
    );
}
