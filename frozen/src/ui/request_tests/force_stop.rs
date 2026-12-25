//! A Stop that the provider has not finished, and the Force stop that kills its agent.

use super::*;

const STOPPING: &str = "Stopping";
const IGNORED: &str = "Agent not responding to Stop";
const NAMED: &str = "What still runs in the background ends too:\n\
    \u{2022} npm run dev\n\u{2022} Review the parser";

fn run(id: &str, ordinal: u32, status: &str) -> Value {
    json!({"id": id, "threadId": "t", "ordinal": ordinal, "status": status, "requestedAt": AT})
}

/// The Stop of the run `run`, that its provider left without an answer or not.
fn stop(run: &str, unresponsive: bool) -> Value {
    let mut item = item("run_interrupt_request", json!({"runId": run}));
    item["id"] = json!(format!("stop-{run}"));
    item["status"] = json!("running");
    if unresponsive {
        item["unresponsiveAt"] = json!(AT);
    }
    item
}

fn answer(run: &str) -> Value {
    let mut item = item("run_interrupt_result", json!({"runId": run}));
    item["id"] = json!(format!("answer-{run}"));
    item["ordinal"] = json!(2);
    item["status"] = json!("completed");
    item
}

fn task(id: &str, kind: &str, description: Value) -> Value {
    json!({"taskId": id, "kind": kind, "description": description, "needsUserAction": false})
}

fn servers() -> Value {
    json!([
        task("one", "command", json!("npm run dev")),
        task("two", "subagent", json!("Review the parser"))
    ])
}

/// The thread at work, whose agent was asked to stop.
pub(super) fn running(unresponsive: bool) -> Scene {
    let runs = json!([run("r", 1, "running")]);
    Scene::stopped(true, runs, json!([stop("r", unresponsive)]), json!([]))
}

/// Five hundred commands in the background, more than any window holds.
fn many() -> Vec<Value> {
    let names = (0..500).map(|n| (format!("n{n}"), json!(format!("job {n}"))));
    names.map(|(id, name)| task(&id, "command", name)).collect()
}

/// The question before a whole list of them is killed.
pub(super) fn asked_of_many() -> Scene {
    let runs = json!([run("r", 1, "running")]);
    let items = json!([stop("r", true)]);
    let mut scene = Scene::stopped(true, runs, items, json!(many()));
    scene.click("Force stop");
    scene
}

/// The question before the work that an ended run left is killed.
pub(super) fn asked() -> Scene {
    let ended = json!([run("r", 1, "interrupted")]);
    let mut scene = Scene::stopped(true, ended, json!([stop("r", true)]), servers());
    scene.click("Force stop");
    scene
}

impl Scene {
    /// The thread `t`, on a server that can force stop or not.
    fn stopped(able: bool, runs: Value, items: Value, tasks: Value) -> Self {
        let mut scene = Self::new(json!([]), json!([]));
        let config = json!({"type": "snapshot", "config": {"settings": {},
            "environment": {"capabilities": {"threadForceStop": able}},
            "providers": [{"instanceId": "codex", "driver": "codex", "displayName": "Codex"}]}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [row("t"), row("other")]}});
        scene.app().load_offline(&config, &shell).unwrap();
        scene.list(&runs, tasks);
        scene.has(runs, items);
        scene.requests();
        scene
    }

    /// The thread's row: the state of its last run, and the work left in the background.
    fn list(&mut self, runs: &Value, tasks: Value) {
        let mut thread = row("t");
        let last = runs.as_array().unwrap().last().unwrap();
        let works = last["status"] == "running";
        thread["status"] = json!(if works { "running" } else { "idle" });
        thread["latestRunId"] = last["id"].clone();
        thread["activeRunId"] = if works {
            last["id"].clone()
        } else {
            Value::Null
        };
        thread["pendingBackgroundTasks"] = tasks;
        self.sequence += 1;
        let event = json!({"kind": "thread.updated", "sequence": self.sequence,
            "location": "active", "thread": thread});
        self.receive(Event::Data(Route::Shell, event));
    }

    /// The thread's content, sent anew.
    fn has(&mut self, runs: Value, items: Value) {
        self.sequence += 1;
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": self.sequence,
            "projection": {"thread": {"id": "t"}, "runs": runs, "turnItems": items,
                "visibleTurnItems": [], "runtimeRequests": []}});
        self.receive(Event::Data(Route::Thread("t".into()), snapshot));
        self.harness.run_steps(2);
    }

    /// The Force stops sent since the last call.
    fn forced(&self) -> Vec<(String, Value)> {
        let sent = self.requests().into_iter();
        sent.filter(|(_, method, _)| *method == "orchestration.forceStopThread")
            .map(|(key, _, payload)| (key, payload))
            .collect()
    }

    fn press(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            self.harness.event(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        self.harness.run_steps(2);
    }

    /// Whether the seconds of a Stop are counted.
    fn counts(&self) -> bool {
        let causes = self.harness.ctx.repaint_causes();
        let ours = |file: &str| file.ends_with("composer_notices.rs");
        causes.iter().any(|cause| ours(cause.file))
    }
}

#[test]
fn a_stop_shows_until_the_agent_answers_it() {
    let runs = json!([run("r", 1, "running")]);
    let mut scene = Scene::stopped(true, runs.clone(), json!([]), json!([]));
    assert!(!scene.shows(STOPPING));
    assert!(!scene.counts());

    // How long ago it was asked, and nothing to press while the agent can still answer.
    scene.has(runs.clone(), json!([stop("r", false)]));
    assert!(scene.shows(STOPPING), "{:?}", scene.texts());
    assert!(scene.counts());
    let asked = crate::timeline::parse_time(AT).unwrap();
    let elapsed = |scene: &Scene| {
        let seconds = (scene.harness.state().now - asked).num_seconds();
        crate::ui::lifecycle::elapsed_label(seconds)
    };
    assert!(scene.shows(&elapsed(&scene)), "{:?}", scene.texts());
    assert!(!scene.shows("Force stop"));

    scene.has(runs.clone(), json!([stop("r", true)]));
    for text in [IGNORED, "Force stop"] {
        assert!(scene.shows(text), "{text}: {:?}", scene.texts());
    }
    assert!(!scene.shows(STOPPING));

    // Answered, or of a run that ended meanwhile: nothing is stopping any more.
    scene.has(runs, json!([stop("r", true), answer("r")]));
    assert!(!scene.shows(IGNORED) && !scene.counts());
    let ended = json!([run("r", 1, "interrupted")]);
    scene.list(&ended, json!([]));
    scene.has(ended, json!([stop("r", true)]));
    assert!(!scene.shows(IGNORED) && !scene.counts());
}

/// The right to operate is what the server asks for.
#[test]
fn a_session_that_may_not_operate_is_offered_none() {
    let mut scene = asked();
    let command = scene.app().confirm.as_ref().unwrap().command.clone();
    let session = |scene: &mut Scene, permissions: Value| {
        let answer = json!({"authenticated": true, "permissions": permissions});
        let route = Route::Rpc("auth-session".into());
        scene.receive(Event::Data(route, answer));
    };
    session(&mut scene, json!(["orchestration:read"]));
    assert!(scene.app().confirm.is_none(), "the question closes");
    scene.app().force_stop(&command);
    assert_eq!(scene.forced(), []);
    for text in [IGNORED, "It may be short on memory."] {
        assert!(scene.shows(text), "{text}: {:?}", scene.texts());
    }
    assert!(!scene.shows("Force stop"), "{:?}", scene.texts());
    assert!(!scene.app().ask_force_stop());
    session(&mut scene, json!(["orchestration:operate"]));
    assert!(scene.shows("Force stop"));
}

#[test]
fn a_server_that_cannot_force_offers_none() {
    let ignored = json!([stop("r", true)]);
    let ended = json!([run("r", 1, "interrupted")]);
    let mut scene = Scene::stopped(false, ended, ignored, servers());
    for text in [IGNORED, "It may be short on memory."] {
        assert!(scene.shows(text), "{text}: {:?}", scene.texts());
    }
    assert!(!scene.shows("Force stop"));
    assert!(!scene.app().ask_force_stop());
    assert!(scene.app().confirm.is_none());
}

/// The run ended, and the work it left does not stop: the reader sees what dies before it does.
#[test]
fn the_work_of_a_run_that_ended_is_named_then_killed_once() {
    let ended = json!([run("r", 1, "interrupted")]);
    let mut scene = Scene::stopped(true, ended.clone(), json!([stop("r", false)]), servers());
    // Its provider can still stop it: the notice of the work says so already.
    assert!(!scene.shows(STOPPING) && !scene.shows(IGNORED));
    scene.has(ended, json!([stop("r", true)]));
    scene.click("Force stop");
    assert!(scene.shows(NAMED), "{:?}", scene.texts());
    assert_eq!(scene.forced(), []);

    // The key that would open the question answers it only once it was let go and pressed again.
    scene.press(egui::Key::Escape);
    assert!(scene.app().confirm.is_none());
    assert_eq!(scene.forced(), []);
    scene.click("Force stop");
    scene.press(egui::Key::Enter);
    let sent = scene.forced();
    let [(key, payload)] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(*payload, json!({"threadId": "t", "runId": "r"}));

    // One at a time, whoever asks.
    assert!(scene.shows("Force stopping..."));
    scene.click("Force stopping...");
    assert!(scene.app().ask_force_stop());
    assert!(scene.app().confirm.is_none());
    // Refused, it can be asked again; the server knows better than the client what began.
    let refused = "A new turn started, so nothing was force stopped.";
    scene.receive(Event::Failed(Route::Rpc(key.clone()), refused.into()));
    assert!(scene.shows(refused), "{:?}", scene.texts());
    scene.click("Force stop");
    assert!(scene.app().confirm.is_some());
}

/// The kill of a run at work ends what runs in the background too: it is named as well, and the
/// question closes when a task begins.
#[test]
fn the_work_beside_a_run_is_named_too() {
    let runs = json!([run("r", 1, "running")]);
    let ignored = json!([stop("r", true)]);
    let open = |tasks: Value| {
        let mut scene = Scene::stopped(true, runs.clone(), ignored.clone(), tasks);
        scene.click("Force stop");
        assert!(scene.app().confirm.is_some());
        scene
    };
    let mut scene = open(servers());
    assert!(scene.shows(NAMED), "{:?}", scene.texts());
    // The server is told of the thread and the run: it kills the agent, whatever that runs.
    scene.press(egui::Key::Enter);
    let sent = scene.forced();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, json!({"threadId": "t", "runId": "r"}));

    // One that ends by itself, or a run that ends and leaves them, changes nothing to what was read.
    let mut scene = open(servers());
    scene.list(&runs, json!([servers()[0]]));
    assert!(scene.app().confirm.is_some());
    let ended = json!([run("r", 1, "interrupted")]);
    scene.list(&ended, json!([servers()[0]]));
    scene.has(ended, ignored.clone());
    assert!(scene.app().confirm.is_some());

    for tasks in [json!([]), servers()] {
        let mut scene = open(tasks.clone());
        let command = scene.app().confirm.as_ref().unwrap().command.clone();
        let mut more = tasks.as_array().unwrap().clone();
        more.push(task("new", "command", json!("make deploy")));
        scene.list(&runs, json!(more));
        assert!(scene.app().confirm.is_none());
        scene.app().force_stop(&command);
        assert_eq!(scene.forced(), []);
    }
}

#[test]
fn what_was_not_named_is_not_killed() {
    let ended = json!([run("r", 1, "interrupted")]);
    let ignored = json!([stop("r", true)]);
    let asked = || {
        let mut scene = asked();
        let command = scene.app().confirm.as_ref().unwrap().command.clone();
        (scene, command)
    };
    // A task that ended by itself changes nothing to what was read.
    let (mut scene, _) = asked();
    let one = json!([task("one", "command", json!("npm run dev"))]);
    scene.list(&ended, one);
    assert!(scene.app().confirm.is_some());

    let more = json!([
        task("one", "command", json!("npm run dev")),
        task("new", "command", json!("make deploy"))
    ]);
    let renewed = json!([run("r", 1, "interrupted"), run("s", 2, "running")]);
    let began = |scene: &mut Scene| {
        scene.list(&renewed, servers());
        scene.has(renewed.clone(), ignored.clone());
    };
    let changes: [&dyn Fn(&mut Scene); 5] = [
        &|scene| scene.list(&ended, more.clone()),
        &|scene| scene.list(&ended, json!([])),
        &began,
        &|scene| scene.show("other", json!([]), json!([])),
        &|scene| {
            scene.app().forget_server();
            scene.harness.run_steps(2);
        },
    ];
    for (at, change) in changes.into_iter().enumerate() {
        let (mut scene, command) = asked();
        change(&mut scene);
        assert!(scene.app().confirm.is_none(), "change {at}");
        // Confirmed in the same moment, it sends nothing.
        scene.app().force_stop(&command);
        assert_eq!(scene.forced(), [], "change {at}");
    }
}

/// An agent chose the names. All of them are there: a list too long for the window scrolls, and the
/// answers stay in it.
#[test]
fn all_the_work_is_listed_under_bounded_names() {
    let mut tasks = vec![
        task("odd", "command", json!("make\n\n  \u{202e}all\u{7}")),
        task("long", "command", json!("x".repeat(100_000))),
        task("unknown", "from_the_future", Value::Null),
        json!("not a task"),
    ];
    tasks.extend(many());
    let ended = json!([run("r", 1, "failed")]);
    let mut scene = Scene::stopped(true, ended, json!([stop("r", true)]), json!(tasks));
    assert!(scene.app().ask_force_stop());
    let message = scene.app().confirm.as_ref().unwrap().message.clone();
    let (_, listed) = message.split_once('\n').expect("a list");
    let names: Vec<&str> = listed.split('\n').collect();
    assert_eq!(names[0], "\u{2022} make U+202EallU+0007");
    assert!(names[1].starts_with("\u{2022} xxx") && names[1].ends_with('\u{2026}'));
    assert_eq!(
        names[2..5],
        [
            "\u{2022} background task",
            "\u{2022} background task",
            "\u{2022} job 0"
        ]
    );
    assert_eq!((names.len(), names[503]), (504, "\u{2022} job 499"));
    assert!(names.iter().all(|name| name.chars().count() < 110));
    let odd = |c: char| c != '\n' && c.is_control() || c == '\u{202e}';
    assert!(!message.contains(odd));
}

#[test]
fn a_list_longer_than_the_window_scrolls_under_the_question() {
    let mut scene = asked_of_many();
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    // How far down the list what shows of it starts, and whether its end does.
    let place = |scene: &Scene| {
        let texts = scene.texts();
        let of = |wanted: &str| {
            let mut found = texts.iter().filter(|(text, _)| text.contains(wanted));
            found.next_back().unwrap_or_else(|| panic!("{wanted}")).1
        };
        for answer in ["Cancel", "Agent not responding to Stop"] {
            assert!(window.contains_rect(of(answer)), "{answer}");
        }
        let (list, answers) = (of("job 499"), of("Cancel"));
        (list.top(), list.bottom() < answers.top())
    };
    let (top, whole) = place(&scene);
    assert!(top > 0.0 && !whole);
    scene.press(egui::Key::ArrowDown);
    let (lower, _) = place(&scene);
    assert!(lower < top);
    scene.press(egui::Key::PageDown);
    assert!(place(&scene).0 < lower - 300.0);
    scene.press(egui::Key::End);
    let (_, whole) = place(&scene);
    assert!(whole);
    scene.press(egui::Key::Home);
    assert_eq!(place(&scene).0, top);
    // The wheel goes there too.
    scene
        .harness
        .event(egui::Event::PointerMoved(window.center()));
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -200.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    };
    scene.harness.event(wheel);
    scene.harness.run_steps(20);
    assert!(place(&scene).0 < top);
    // Asked again, it is read from its start.
    assert_eq!(scene.forced(), []);
    scene.press(egui::Key::Escape);
    scene.click("Force stop");
    assert_eq!(place(&scene).0, top);
}
