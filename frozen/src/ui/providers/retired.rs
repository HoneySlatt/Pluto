//! The agents a server no longer drives: Grok's first one, which T3 retired for Grok Build
//! (docs/adr/0088-grok-through-t3s-grok-build.md), and those Pluto dropped: Kimi Code and Z Code
//! (docs/adr/0100-of-the-agents-t3-lacks-mistral-vibe-stays.md), then DeepSeek Harness, Mistral Vibe
//! and Ollama (docs/adr/0112-deepseek-mistral-and-local-models-through-opencode.md). A thread on one
//! can still be read, its composer says why it cannot go on, and no turn starts on it from anywhere
//! else.
use crate::app::App;
use crate::model::is_retired;

/// Why the retired agent whose default instance is `id` takes no message, for a server that lists
/// it no more. Grok's words are the server's own (`ProviderAdapterRegistryLookupError`).
fn not_listed(id: &str) -> Option<&'static str> {
    match id {
        "grok" => Some(
            "The legacy Grok Build ACP integration was retired. Choose another provider to continue.",
        ),
        "kimiCode" => {
            Some("Pluto no longer drives Kimi Code. Choose another provider to continue.")
        }
        "zcode" => Some("Pluto no longer drives Z Code. Choose another provider to continue."),
        "deepseekHarness" => {
            Some("Pluto no longer drives DeepSeek Harness. Choose another provider to continue.")
        }
        "mistralVibe" => {
            Some("Pluto no longer drives Mistral Vibe. Choose another provider to continue.")
        }
        "ollama" => Some("Pluto no longer drives Ollama. Choose another provider to continue."),
        _ => None,
    }
}

impl App {
    /// Why the agent `instance_id` takes no message any more, in the server's words; none for one
    /// that is not retired, or that the server still runs.
    pub(crate) fn retired_agent(&self, instance_id: &str) -> Option<&str> {
        let providers = self.providers();
        match providers.iter().find(|p| p["instanceId"] == instance_id) {
            Some(provider) => is_retired(provider).then(|| {
                ["unavailableReason", "message"]
                    .iter()
                    .filter_map(|key| provider[*key].as_str())
                    .find(|reason| !reason.trim().is_empty())
                    .or_else(|| not_listed(provider["driver"].as_str()?))
                    .unwrap_or_default()
            }),
            // The server lists nothing for an agent that was never set up. Its id is then all
            // that tells it.
            None if providers.is_empty() => None,
            None => not_listed(instance_id),
        }
    }

    /// Whether a turn may start in `thread` on the agent `instance_id`, and says why when it may
    /// not. Whatever starts a turn in a thread asks this: `start_turn` for every message, and the
    /// few that send none for themselves.
    pub(crate) fn may_start_turn_in(&mut self, thread: &str, instance_id: &str) -> bool {
        self.may_write_to(thread) && self.may_start_turn(instance_id)
    }

    /// The agent's part of `may_start_turn_in`, for what makes its thread first.
    pub(crate) fn may_start_turn(&mut self, instance_id: &str) -> bool {
        let Some(reason) = self.retired_agent(instance_id).map(str::to_owned) else {
            return true;
        };
        self.notify(crate::ui::toasts::Kind::Warning, reason);
        false
    }

    /// What `retired_agent` says of the one the composer would send to. An image goes to Codex
    /// whatever the chat is on.
    pub(crate) fn composer_retired(&self, draft: bool) -> Option<&str> {
        if self.image_on(draft) {
            return None;
        }
        self.retired_agent(&self.composer_model_selection(draft).instance_id)
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{self, Key, Modifiers, Vec2};
    use egui_kittest::kittest::Queryable as _;
    use serde_json::{Value, json};

    use crate::protocol::Action;
    use crate::ui::providers::testing::{self, Client, RETIRED};

    const NOT_THERE: &str =
        "The legacy Grok Build ACP integration was retired. Choose another provider to continue.";
    const DROPPED: [(&str, &str); 5] = [
        ("kimiCode", "Kimi Code"),
        ("zcode", "Z Code"),
        ("deepseekHarness", "DeepSeek Harness"),
        ("mistralVibe", "Mistral Vibe"),
        ("ollama", "Ollama"),
    ];
    const ASK: &str = "Ask anything, @tag files/folders, $use skills, or / for commands";

    fn ready(driver: &str, slug: &str, name: &str) -> Value {
        json!({"instanceId": driver, "driver": driver, "enabled": true, "installed": true,
            "status": "ready", "auth": {"status": "authenticated"},
            "models": [{"slug": slug, "name": name, "isDefault": true}]})
    }

    fn codex() -> Value {
        ready("codex", "gpt-6", "GPT-6")
    }

    fn grok_build() -> Value {
        ready("cursor", "grok-build", "Grok Build Fast")
    }

    /// The agent on an older server, which still runs it.
    fn running() -> Value {
        ready("grok", "grok-old", "Grok Classic")
    }

    fn retired() -> Value {
        testing::retired("grok")
    }

    fn on_grok(providers: Value) -> Client {
        Client::new(json!({}), providers, "grok")
    }

    impl Client {
        /// Opens the open thread's model picker.
        fn open_picker(&mut self, query: &str) {
            let app = self.harness.state_mut();
            app.picker_query = query.to_owned();
            app.open_menu = Some("model-picker".into());
            self.harness.run_steps(3);
        }

        /// Writes in the composer and presses Enter.
        fn say(&mut self, text: &str) {
            let app = self.harness.state_mut();
            app.composer = text.to_owned();
            let editor = app.composer_rect.expect("a composer").min + Vec2::splat(40.0);
            self.click_at(editor);
            self.harness.event(egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            self.harness.run_steps(3);
        }
    }

    #[test]
    fn a_thread_on_the_retired_agent_is_read_and_says_why_it_cannot_go_on() {
        let mut client = on_grok(json!([codex(), retired()]));
        client.assert_shows("Read the notes");
        client.assert_shows(RETIRED);
        client.say("Go on");
        let app = client.harness.state();
        assert_eq!(app.composer, "Go on", "the message is lost");
        let titles = app.toasts.titles();
        assert_eq!(titles, [RETIRED], "the message left, or nothing was said");
    }

    /// The agents Pluto dropped: a server without them lists a saved instance as unavailable, and
    /// nothing for one that was never set up.
    #[test]
    fn a_thread_on_an_agent_pluto_dropped_is_read_and_says_why_it_cannot_go_on() {
        for (driver, name) in DROPPED {
            let reason = format!("Pluto no longer drives {name}. Its threads can still be read.");
            let listed = json!({"instanceId": driver, "driver": driver, "displayName": name,
                "enabled": false, "installed": false, "status": "disabled", "models": [],
                "availability": "unavailable", "unavailableReason": reason, "message": reason});
            let unlisted =
                format!("Pluto no longer drives {name}. Choose another provider to continue.");
            for (providers, said) in [
                (json!([codex(), listed]), &reason),
                (json!([codex()]), &unlisted),
            ] {
                let mut client = Client::new(json!({}), providers, driver);
                client.assert_shows("Read the notes");
                client.assert_shows(said);
                client.say("Go on");
                assert_eq!(client.turns(), Vec::<String>::new());
                let app = client.harness.state();
                assert_eq!(app.composer, "Go on", "the message is lost");
                assert_eq!(app.toasts.titles(), [said.as_str()]);
                assert_eq!(app.provider_driver(driver).as_deref(), Some(driver));
            }
        }
    }

    /// Their saved instances stay on the page, off, to be read or deleted; no new one is offered.
    #[test]
    fn an_agent_pluto_dropped_is_not_offered_and_its_instance_stays_off() {
        let settings = json!({"providerInstances": {"kimiCode": {"driver": "kimiCode",
            "enabled": true, "config": {}}}});
        let gone = json!({"instanceId": "kimiCode", "driver": "kimiCode", "enabled": false,
            "installed": false, "status": "disabled", "models": [], "availability": "unavailable",
            "unavailableReason": "gone", "message": "gone"});
        let client = Client::new(settings, json!([codex(), gone.clone()]), "codex");
        let app = client.harness.state();
        let rows = app.provider_rows();
        let row = rows
            .iter()
            .find(|row| row.id == "kimiCode")
            .expect("its row");
        assert!(!row.enabled(Some(&gone)));
        for (driver, _) in DROPPED {
            assert!(
                super::super::driver_meta(driver).is_none(),
                "{driver} is offered"
            );
        }
    }

    /// Its line would otherwise stay for ever: a default instance has no other way to go.
    #[test]
    fn the_instance_of_an_agent_that_is_gone_can_be_deleted_and_one_that_runs_cannot() {
        let settings = json!({"providerInstances": {"kimiCode": {"driver": "kimiCode",
            "enabled": true, "config": {}}}});
        let open = |provider: Value| {
            let providers = json!([codex(), provider]);
            let mut client = Client::new(settings.clone(), providers, "codex");
            client.open_page("kimiCode");
            client.sent();
            client
        };
        let mut client = open(json!({"instanceId": "kimiCode", "driver": "kimiCode",
            "enabled": false, "availability": "unavailable"}));
        // The bin at the right of the title is a picture: only its name says what it is.
        let bin = |client: &Client| {
            let bin = client.harness.query_by_label("Delete Kimi Code");
            bin.map(|node| node.rect().center())
        };
        let at = bin(&client).expect("a way to delete it");
        client.click_at(at);
        client.assert_shows("Remove the Kimi Code provider instance?");
        assert_eq!(client.sent().len(), 0);
        client.click("Remove");
        let sent = client.sent().into_iter().find_map(|action| match action {
            Action::Request {
                method: "server.updateSettings",
                payload,
                ..
            } => Some(payload["providerInstanceMutation"].clone()),
            _ => None,
        });
        assert_eq!(
            sent,
            Some(json!({"operation": "remove", "instanceId": "kimiCode"}))
        );

        let runs = open(ready("kimiCode", "k3", "K3"));
        runs.assert_shows("Kimi Code");
        assert_eq!(bin(&runs), None);
    }

    /// The thread as one of the chats, whose messages can be sent again.
    fn as_a_chat(client: &mut Client) {
        let app = client.harness.state_mut();
        app.state.config["scratchWorkspaceRoot"] = "/fixture/scratch".into();
        app.state.projects[0].workspace_root = "/fixture/chats".into();
        client.harness.run_steps(3);
        let versions = "chat-file:read:versions:/fixture/chats";
        client.answer(versions, Ok(json!({"exists": false})));
        client.sent();
    }

    #[test]
    fn an_answer_cannot_be_made_again_by_the_retired_agent() {
        let mut client = Client::on_retired_agent();
        as_a_chat(&mut client);
        let app = client.harness.state_mut();
        app.branch_message("m", "Read the notes");
        client.assert_no_turn();

        // An agent chosen since can.
        client.open_picker("");
        client.click("GPT-6");
        client.sent();
        let app = client.harness.state_mut();
        app.branch_message("m", "Read the notes");
        client.harness.run_steps(2);
        let sent = client.sent();
        assert_eq!(Client::turns_of(&sent), ["orchestration.launchThread"]);
        // The version opens once the server has it.
        let launched = sent.into_iter().find_map(|action| match action {
            Action::Request {
                key,
                method: "orchestration.launchThread",
                ..
            } => Some(key),
            _ => None,
        });
        client.answer(&launched.expect("the new chat"), Ok(json!({})));
        assert_ne!(client.harness.state().selected.as_deref(), Some("t"));
    }

    #[test]
    fn a_message_edited_for_the_retired_agent_stays_in_its_editor() {
        let mut client = Client::on_retired_agent();
        as_a_chat(&mut client);
        let editing = ("m".to_owned(), "Read them again".to_owned());
        client.harness.state_mut().chat_versions.editing = Some(editing.clone());
        client.harness.run_steps(3);
        client.click("Send");
        client.assert_no_turn();
        let kept = client.harness.state().chat_versions.editing.clone();
        assert_eq!(kept, Some(editing), "the text is lost");
    }

    #[test]
    fn a_goal_of_the_retired_agent_is_not_resumed() {
        let mut client = Client::on_retired_agent();
        let threads = &mut client.harness.state_mut().state.threads;
        let thread = std::sync::Arc::make_mut(&mut threads[0]);
        thread.goal = Some(json!({"status": "paused", "objective": "Tidy the notes"}));
        client.harness.run_steps(3);
        client.click("Resume");
        client.assert_no_turn();
        client.harness.state_mut().toasts = Default::default();
        client.click("Clear");
        client.assert_no_turn();
    }

    /// The thread's run ended as `status`; with `held`, a message waits after it.
    fn with_runs(client: &mut Client, status: &str, held: bool) {
        let app = client.harness.state_mut();
        let mut detail = app.state.detail.as_deref().expect("the thread").clone();
        detail.runs[0].status = status.into();
        if held {
            let mut run = detail.runs[0].clone();
            run.id = "queued".into();
            run.status = "queued".into();
            run.queue_held = Some(true);
            run.ordinal = 2;
            detail.runs.push(run);
        }
        app.state.detail = Some(std::sync::Arc::new(detail));
    }

    #[test]
    fn a_stopped_run_and_a_held_queue_of_the_retired_agent_are_not_resumed() {
        let mut client = Client::on_retired_agent();
        with_runs(&mut client, "interrupted", false);
        client.harness.state_mut().resume_thread();
        client.assert_no_turn();

        let mut client = Client::on_retired_agent();
        with_runs(&mut client, "completed", true);
        client.harness.state_mut().resume_thread();
        client.assert_no_turn();
        // The server that still runs the agent goes on.
        let mut client = on_grok(json!([codex(), running()]));
        client.harness.state_mut().allow_turn_starts();
        client.sent();
        with_runs(&mut client, "completed", true);
        client.harness.state_mut().resume_thread();
        assert_eq!(client.turns(), ["queue.resume"]);

        // An agent chosen since goes on with the run, not with the message that waits after it.
        let mut client = Client::on_retired_agent();
        client.open_picker("");
        client.click("GPT-6");
        client.sent();
        with_runs(&mut client, "interrupted", true);
        client.harness.state_mut().resume_thread();
        // Each command waits for the server to take the one before it.
        for wanted in ["thread.interaction-mode.set", "message.dispatch"] {
            let command = client.sent().into_iter().find_map(|action| match action {
                Action::Dispatch(command) => Some(command),
                _ => None,
            });
            let command = command.expect("the run goes on");
            assert_eq!(command["type"], wanted);
            let id = command["commandId"].as_str().expect("an id");
            client.harness.state_mut().turn_command_done(id, true);
        }
        client.assert_no_turn();
    }

    #[test]
    fn a_workspace_that_failed_for_the_retired_agent_is_not_prepared_again() {
        let failed = |instance: &str| {
            let at = "2026-12-01T10:00:00.000Z";
            let model = json!({"instanceId": instance, "model": "m"});
            json!({"kind": "snapshot", "snapshotSequence": 3, "projection": {
                "thread": {"id": "t", "projectId": "p", "title": "Review the notes",
                    "modelSelection": model},
                "runs": [{"id": "r", "threadId": "t", "ordinal": 1, "status": "failed",
                    "modelSelection": model, "workspacePreparation": {"status": "failed"}}],
                "visibleTurnItems": [{"position": 0, "visibility": "local",
                    "sourceThreadId": "t", "sourceItemId": "e", "item": {"id": "e",
                        "threadId": "t", "runId": "r", "type": "error", "status": "failed",
                        "startedAt": at, "updatedAt": at,
                        "failure": {"code": "workspace_preparation_failed",
                            "message": "No such branch."}}}],
                "updatedAt": at}})
        };
        let retry = |instance: &str| {
            let mut client = Client::on_retired_agent();
            let app = client.harness.state_mut();
            app.load_offline_thread(&failed(instance)).expect("loads");
            client.harness.run_steps(3);
            client.click("Retry");
            client
        };
        retry("grok").assert_no_turn();
        assert_eq!(retry("codex").turns(), ["prepared-run.retry"]);
    }

    #[test]
    fn a_scheduled_task_of_the_retired_agent_is_not_run_by_hand() {
        let task = |id: &str, instance: &str| {
            json!({"id": id, "title": id,
            "modelSelection": {"instanceId": instance, "model": "m"}})
        };
        let mut client = Client::on_retired_agent();
        client.harness.state_mut().watch_scheduled_tasks();
        client.answer(
            "scheduled-tasks",
            Ok(json!({"tasks": [task("old", "grok"), task("new", "codex")]})),
        );
        client.sent();
        let run = |client: &mut Client, id: &str| {
            let app = client.harness.state_mut();
            app.scheduled_task_action(id, "scheduledTasks.runNow", json!({}));
        };
        run(&mut client, "old");
        client.assert_no_turn();
        run(&mut client, "new");
        assert_eq!(client.turns(), ["scheduledTasks.runNow"]);
    }

    #[test]
    fn a_server_that_lists_the_retired_agent_no_more_has_its_words_said() {
        let mut client = on_grok(json!([codex()]));
        client.assert_shows(NOT_THERE);
        assert_eq!(
            client.harness.state().provider_driver("grok").as_deref(),
            Some("grok"),
            "the thread lost its mark"
        );
        // Another agent that the server does not list is not taken for it.
        assert_eq!(client.harness.state().provider_driver("work"), None);
        // Before the server lists its agents, nothing is known of this one.
        client.providers(json!([]));
        client.assert_hides(NOT_THERE);
    }

    #[test]
    fn another_agent_can_take_the_thread() {
        let mut client = on_grok(json!([codex(), grok_build(), retired()]));
        client.assert_shows(RETIRED);
        client.open_picker("");
        // The picker opens on an agent that can go on.
        client.click("GPT-6");
        let chosen = client.harness.state().composer_model_selection(false);
        assert_eq!(chosen.instance_id, "codex");
        client.assert_hides(RETIRED);
        client.assert_shows(ASK);
        client.open_picker("Grok");
        client.click("Grok Build Fast");
        let chosen = client.harness.state().composer_model_selection(false);
        assert_eq!(chosen.instance_id, "cursor");
    }

    #[test]
    fn an_older_server_that_still_runs_it_goes_on_as_before() {
        let mut client = on_grok(json!([codex(), running()]));
        client.assert_shows(ASK);
        client.open_picker("Grok");
        client.assert_shows("Grok Classic");
        // Signed out there, it cannot run either.
        let mut signed_out = running();
        signed_out["auth"]["status"] = "unauthenticated".into();
        signed_out["message"] = "Run grok login.".into();
        client.providers(json!([codex(), signed_out]));
        client.assert_hides("Grok Classic");
        client.assert_shows("Run grok login.");
    }

    #[test]
    fn the_model_picker_offers_grok_build_and_not_the_retired_agent() {
        let mut signed_out = running();
        signed_out["auth"]["status"] = "unauthenticated".into();
        let mut client = Client::new(
            json!({}),
            json!([codex(), grok_build(), signed_out]),
            "codex",
        );
        // A new thread, which is held to no agent.
        client.harness.state_mut().start_draft(Some("p".into()));
        client.harness.run_steps(2);
        client.open_picker("Grok");
        client.assert_shows("Grok Build Fast");
        client.assert_hides("Grok Classic");
    }

    #[test]
    fn a_new_thread_never_starts_on_the_retired_agent() {
        let start_among = |settings: Value, providers: Value| {
            let mut client = Client::new(settings, providers, "codex");
            client.harness.state_mut().draft_model_in("p")
        };
        let start = |settings| start_among(settings, json!([retired(), codex(), grok_build()]));
        let saved = |instance: &str| json!({"defaultModelSelection": {"instanceId": instance, "model": "saved"}});
        assert_eq!(start(saved("grok")), "codex/gpt-6");
        assert_eq!(start(saved("cursor")), "cursor/saved");
        // The project's own default follows the same rule.
        let of_project = |instance: &str| {
            let mut settings = saved("codex");
            settings["projectSettingsOverrides"] = json!({"p": saved(instance)});
            settings
        };
        assert_eq!(start(of_project("grok")), "codex/saved");
        assert_eq!(start(of_project("cursor")), "cursor/saved");
        // Nor where the server lists it no more.
        let listed = || json!([codex(), grok_build()]);
        assert_eq!(start_among(saved("grok"), listed()), "codex/gpt-6");
        assert_eq!(start_among(of_project("grok"), listed()), "codex/saved");
    }
}
