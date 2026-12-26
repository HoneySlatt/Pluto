//! What the form's fields send, whatever the kind of schedule, and what the list's rows do.

use super::*;

/// Saves, checks that it went, and says no: the form stays as it is.
fn try_save(client: &mut Client) -> Value {
    client.click("Save task");
    let (key, input) = asked(client, SAVE);
    client.answer(&key, Err("Not now."));
    input
}

/// Chooses `value` in the menu of the control called `name`.
fn choose(client: &mut Client, name: &str, value: &str) {
    client.click_named(name);
    client.click(value);
}

#[test]
fn a_task_goes_where_the_form_says() {
    let mut client = page();
    edit(&mut client, "daily");
    choose(&mut client, "Project", "Yuna");
    choose(&mut client, "Workspace", "Create a new worktree");
    fill(&mut client, "Base branch", " dev ");
    let input = try_save(&mut client);
    assert_eq!(input["projectId"], "q");
    let place = |origin: bool| {
        json!({"type": "worktree", "baseRef": "dev",
        "startFromOrigin": origin})
    };
    assert_eq!(input["workspaceStrategy"], place(true));
    client.click_named("Start from origin");
    assert_eq!(try_save(&mut client)["workspaceStrategy"], place(false));
    fill(&mut client, "Base branch", "");
    let input = try_save(&mut client);
    assert_eq!(input["workspaceStrategy"]["baseRef"], "main");

    choose(&mut client, "Workspace", "Use a specific checkout");
    assert!(!client.has_named("Base branch") && !client.has_named("Start from origin"));
    client.click("Save task");
    assert!(client.shows("Enter the path of the checkout to run in."));
    assert_eq!(client.sent(), []);
    fill(&mut client, "Checkout path", " /srv/pluto ");
    let place = json!({"type": "existing_worktree", "worktreePath": "/srv/pluto"});
    assert_eq!(try_save(&mut client)["workspaceStrategy"], place);
    choose(&mut client, "Workspace", "Use the project checkout");
    assert!(!client.has_named("Checkout path"));
    let place = json!({"type": "root"});
    assert_eq!(try_save(&mut client)["workspaceStrategy"], place);
}

/// Another project picked by mistake is given up for the task's own, archived since.
#[test]
fn a_task_can_go_back_to_its_archived_project() {
    let mut client = page();
    let own = &mut client.app().state.projects[0];
    own.archived_at = Some("2026-12-01T10:00:00.000Z".into());
    edit(&mut client, "daily");
    choose(&mut client, "Project", "Yuna");
    assert_eq!(try_save(&mut client)["projectId"], "q");
    choose(&mut client, "Project", "Pluto");
    assert_eq!(try_save(&mut client)["projectId"], "p");
}

#[test]
fn a_task_runs_on_the_model_chosen() {
    let mut client = page();
    let models = &mut client.app().state.config["providers"][0]["models"];
    let other = json!({"slug": "gpt-7", "name": "GPT-7"});
    models.as_array_mut().unwrap().push(other);
    edit(&mut client, "daily");
    client.click_named("Model");
    client.click("GPT-7");
    client.steps(2);
    let model = &try_save(&mut client)["modelSelection"];
    assert_eq!(
        (&model["instanceId"], &model["model"]),
        (&json!("codex"), &json!("gpt-7"))
    );
}

#[test]
fn a_task_runs_on_the_days_and_at_the_time_chosen() {
    let mut client = page();
    edit(&mut client, "daily");
    fill(&mut client, "Run at", " 07:30 ");
    // Every day is on, and one at least stays.
    for day in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
        client.click(day);
    }
    let schedule = json!({"type": "fixed_time", "timeOfDay": "07:30", "weekdays": [0]});
    assert_eq!(try_save(&mut client)["schedule"], schedule);
    client.click("We");
    client.click("Su");
    assert_eq!(try_save(&mut client)["schedule"]["weekdays"], json!([3]));
    fill(&mut client, "Run at", "24:00");
    client.click("Save task");
    assert!(client.shows("Enter the time as HH:MM."));

    client.click("Every interval");
    fill(&mut client, "Run every", "2.5");
    let schedule = json!({"type": "interval", "everyMs": 150_000});
    assert_eq!(try_save(&mut client)["schedule"], schedule);
    fill(&mut client, "Run every", "0");
    client.click("Save task");
    assert!(client.shows("Enter an interval of at least one minute."));
    assert_eq!(client.sent(), []);
}

#[test]
fn a_one_time_task_is_offered_the_next_hour() {
    let mut client = page();
    edit(&mut client, "daily");
    let before = chrono::Utc::now();
    client.click("Once");
    let schedule = &try_save(&mut client)["schedule"];
    assert_eq!(schedule["type"], "once");
    let at = crate::timeline::parse_time(schedule["runAt"].as_str().unwrap()).unwrap();
    let ahead = (at - before).num_seconds();
    assert!((0..=3600).contains(&ahead), "{ahead}");
    // A date that was typed is not replaced.
    fill(&mut client, "Run at", "2030-01-31 09:00");
    client.click("Every interval");
    client.click("Once");
    let schedule = &try_save(&mut client)["schedule"];
    let at = crate::timeline::parse_time(schedule["runAt"].as_str().unwrap()).unwrap();
    let at = at.with_timezone(&chrono::Local);
    assert_eq!(at.format("%Y-%m-%d %H:%M").to_string(), "2030-01-31 09:00");
}

#[test]
fn a_task_needs_a_title_a_prompt_a_project_and_a_model() {
    let lacks = "Add a title, prompt, project, and model.";
    type Take = fn(&mut Client);
    let takes: [Take; 4] = [
        |client| fill(client, "Name", " "),
        |client| fill(client, "Prompt", " "),
        |client| draft(client).project_id = "gone".into(),
        |client| draft(client).model = None,
    ];
    for (index, take) in takes.into_iter().enumerate() {
        let mut client = page();
        edit(&mut client, "daily");
        take(&mut client);
        client.click("Save task");
        assert!(client.shows(lacks), "{index}");
        assert_eq!(client.sent(), [], "{index}");
        assert!(editing(&mut client), "{index}");
    }
}

#[test]
fn a_rows_switch_pauses_its_task_and_a_refusal_is_said() {
    let mut paused = daily();
    paused["enabled"] = json!(false);
    let mut client = page_of(TALL, None, &[issues(), paused]);
    for (title, id, on) in [
        ("Triage new issues", "issues", false),
        ("Check the logs", "daily", true),
    ] {
        let menu = client
            .harness
            .get_by_label(&format!("Actions for {title}"))
            .rect();
        click_at(&mut client, menu.left_center() - Vec2::new(20.0, 0.0));
        let (key, input) = asked(&mut client, "scheduledTasks.setEnabled");
        assert_eq!(key, format!("scheduled-mutation:{id}"));
        assert_eq!(input, json!({"id": id, "enabled": on}));
    }
    client.answer("scheduled-mutation:issues", Ok(json!({})));
    assert_eq!(client.toasts(), Vec::<String>::new());
    client.answer("scheduled-mutation:daily", Err("Unknown project."));
    assert_eq!(client.toasts(), ["Could not update scheduled task"]);
    assert!(client.mentions("Unknown project."));
}

#[test]
fn a_task_is_deleted_once_it_is_confirmed() {
    let delete = |client: &mut Client, title: &str| {
        client.click_named(&format!("Actions for {title}"));
        client.click("Delete");
    };
    let asks = "Delete \"Check the logs\"?";
    let mut client = page();
    delete(&mut client, "Check the logs");
    assert!(
        client.shows(asks) && client.shows("This cannot be undone."),
        "{:?}",
        client.texts()
    );
    assert_eq!(client.sent(), []);
    client.press(Key::Escape);
    assert!(!client.shows(asks));
    assert_eq!(client.app().settings_page, Some(SCHEDULED_TASKS_PAGE));
    assert_eq!(client.sent(), []);

    // The keyboard begins at what ends nothing.
    delete(&mut client, "Check the logs");
    assert_eq!(client.focused().as_deref(), Some("Cancel"));
    client.press(Key::Enter);
    assert!(!client.shows(asks));
    assert_eq!(client.sent(), []);
    delete(&mut client, "Check the logs");
    client.press(Key::Tab);
    client.press(Key::Enter);
    let (key, input) = asked(&mut client, "scheduledTasks.delete");
    assert_eq!(input, json!({"id": "daily"}));
    assert!(!client.shows(asks));
    client.answer(&key, Err(NO_RECEIPT));
    assert_eq!(client.toasts(), ["Could not update scheduled task"]);

    // A webhook's address goes with it, which is said.
    delete(&mut client, "Triage new issues");
    assert!(client.mentions("Its webhook URL stops working at once."));
    // The question goes once the task does, or the connection.
    list(&mut client, &[daily()]);
    assert!(!client.mentions("Its webhook URL stops working at once."));
    delete(&mut client, "Check the logs");
    client.lose_connection();
    assert!(!client.shows(asks));
    client.reconnect();
    assert!(!client.shows(asks));
}

#[test]
fn a_failure_of_any_length_stays_on_its_tasks_card() {
    let error = "The workspace could not be prepared: fatal: invalid reference: origin/main. ";
    let mut failed = issues();
    failed["lastRunStatus"] = json!("failed");
    failed["lastRunError"] = json!(error.repeat(12));
    let mut client = page_of(WIDE, None, &[failed, daily()]);
    let card = place(&client, "Triage {{body.issue.title}}");
    let start = "On webhook \u{b7} Listening \u{b7} failed \u{b7} The workspace";
    let texts = client.texts();
    let (_, drawn) = texts
        .iter()
        .find(|(text, _)| text.starts_with(start))
        .unwrap();
    let switch = client
        .harness
        .get_by_label("Actions for Triage new issues")
        .rect();
    assert!(drawn.right() < switch.left() && drawn.left() == card.left());
    assert!(
        drawn.height() < 60.0,
        "a trace would push the other tasks away"
    );
    // The next task is under it.
    assert!(place(&client, "Check the logs").top() > drawn.bottom());
    // The whole is a hover away, and a screen reader has it.
    client
        .harness
        .event(egui::Event::PointerMoved(drawn.center()));
    client.steps(1);
    client.pass(1.0);
    let whole = |(text, rect): &(String, Rect)| text.ends_with(error) && rect.height() > 60.0;
    assert!(client.texts().iter().any(whole), "{:?}", client.texts());
    assert!(spoken(&client, &error.repeat(12)));
    // A short one says all it has on its line, with nothing more to show.
    let short = place(&client, "Daily at 09:00 \u{b7} Not scheduled");
    assert!(short.height() < 20.0);
}

#[test]
fn a_failure_of_any_length_is_cut_in_the_list_of_requests_and_whole_in_its_own() {
    let mut failed = issues();
    failed["lastRunStatus"] = json!("failed");
    failed["lastRunError"] = json!("The workspace could not be prepared. ".repeat(20));
    failed["lastRunAt"] = json!(chrono::Utc::now().to_rfc3339());
    let mut client = page_of(WIDE, None, &[failed]);
    let height = |client: &Client| {
        let texts = client.texts();
        let mut said = texts
            .iter()
            .filter(|(text, _)| text.starts_with("The task's last run"));
        said.next().expect("the failure").1.height()
    };
    deliveries(&mut client);
    assert!(height(&client) < 60.0);
    client.click("Accepted");
    let (key, _) = asked(&mut client, DETAIL);
    client.answer(&key, Ok(whole("d1", json!({}))));
    assert!(height(&client) > 100.0);
}

#[test]
fn a_refusal_of_any_length_leaves_the_buttons_in_the_window() {
    let mut client = page_of(Vec2::new(720.0, 600.0), None, &[issues()]);
    edit(&mut client, "issues");
    client.click("Save task");
    let (key, _) = asked(&mut client, SAVE);
    let refusal = "Expected a string at schedule.filters, got a number. ".repeat(40);
    client.answer(&key, Err(&refusal));
    assert!(spoken(&client, &refusal));
    // `click` fails on what is out of the window.
    client.click("Save task");
    asked(&mut client, SAVE);
}

/// The contract allows an hour of one digit, and T3's editor pads it: a task that another client
/// or an agent saved so can be saved again without typing its time anew.
#[test]
fn a_task_saved_elsewhere_at_half_past_nine_can_be_saved_again() {
    let mut client = page();
    let mut early = daily();
    early["schedule"]["timeOfDay"] = json!("9:30");
    list(&mut client, &[early]);
    edit(&mut client, "daily");
    draft(&mut client).title = "Read the logs".into();
    client.steps(2);
    client.click("Save task");
    let texts = client.texts();
    let sent = client.sent();
    let [Sent::Request(SAVE, _, input)] = &sent[..] else {
        panic!("not saved: {sent:?} {texts:?}");
    };
    assert_eq!(input["schedule"]["timeOfDay"], "09:30");
}
