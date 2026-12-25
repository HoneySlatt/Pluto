//! The Subagents surface and a thread's tab as they are drawn: their rows, their buttons, what
//! they say when there is nothing, and what each asks of the server.

use std::time::Duration;

use super::side_by_side::{ask_in, both, child, command_waits_in, content, list, long};
use super::*;
use crate::app::PanelTab;

pub(super) fn merge(mut base: Value, fields: Value) -> Value {
    for (key, value) in fields.as_object().expect("fields") {
        base[key] = value.clone();
    }
    base
}

/// The state of a run in the row of a thread.
fn running(run: &str) -> Value {
    json!({"status": "running", "latestRunId": run, "activeRunId": run,
        "activityRunStatus": "running", "activityRunStartedAt": AT})
}

pub(super) fn record(id: &str, status: &str, fields: Value) -> Value {
    merge(
        json!({"id": id, "threadId": "a", "runId": "run", "parentNodeId": "root",
            "origin": "app_owned", "driver": "codex", "providerInstanceId": "codex",
            "childThreadId": id, "prompt": "Look", "status": status, "model": "gpt",
            "startedAt": AT, "updatedAt": AT}),
        fields,
    )
}

/// The thread `a` with a subagent of each kind, its panel on their list.
pub(super) fn many() -> Desk {
    let mut desk = Desk::new();
    // One of the provider's, one of the app's that asks, one that failed and one that ended.
    let native = merge(child("native", "a"), running("n1"));
    let native = merge(
        native,
        json!({"creationSource": "provider", "branch": "fix-parser"}),
    );
    list(&mut desk, native);
    let asks = json!({"pendingRuntimeRequest": {"id": "q", "kind": "user_input"}});
    list(
        &mut desk,
        merge(merge(child("own", "a"), running("o1")), asks),
    );
    list(&mut desk, child("failed", "a"));
    list(&mut desk, child("ended", "a"));
    list(&mut desk, child("below", "ended"));
    let step = |index: u64, phase: u64, state: &str| {
        json!({"index": index, "label": format!("Step {index}"), "state": state,
            "phaseIndex": phase, "startedAt": 1_000, "durationMs": 61_000,
            "result": "Read forty files"})
    };
    let workflow = json!({"name": "Review the crate", "status": "running", "phases": [
            {"index": 0, "title": "Read"}, {"index": 1, "title": "Write"}],
        "agents": [step(1, 0, "completed"), step(2, 1, "running"), step(3, 1, "queued")]});
    let agents = json!([
        record(
            "native",
            "running",
            json!({"origin": "provider_native", "driver": "claudeAgent",
            "nativeTaskRef": {"strength": "strong", "nativeId": "x"},
            "progress": "Reading `src/parser.rs`"})
        ),
        record("own", "running", json!({})),
        record(
            "failed",
            "failed",
            json!({"completedAt": AT, "result": "It does not build"})
        ),
        record(
            "ended",
            "completed",
            json!({"completedAt": AT, "result": "**Two** findings"})
        ),
        record(
            "flow",
            "running",
            json!({"childThreadId": null, "origin": "provider_native",
            "driver": "claudeAgent", "workflow": workflow})
        ),
        record(
            "away",
            "completed",
            json!({"childThreadId": null, "title": "Build for ARM",
            "completedAt": AT,
            "remoteChild": {"environmentId": "e", "threadId": "t", "label": "Studio"}})
        ),
    ]);
    desk.open(
        "a",
        json!({"subagents": agents, "runs": [{"id": "run", "threadId": "a", "ordinal": 1,
            "status": "completed", "startedAt": AT, "completedAt": AT}]}),
    );
    desk.app().open_subagents();
    desk.steps(3);
    desk.sent();
    desk
}

pub(super) fn place(desk: &Desk, label: &str) -> egui::Rect {
    let texts = desk.texts();
    let found = texts.iter().rev().find(|(text, _)| text == label);
    let Some((_, rect)) = found else {
        panic!("{label:?} is not shown: {texts:?}");
    };
    *rect
}

pub(super) fn hover(desk: &mut Desk, at: egui::Pos2) {
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.steps(3);
}

fn click_with(desk: &mut Desk, at: egui::Pos2, button: egui::PointerButton, held: egui::Modifiers) {
    hover(desk, at);
    for pressed in [true, false] {
        let event = egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: held,
        };
        desk.harness.event_modifiers(event, held);
    }
    desk.steps(3);
}

#[test]
fn each_subagent_has_its_row() {
    let mut desk = many();
    for wanted in [
        "Helper native",
        "Needs input",
        "fix-parser",
        "· Reading src/parser.rs",
        "Failed",
        "· It does not build",
        "Helper ended",
        "Helper below",
        "· Two findings",
        "Review the crate",
        "1/1",
        "0/2",
        "Step 2",
        "on Studio",
        "3 working · 2 done · 1 failed · 1 idle · 7 subagents",
    ] {
        assert!(desk.shows(wanted), "{wanted:?} in {:?}", desk.texts());
    }
    // A finished phase is folded, one at work is open; each by hand from there.
    assert!(!desk.shows("Step 1"));
    desk.click("Read");
    assert!(desk.shows("Step 1"));
    desk.click("Write");
    assert!(!desk.shows("Step 2"));
    // The rows that follow keep to the folds.
    desk.update("turn-item.updated", long("a"));
    assert!(desk.shows("Step 1") && !desk.shows("Step 2"));
    // egui paints a warning over two widgets of one id: they would take each other's clicks.
    assert!(!desk.shows("widget ID"), "{:?}", desk.texts());
}

/// A click opens the row's thread beside the main one; with Ctrl or the middle button, in its
/// place, and so does the button.
#[test]
fn a_row_opens_its_thread_where_the_click_asks() {
    let primary = egui::PointerButton::Primary;
    let command = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    for (button, held, beside) in [
        (primary, NONE, true),
        (primary, command, false),
        (egui::PointerButton::Middle, NONE, false),
    ] {
        let mut desk = many();
        let row = place(&desk, "Helper ended").center();
        click_with(&mut desk, row, button, held);
        if beside {
            assert_eq!(desk.subscriptions(), ["follow ended"]);
            assert_eq!(desk.app().selected.as_deref(), Some("a"));
            assert_eq!(desk.app().panel_thread().as_deref(), Some("ended"));
            // Opened from the panel, it is the active one.
            assert!(desk.app().panel_thread_active());
            // Its back button returns to the list.
            let back = 1440.0 - desk.app().panel_width + 21.0;
            click_with(&mut desk, egui::pos2(back, 52.0 + 18.0), primary, NONE);
            assert_eq!(desk.app().panel_thread(), None);
            assert!(desk.shows("Helper failed"));
        } else {
            assert_eq!(desk.app().selected.as_deref(), Some("ended"));
            assert_eq!(desk.subscriptions(), ["select ended"]);
        }
    }
    // The one on another machine opens nothing.
    let mut desk = many();
    desk.click("Build for ARM");
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    assert_eq!(desk.app().panel().tabs.len(), 1);
}

/// Each Stop, as the server expects it, once until it answers.
#[test]
fn a_subagent_is_stopped_from_its_row() {
    // The buttons take the place of the state, from the right: the fold of a workflow or the main
    // view, then Stop.
    let stop_of = |desk: &mut Desk, title: &str, folds: bool| {
        let row = place(desk, title).center();
        hover(desk, row);
        let first = if folds { 22.0 } else { 26.0 };
        let at = egui::pos2(1440.0 - 6.0 - 8.0 - first - 12.0, row.y + 8.0);
        click_with(desk, at, egui::PointerButton::Primary, NONE);
    };
    let mut desk = many();
    stop_of(&mut desk, "Helper native", false);
    let sent = desk.commands();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["type"], "subagent.stop");
    assert_eq!(sent[0]["threadId"], "a");
    assert_eq!(sent[0]["runId"], "run");
    assert_eq!(sent[0]["subagentId"], "native");
    // Asked once: the button waits for the answer.
    stop_of(&mut desk, "Helper native", false);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    // Nor does the click reach the row under it, which would open.
    assert_eq!(desk.app().panel().tabs.len(), 1);
    desk.answer(&sent[0], Some("It is gone."));
    assert!(desk.shows("Could not stop subagent"), "{:?}", desk.texts());
    assert!(desk.shows("It is gone."), "{:?}", desk.texts());
    // The notice is over the rows.
    desk.app().toasts = Default::default();
    stop_of(&mut desk, "Helper native", false);
    assert_eq!(desk.commands_of("subagent.stop").len(), 1);

    let mut desk = many();
    stop_of(&mut desk, "Helper own", false);
    let sent = desk.commands();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["type"], "run.interrupt");
    assert_eq!(sent[0]["threadId"], "own");
    assert_eq!(sent[0]["runId"], "o1");
    assert_eq!(sent[0]["holdQueue"], true);

    let mut desk = many();
    stop_of(&mut desk, "Review the crate", true);
    let requests = desk.requests();
    let stopped = requests
        .iter()
        .find(|(_, method, _)| *method == "orchestration.stopWorkflow");
    let (_, _, payload) = stopped.expect("the workflow is stopped");
    assert_eq!(*payload, json!({"threadId": "a", "subagentId": "flow"}));
}

/// The header of a tab stops the subagent it shows, not the main thread.
#[test]
fn a_subagent_is_stopped_from_its_tab() {
    let mut desk = many();
    desk.app().open_related_thread("own", None);
    desk.steps(3);
    content(
        &mut desk,
        "own",
        json!({"runs": [{"id": "o1", "threadId": "own", "ordinal": 1,
        "status": "running", "startedAt": AT}]}),
    );
    assert!(desk.shows("Running"), "{:?}", desk.texts());
    desk.sent();
    // Close, the main view, then Stop.
    let at = egui::pos2(1440.0 - 6.0 - 12.0 - 60.0, 52.0 + 18.0);
    click_with(&mut desk, at, egui::PointerButton::Primary, NONE);
    let sent = desk.commands();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["type"], "run.interrupt");
    assert_eq!(sent[0]["threadId"], "own");
    assert_eq!(sent[0]["runId"], "o1");
}

#[test]
fn an_empty_list_says_why() {
    let mut desk = Desk::new();
    let panel = desk.app().panel_mut().expect("a panel");
    panel.open = true;
    desk.steps(2);
    assert!(desk.shows("Subagents"));
    // Without any, the launcher's row is off, and its letter does nothing.
    desk.key(egui::Key::A, NONE);
    assert_eq!(desk.app().panel().tabs.len(), 0);
    desk.app().open_subagents();
    desk.steps(2);
    assert!(desk.shows("No subagents yet"));

    // The first one lights it.
    let mut desk = Desk::new();
    desk.app().panel_mut().expect("a panel").open = true;
    list(&mut desk, child("s", "a"));
    desk.key(egui::Key::A, NONE);
    assert!(desk.app().panel().active_tab() == Some(&PanelTab::Subagents));
    assert!(desk.shows("Helper s"));

    // The main thread is not there yet, then never comes.
    let mut desk = Desk::new();
    desk.app().select_thread(Some("b".into()));
    desk.app().state.detail = None;
    desk.app().open_subagents();
    desk.steps(2);
    assert!(desk.shows("Loading…"), "{:?}", desk.texts());
    for _ in 0..=crate::app::THREAD_RETRIES {
        let refused = Event::Failed(Route::Thread("b".into()), "Not now.".into());
        desk.receive(refused);
    }
    assert!(desk.shows("Could not load subagents"));
    desk.sent();
    desk.click("Retry");
    desk.steps(2);
    assert_eq!(desk.subscriptions(), ["select b"]);
}

/// How long the window waits before it draws again, once nothing is done in it.
pub(super) fn rests(desk: &mut Desk) -> Duration {
    desk.harness.event(egui::Event::PointerGone);
    // The drafts are saved a moment after a change, by the real clock.
    std::thread::sleep(Duration::from_millis(900));
    // Past the time that a text cursor blinks: a step is a quarter of a second.
    desk.steps(4 * 11);
    let output = desk.harness.output();
    output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// With one at work the seconds tick, once a second; with none, and with a tab hidden, nothing.
#[test]
fn nothing_is_drawn_again_at_rest() {
    let mut desk = many();
    let working = rests(&mut desk);
    assert!(
        working > Duration::from_millis(500) && working <= Duration::from_secs(1),
        "{working:?}"
    );
    desk.app().panel_mut().expect("a panel").open = false;
    desk.click_at(egui::pos2(500.0, 300.0));
    let hidden = rests(&mut desk);

    let mut desk = both();
    desk.click_at(egui::pos2(1000.0, 300.0));
    let beside = rests(&mut desk);
    desk.app().panel_mut().expect("a panel").open = false;
    desk.click_at(egui::pos2(500.0, 300.0));
    let alone = rests(&mut desk);
    // What the main view does on its own is not the panel's.
    assert!(
        hidden > Duration::from_secs(1) || hidden == working,
        "{hidden:?}"
    );
    assert_eq!(beside, alone);
    assert!(beside > Duration::from_secs(1), "{beside:?}");
}

/// More tabs than the panel has room for scroll, before the panel's own buttons; the active one
/// is in sight.
#[test]
fn many_tabs_scroll_before_the_panels_buttons() {
    let mut desk = Desk::new();
    let names: Vec<String> = (0..6).map(|index| format!("s{index}")).collect();
    for name in &names {
        list(&mut desk, child(name, "a"));
        desk.app().open_related_thread(name, None);
        desk.steps(2);
    }
    let left = 1440.0 - desk.app().panel_width;
    // The title is in the header too, which is lower.
    let tab = |desk: &Desk, name: &str| {
        let title = format!("Helper {name}");
        let texts = desk.texts();
        let mut tabs = texts
            .iter()
            .filter(|(text, at)| *text == title && at.top() < 40.0);
        tabs.next().map(|(_, at)| *at)
    };
    let in_sight = |at: Option<egui::Rect>| {
        at.is_some_and(|at| at.left() > left && at.right() < 1440.0 - 141.0 - 28.0)
    };
    assert!(in_sight(tab(&desk, "s5")), "{:?}", tab(&desk, "s5"));
    assert!(!in_sight(tab(&desk, "s0")), "{:?}", tab(&desk, "s0"));
    // A wheel that turns up brings the first back, and it stays: only a change moves the strip.
    let over = egui::pos2(left + 100.0, 26.0);
    desk.harness.event(egui::Event::PointerMoved(over));
    desk.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 2000.0),
        phase: egui::TouchPhase::Move,
        modifiers: NONE,
    });
    desk.steps(20);
    let first = tab(&desk, "s0");
    assert!(in_sight(first), "{first:?}");
    click_with(
        &mut desk,
        first.expect("a tab").center(),
        egui::PointerButton::Primary,
        NONE,
    );
    assert_eq!(desk.app().panel_thread().as_deref(), Some("s0"));
}

/// The tabs come back with the others after a restart, by thread; one that a newer Pluto saved is
/// kept for it, at its place.
#[test]
fn the_tabs_are_saved_with_the_others() {
    let mut desk = many();
    desk.app().open_related_thread("ended", None);
    desk.steps(2);
    let saved = |desk: &Desk| {
        let app = desk.harness.state();
        crate::app::panels_to_json(&app.panels, &app.server_browser)
    };
    let json = saved(&desk);
    assert_eq!(
        json["a"]["tabs"],
        json!([{"kind": "subagents"}, {"kind": "thread", "threadId": "ended"}])
    );
    let panels = crate::app::panels_from_json(&json);
    assert!(panels["a"].active_tab() == Some(&PanelTab::Thread { id: "ended".into() }));

    let read = |tabs: Value, active: u64| {
        let one = json!({"a": {"open": true, "tabs": tabs, "active": active}});
        crate::app::panels_from_json(&one)
            .remove("a")
            .expect("a panel")
    };
    let newer = json!({"kind": "holograph", "depth": 3});
    let tabs = json!([newer, {"kind": "agents"}, {"kind": "thread", "threadId": "s"},
        {"kind": "thread", "threadId": ""}, {"kind": "thread", "threadId": "a"},
        {"kind": "thread"}, {"kind": "side-chat", "threadId": "c"}]);
    let panel = read(tabs, 6);
    let shown: Vec<&PanelTab> = panel.tabs.iter().collect();
    let side = PanelTab::Thread { id: "s".into() };
    let chat = PanelTab::Thread { id: "c".into() };
    assert!(shown == [&side, &chat]);
    assert!(panel.active_tab() == Some(&chat));
    let mut desk = Desk::new();
    desk.app().panels.insert("a".into(), panel);
    let json = saved(&desk);
    assert_eq!(
        json["a"]["tabs"],
        json!([{"kind": "holograph", "depth": 3}, {"kind": "thread", "threadId": "s"},
            {"kind": "thread", "threadId": "c"}])
    );
    assert_eq!(json["a"]["active"], 2);
}

/// The texts in sight, each with the part of its place that its clip leaves, and whether that is all
/// of it.
pub(super) fn in_sight(desk: &Desk) -> Vec<(String, egui::Rect, bool)> {
    let shapes = desk.harness.output().shapes.iter();
    let texts = shapes.filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => {
            let whole = text.galley.rect.translate(text.pos.to_vec2());
            let seen = whole.intersect(shape.clip_rect);
            let all = shape.clip_rect.expand(0.5).contains_rect(whole);
            let text = text.galley.text().to_owned();
            seen.is_positive().then_some((text, seen, all))
        }
        _ => None,
    });
    texts.collect()
}

/// Draws the window in the folder `PLUTO_PANEL_SNAPSHOT_DIR`, for whoever wants to look at it.
pub(super) fn picture(desk: &mut Desk, name: &str, width: f32) {
    let Ok(folder) = std::env::var("PLUTO_PANEL_SNAPSHOT_DIR") else {
        return;
    };
    desk.harness.event(egui::Event::PointerGone);
    desk.steps(2);
    let picture = desk.harness.render().expect("the picture");
    let file = std::path::Path::new(&folder).join(format!("{name}-{width}.png"));
    picture.save(file).expect("the file");
}

/// The two threads are side by side while there is room for both. In a narrower window the panel lies
/// over the main one, whose left side stays in sight; in the narrowest it takes all of it.
#[test]
fn both_threads_are_drawn_at_every_width() {
    struct Shot {
        name: &'static str,
        open: fn() -> Desk,
        /// How texts of the main thread, then of the panel, begin.
        main: &'static [&'static str],
        panel: &'static [&'static str],
    }
    let shots = [
        Shot {
            name: "subagents",
            open: many,
            main: &["Ask "],
            panel: &["Helper native", "Helper own", "Review the crate"],
        },
        Shot {
            name: "thread",
            open: || {
                let mut desk = many();
                desk.app().open_related_thread("native", None);
                desk.steps(2);
                content(&mut desk, "native", json!({}));
                for thread in ["a", "native"] {
                    desk.update_of(thread, "turn-item.updated", long(thread));
                }
                desk
            },
            main: &["a line 199"],
            panel: &["Helper native", "native line 199"],
        },
        Shot {
            name: "question",
            open: || {
                let mut desk = both();
                for thread in ["a", "s"] {
                    desk.update_of(thread, "turn-item.updated", long(thread));
                }
                let mut asked = choice();
                asked["allowCustomAnswer"] = json!(true);
                ask_in(&mut desk, "s", &asked);
                desk
            },
            main: &["a line 199"],
            panel: &["s line 199", "Which tests?", "Unit", "Interface", "Submit"],
        },
        Shot {
            name: "approval",
            open: || {
                let mut desk = both();
                command_waits_in(&mut desk, "s");
                desk
            },
            main: &["Ask "],
            panel: &["rm s", "Approve", "Decline"],
        },
        Shot {
            name: "side-chat",
            open: super::side_chats::two_composers::at_work,
            main: &["a line 199", "a prompt", "queued in a"],
            panel: &[
                "Aside s",
                "Add to chat",
                "s line 199",
                "a side prompt",
                "queued in s",
            ],
        },
        Shot {
            name: "new-side-chat",
            open: super::side_chats::two_composers::unused,
            main: &["a line 199"],
            panel: &["Aside s", "Add to chat", "Ask "],
        },
        Shot {
            name: "empty",
            open: || {
                let mut desk = Desk::new();
                desk.app().open_subagents();
                desk
            },
            main: &["Ask "],
            panel: &["No subagents"],
        },
    ];
    for shot in shots {
        for width in [1440.0, 720.0, 640.0, 360.0] {
            let mut desk = (shot.open)();
            desk.harness.set_size(egui::vec2(width, 900.0));
            desk.steps(5);
            let at = format!("{} at {width}", shot.name);
            assert!(!desk.shows("widget ID"), "{at}");
            // Nothing of the panel leaves the window.
            let app = desk.harness.state();
            assert!(app.panel_width <= width, "{at}");
            let edge = width - app.panel_width;
            let texts = in_sight(&desk);
            let places = |label: &str| -> Vec<(egui::Rect, bool)> {
                let of_it = texts.iter().filter(|(text, ..)| text.starts_with(label));
                of_it.map(|(_, rect, whole)| (*rect, *whole)).collect()
            };
            for label in shot.main {
                let mut places = places(label);
                if edge == 0.0 {
                    assert_eq!(places, [], "{at}: {label:?} shows through");
                    continue;
                }
                // Side by side, all of it; under the panel, what is left of it.
                places.retain(|(rect, whole)| {
                    rect.right() <= edge + 0.5 && (*whole || width < 720.0)
                });
                assert_ne!(places, [], "{at}: {label:?} is not in sight: {texts:?}");
            }
            for label in shot.panel {
                let mut places = places(label);
                places
                    .retain(|(rect, whole)| rect.left() >= edge && rect.right() <= width && *whole);
                assert_ne!(places, [], "{at}: {label:?} is not in the panel: {texts:?}");
            }
            picture(&mut desk, shot.name, width);
        }
    }
}

/// A frame that is laid out twice costs twice, for as long as both threads are shown.
#[test]
fn a_frame_is_laid_out_once() {
    let mut desk = both();
    for thread in ["a", "s"] {
        desk.update_of(thread, "turn-item.updated", long(thread));
    }
    let once = |desk: &mut Desk| {
        desk.steps(4);
        for _ in 0..4 {
            desk.steps(1);
            let output = &desk.harness.output().platform_output;
            assert_eq!(output.num_completed_passes, 1);
        }
    };
    once(&mut desk);
    ask_in(&mut desk, "s", &choice());
    once(&mut desk);
    command_waits_in(&mut desk, "s");
    once(&mut desk);
    // The parent in the main view, and its child's own subagent beside it: it has one to open.
    list(&mut desk, child("below", "s"));
    desk.app().open_related_thread("below", None);
    desk.steps(3);
    content(&mut desk, "below", json!({}));
    desk.update_of("below", "turn-item.updated", long("below"));
    once(&mut desk);
}
