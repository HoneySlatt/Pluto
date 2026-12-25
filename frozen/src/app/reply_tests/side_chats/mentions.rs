//! What `@` writes of a model or a project, and `:` of a skill, in a thread and in the side chat
//! beside it. The server's side is `projects.readFile` (`WorkspaceFileSystem.ts`), which reads the
//! skill's file by its path, outside the project too.

use super::two_composers::{
    TURNS, both_run, in_plan_mode, of, press_button, press_in, shortcuts, text_of, two, write,
};
use super::*;

const ENTER: egui::Key = egui::Key::Enter;
const TAB: egui::Key = egui::Key::Tab;
const FAILED: &str =
    "Couldn't insert skill instructions. Choose a complete, readable local skill file.";
const WAITS: &str = "Still inserting skill instructions into this message.";

/// Both threads with the agents, the projects and the skills to choose from.
pub(super) fn stocked() -> Desk {
    let mut desk = two();
    stock(&mut desk);
    desk.steps(2);
    desk.sent();
    desk
}

fn stock(desk: &mut Desk) {
    let skill = |name: &str, path: &str| {
        json!({"name": name, "path": path, "enabled": true, "scope": "user",
            "description": format!("What {name} does")})
    };
    let app = desk.app();
    app.state.config["scratchWorkspaceRoot"] = json!("/srv/plan-scratch");
    app.state.config["providers"] = json!([
        {"instanceId": "codex", "driver": "codex", "displayName": "Codex", "enabled": true,
            "status": "ready", "models": [
                {"slug": "gpt", "name": "GPT"},
                {"slug": "gpt-plan", "name": "GPT Plan"},
                {"slug": "old", "name": "Plan old", "isLegacy": true},
                {"slug": "hidden", "name": "Plan hidden"},
                {"slug": "mine", "name": "Plan mine", "isCustom": true}],
            "skills": [skill("review", "/skills/review/SKILL.md"),
                skill("remote", "acp://skill/remote")]},
        {"instanceId": "off", "driver": "claudeAgent", "displayName": "Claude", "enabled": false,
            "status": "ready", "models": [{"slug": "opus", "name": "Plan off"}]},
        {"instanceId": "local", "driver": "ollama", "displayName": "Ollama", "enabled": true,
            "status": "ready", "models": [{"slug": "llama", "name": "Plan chat"}]}]);
    app.client_settings["providerModelPreferences"]["codex"]["hiddenModels"] =
        json!(["hidden", "mine"]);
    let project = |id: &str, title: &str, folder: &str, archived: Value| json!({"id": id, "title": title, "workspaceRoot": folder, "archivedAt": archived});
    let projects = json!([
        project("p", "Demo", "/fixture/demo", Value::Null),
        project("roof", "Le Plàn", "/work/roof (1)", Value::Null),
        project("own", "Garden", "/work/plan-b", Value::Null),
        project("parent", "Other", "/plan/other", Value::Null),
        project("gone", "Plan gone", "/work/gone", json!(AT)),
        project("scratch", "No project", "/srv/plan-scratch", Value::Null)
    ]);
    app.state.projects = serde_json::from_value(projects).expect("projects");
}

/// The labels of the open menu that are among `known`, from the top.
fn listed(desk: &Desk, known: &[&str]) -> Vec<String> {
    let mut rows = desk.texts();
    rows.retain(|(text, _)| known.contains(&text.as_str()));
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    rows.into_iter().map(|(text, _)| text).collect()
}

/// Writes `text` in the empty composer of `thread`.
pub(super) fn typed(desk: &mut Desk, thread: &str, text: &str) {
    of(desk, thread, |app| app.composer.clear());
    desk.steps(1);
    press_in(desk, thread);
    write(desk, text);
}

/// The one file asked of the server since the last call: its request and what it says.
fn file_asked(desk: &mut Desk) -> (String, Value) {
    let mut asked = desk.requests();
    asked.retain(|(_, method, _)| *method == "projects.readFile");
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, _, input) = asked.remove(0);
    (key, input)
}

fn file_read(desk: &mut Desk, key: &str, contents: &str) {
    let file = json!({"relativePath": "/skills/review/SKILL.md", "contents": contents,
        "byteLength": contents.len(), "truncated": false});
    desk.receive(Event::Data(Route::Rpc(key.into()), file));
}

/// Writes "Please " and picks the skill `review` after it, by Tab; the file's request.
fn pick_review(desk: &mut Desk, thread: &str) -> (String, Value) {
    typed(desk, thread, "Please :rev");
    desk.sent();
    desk.key(TAB, NONE);
    assert_eq!(text_of(desk, thread), "Please :rev", "written once read");
    file_asked(desk)
}

fn toasts(desk: &mut Desk, title: &str) -> usize {
    let texts = desk.texts();
    texts.iter().filter(|(text, _)| text == title).count()
}

/// The models, the projects, then the files: only what can be used here.
#[test]
fn models_and_projects_come_before_the_files() {
    let known = [
        "GPT Plan",
        "Plan old",
        "Plan hidden",
        "Plan mine",
        "Plan off",
        "Plan chat",
        "Le Plàn",
        "Garden",
        "Other",
        "Plan gone",
        "No project",
        "plan.md",
    ];
    for (thread, _) in TURNS {
        let mut desk = stocked();
        // A bare `@`, or a single letter, finds no model.
        for short in ["@", "@p"] {
            typed(&mut desk, thread, short);
            assert_eq!(listed(&desk, &["GPT Plan", "Plan mine"]), [""; 0]);
        }
        typed(&mut desk, thread, "@plan");
        // A name that starts with the word is before one that only has it.
        let expected = ["Plan mine", "GPT Plan", "Le Plàn", "Garden"];
        assert_eq!(listed(&desk, &known), expected, "while the files are found");
        let searches = desk.requests();
        let search = searches
            .into_iter()
            .find(|(_, method, input)| {
                *method == "projects.searchEntries" && input["query"] == "plan"
            })
            .expect("the files are searched");
        let found = json!({"entries": [{"path": "docs/plan.md", "kind": "file"}],
            "truncated": false});
        desk.receive(Event::Data(Route::Rpc(search.0), found));
        let with_files = [&expected[..], &["plan.md"]].concat();
        assert_eq!(listed(&desk, &known), with_files);
        assert_eq!(text_of(&mut desk, thread), "@plan");
    }
}

/// A model is written as `model:<instance>/<model>`, a project as the link of its folder; the
/// caret follows, in the middle of the words too, and the message leaves with them.
#[test]
fn what_is_picked_is_written_and_sent() {
    let cases = [
        ("@gpt", "model:codex/gpt"),
        ("@garden", "[plan-b](/work/plan-b)"),
        ("@le", "[roof (1)](/work/roof%20%281%29)"),
    ];
    for (thread, other) in TURNS {
        for (word, written) in cases {
            let mut desk = stocked();
            typed(&mut desk, thread, "(ask )");
            desk.key(egui::Key::ArrowLeft, NONE);
            write(&mut desk, word);
            desk.sent();
            desk.key(ENTER, NONE);
            let picked = text_of(&mut desk, thread);
            assert_eq!(picked, format!("(ask {written} )"), "{word}");
            write(&mut desk, "now");
            let prompt = format!("(ask {written} now)");
            assert_eq!(text_of(&mut desk, thread), prompt);
            assert_eq!(text_of(&mut desk, other), "");
            let drafts = saved(&mut desk);
            assert!(drafts.to_string().contains(written), "{drafts}");
            desk.sent();
            desk.key(ENTER, NONE);
            let sent = command(&mut desk);
            assert_eq!(
                (&sent["threadId"], &sent["text"]),
                (&json!(thread), &json!(prompt))
            );
        }
    }
}

/// In the thread, the message reads as it did in the composer: the model by its words, the project
/// by the name of its folder.
#[test]
fn what_was_sent_reads_as_it_was_written() {
    for (thread, _) in TURNS {
        let mut desk = stocked();
        let text = "Ask model:codex/gpt about [plan-b](/work/plan-b) now";
        of(&mut desk, thread, |app| app.composer = text.into());
        desk.steps(2);
        assert!(desk.shows("plan-b") && desk.shows("Ask model:codex/gpt about "));
        assert!(!desk.shows("(/work/plan-b)"));
        of(&mut desk, thread, |app| app.composer.clear());
        desk.steps(1);
        assert!(!desk.shows("plan-b"));
        let item = json!({"id": "u", "threadId": thread, "type": "user_message", "ordinal": 1,
            "status": "completed", "startedAt": AT, "updatedAt": AT, "messageId": "m",
            "text": text});
        desk.update_of(thread, "turn-item.updated", item);
        assert!(desk.shows("plan-b"), "{:?}", desk.texts());
        assert!(desk.shows("model:codex/gpt"), "{:?}", desk.texts());
        assert!(!desk.shows("(/work/plan-b)"));
    }
}

/// The link of a folder whose name has brackets, as `[id]` in web projects, is one chip.
#[test]
fn a_folder_with_brackets_is_one_chip() {
    for (thread, _) in TURNS {
        let mut desk = stocked();
        desk.app().state.projects[2].workspace_root = "/work/app[id]_x".into();
        typed(&mut desk, thread, "@garden");
        desk.key(ENTER, NONE);
        let text = text_of(&mut desk, thread);
        let chips = crate::ui::cite::collapse(&text).tokens;
        assert_eq!(chips.len(), 1, "{text}");
        of(&mut desk, thread, |app| app.composer.clear());
        let item = json!({"id": "u", "threadId": thread, "type": "user_message", "ordinal": 1,
            "status": "completed", "startedAt": AT, "updatedAt": AT, "messageId": "m",
            "text": text});
        desk.update_of(thread, "turn-item.updated", item);
        assert!(desk.shows("app[id]_x"), "{:?}", desk.texts());
        assert!(!desk.shows("(/work"), "{:?}", desk.texts());
    }
}

/// After a restart the prompt is the one that was written.
#[test]
fn what_was_written_is_there_after_a_restart() {
    let mut desk = stocked();
    typed(&mut desk, "a", "@gpt");
    desk.key(ENTER, NONE);
    write(&mut desk, "@garden");
    desk.key(ENTER, NONE);
    let prompt = "model:codex/gpt [plan-b](/work/plan-b) ";
    assert_eq!(text_of(&mut desk, "a"), prompt);
    let mut desk = desk.restart();
    desk.select("a");
    assert_eq!(desk.app().composer, prompt);
}

/// `:` lists the skills that have a file, and writes one's instructions once the server read it.
#[test]
fn a_skills_instructions_take_the_place_of_its_name() {
    for (thread, other) in TURNS {
        let mut desk = stocked();
        let known = ["Review", "Remote"];
        for (word, shown) in [
            (":", &["Review"][..]),
            ("$re", &["Remote", "Review"]),
            ("a:re", &[]),
            (":)", &[]),
        ] {
            typed(&mut desk, thread, word);
            assert_eq!(listed(&desk, &known), shown, "{word}");
            let menu = desk.shows("No skills found.") || !shown.is_empty();
            assert_eq!(menu, !shown.is_empty(), "{word} opens no menu");
        }
        // The space that follows is not doubled.
        typed(&mut desk, thread, " it");
        for _ in 0.." it".len() {
            desk.key(egui::Key::ArrowLeft, NONE);
        }
        write(&mut desk, "/review");
        desk.key(ENTER, NONE);
        assert_eq!(text_of(&mut desk, thread), "$review it");
        let (key, input) = pick_review(&mut desk, thread);
        assert_eq!(
            input,
            json!({"cwd": "/fixture/demo", "relativePath": "/skills/review/SKILL.md"})
        );
        // Tab again, in the menu that is still open, asks nothing more.
        desk.key(TAB, NONE);
        let asked = desk.requests();
        assert!(
            asked
                .iter()
                .all(|(_, method, _)| *method != "projects.readFile"),
            "{asked:?}"
        );
        file_read(
            &mut desk,
            &key,
            "---\nname: review\n---\n\nReview it.\nAll.\n",
        );
        assert_eq!(text_of(&mut desk, thread), "Please Review it.\nAll.\n");
        assert_eq!(text_of(&mut desk, other), "");
        write(&mut desk, "Now");
        assert_eq!(text_of(&mut desk, thread), "Please Review it.\nAll.\nNow");
        desk.sent();
        desk.key(ENTER, NONE);
        assert_eq!(command(&mut desk)["text"], "Please Review it.\nAll.\nNow");
        // The same file's answer, sent twice, does nothing more.
        file_read(&mut desk, &key, "Again");
        assert_eq!(text_of(&mut desk, thread), "");
        assert_eq!(toasts(&mut desk, FAILED), 0);
    }
}

/// The instructions are words like others: a character that stands for a chip in the editor stays
/// itself, and the chips written before them stay theirs.
#[test]
fn instructions_never_pass_for_a_chip() {
    let mut desk = stocked();
    typed(&mut desk, "a", "@garden");
    desk.key(ENTER, NONE);
    write(&mut desk, " then");
    for _ in 0.." then".len() {
        desk.key(egui::Key::ArrowLeft, NONE);
    }
    write(&mut desk, ":rev");
    desk.sent();
    desk.key(TAB, NONE);
    let (key, _) = file_asked(&mut desk);
    // A link of the instructions is a chip too: the caret counts it as one.
    file_read(&mut desk, &key, "One \u{f0000} [two](/two) three");
    let written = "[plan-b](/work/plan-b) One \u{f0000} [two](/two) three\n";
    assert_eq!(text_of(&mut desk, "a"), format!("{written} then"));
    write(&mut desk, "x");
    assert_eq!(text_of(&mut desk, "a"), format!("{written}x then"));
}

/// A message is not sent without the instructions it waits for.
#[test]
fn a_message_waits_for_the_instructions() {
    for (thread, _) in TURNS {
        for held in [NONE, egui::Modifiers::COMMAND | egui::Modifiers::CTRL] {
            let mut desk = stocked();
            pick_review(&mut desk, thread);
            desk.key(ENTER, held);
            assert_eq!(desk.commands(), [] as [Value; 0]);
            assert_eq!(toasts(&mut desk, WAITS), 1);
            assert_eq!(text_of(&mut desk, thread), "Please :rev");
        }
        let mut desk = stocked();
        let (key, _) = pick_review(&mut desk, thread);
        file_read(&mut desk, &key, "Review it.");
        desk.key(ENTER, egui::Modifiers::COMMAND | egui::Modifiers::CTRL);
        assert_eq!(command(&mut desk)["text"], "Please Review it.");
        // Changed meanwhile, it waits for nothing, even before it is drawn again.
        pick_review(&mut desk, thread);
        let waits = of(&mut desk, thread, |app| {
            app.composer.push_str("iew it");
            app.waits_for_skill_text(false)
        });
        assert!(!waits);
        let (key, _) = pick_review(&mut desk, thread);
        write(&mut desk, "iew it");
        desk.key(ENTER, NONE);
        assert_eq!(command(&mut desk)["text"], "Please :review it");
        file_read(&mut desk, &key, "Review it.");
        assert_eq!(text_of(&mut desk, thread), "");
    }
}

/// Nor is the feedback on a plan, by its button either, nor the edit of a message that waits its
/// turn.
#[test]
fn feedback_and_an_edit_wait_for_the_instructions_too() {
    let ctrl = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
    type Case = (&'static str, fn() -> Desk);
    let cases: [Case; 2] = [
        ("message.dispatch", in_plan_mode),
        ("queued-run.edit", both_run),
    ];
    for (thread, _) in TURNS {
        for (kind, open) in cases {
            for by in ["Enter", "Ctrl+Enter", "the button"] {
                let mut desk = open();
                stock(&mut desk);
                shortcuts(&mut desk, &[("thread.editQueuedMessage", "e")]);
                desk.steps(2);
                press_in(&mut desk, thread);
                desk.key(egui::Key::E, egui::Modifiers::ALT);
                write(&mut desk, " :rev");
                let written = text_of(&mut desk, thread);
                desk.sent();
                desk.key(TAB, NONE);
                let (key, _) = file_asked(&mut desk);
                let send = |desk: &mut Desk| match by {
                    "Enter" => desk.key(ENTER, NONE),
                    "Ctrl+Enter" => desk.key(ENTER, ctrl),
                    _ if kind == "message.dispatch" => desk.click("Refine"),
                    _ => press_button(desk, thread),
                };
                send(&mut desk);
                let left = desk.commands();
                assert_eq!(left, [] as [Value; 0], "{kind} by {by} in {thread}");
                assert_eq!(toasts(&mut desk, WAITS), 1, "{kind} by {by} in {thread}");
                assert_eq!(text_of(&mut desk, thread), written);
                file_read(&mut desk, &key, "Review it.");
                send(&mut desk);
                let sent = command(&mut desk);
                assert_eq!(
                    (&sent["type"], &sent["threadId"]),
                    (&json!(kind), &json!(thread))
                );
                let whole = written.replace(":rev", "Review it.");
                assert_eq!(sent["text"], whole.trim(), "{kind} by {by} in {thread}");
            }
        }
    }
}

/// An answer that comes once the words or the caret moved, or another thread took the place,
/// writes nothing and says nothing.
#[test]
fn a_late_answer_changes_nothing() {
    let meanwhile = [
        "words",
        "other words",
        "caret",
        "folder",
        "thread",
        "server",
    ];
    for meanwhile in meanwhile {
        let mut desk = stocked();
        let (key, _) = pick_review(&mut desk, "a");
        let mut expected = "Please :rev";
        match meanwhile {
            "words" => {
                write(&mut desk, "ue");
                expected = "Please :revue";
            }
            // The caret is where it was, after other words.
            "other words" => {
                desk.app().composer = "Please do it".into();
                desk.steps(1);
                expected = "Please do it";
            }
            "caret" => desk.key(egui::Key::ArrowLeft, NONE),
            "folder" => desk.app().state.projects[0].workspace_root = "/elsewhere".into(),
            "thread" => {
                desk.select("b");
                typed(&mut desk, "b", "Please :rev");
            }
            _ => {
                desk.app().connect.server = "http://127.0.0.1:2".into();
            }
        }
        file_read(&mut desk, &key, "Review it.");
        assert_eq!(desk.app().composer, expected, "{meanwhile}");
        assert_eq!(toasts(&mut desk, FAILED), 0, "{meanwhile}");
    }
}

/// A file that cannot be read, or not whole, leaves the word and says so.
#[test]
fn a_skill_that_cannot_be_read_says_so() {
    for (thread, _) in TURNS {
        let answers = [Event::Data as fn(Route, Value) -> Event, |route, _| {
            Event::Failed(route, "No such file.".into())
        }];
        let files = [
            json!({"contents": "Review", "truncated": true}),
            json!({"contents": "", "truncated": false, "exists": false}),
            json!({"contents": "---\nname: review\n---\n", "truncated": false}),
            json!("malformed"),
            json!({"contents": "Refused", "truncated": false}),
        ];
        for (index, file) in files.into_iter().enumerate() {
            let mut desk = stocked();
            let (key, _) = pick_review(&mut desk, thread);
            let answer = answers[usize::from(index == 4)];
            desk.receive(answer(Route::Rpc(key), file));
            assert_eq!(text_of(&mut desk, thread), "Please :rev");
            assert_eq!(toasts(&mut desk, FAILED), 1, "{index}");
        }
        // Nor is one that never comes waited for: neither a slow server's nor a lost one's.
        let mut desk = stocked();
        let (key, _) = pick_review(&mut desk, thread);
        // A step is a quarter of a second.
        desk.steps(4 * 14);
        assert_eq!(toasts(&mut desk, FAILED), 0);
        desk.steps(4);
        assert_eq!(toasts(&mut desk, FAILED), 1);
        file_read(&mut desk, &key, "Review it.");
        assert_eq!(text_of(&mut desk, thread), "Please :rev");

        let mut desk = stocked();
        pick_review(&mut desk, thread);
        desk.receive(Event::Disconnected("gone".into()));
        assert_eq!(toasts(&mut desk, FAILED), 1);
        assert_eq!(text_of(&mut desk, thread), "Please :rev");
    }
}

/// Instructions that would make the message too long are refused, with the reason.
#[test]
fn instructions_that_are_too_long_are_refused() {
    let mut desk = stocked();
    let (key, _) = pick_review(&mut desk, "a");
    file_read(&mut desk, &key, &"a".repeat(119_993));
    assert_eq!(desk.app().composer.len(), 120_001, "the end is not counted");
    let (key, _) = pick_review(&mut desk, "a");
    file_read(&mut desk, &key, &"a".repeat(119_994));
    assert_eq!(desk.app().composer, "Please :rev");
    let refusal = "Prompt is 1 character over the 120,000-character limit. Shorten or split it before sending.";
    assert_eq!(toasts(&mut desk, refusal), 1);
}

/// The menu of `:` names what it lists as that of `$` does.
#[test]
fn a_skill_shows_where_it_comes_from() {
    for word in [":", "$"] {
        let mut desk = stocked();
        typed(&mut desk, "a", word);
        assert!(desk.shows("Personal Skill"), "{:?}", desk.texts());
        typed(&mut desk, "a", &format!("{word}zzz"));
        assert!(desk.shows("No skills found. Try / to browse provider commands."));
    }
}

/// The new server looks for a folder's skills when a composer asks: they are listed once found, and
/// each composer asks for its own folder, once.
#[test]
fn a_composer_asks_for_the_skills_of_its_folder() {
    let mut desk = two();
    stock(&mut desk);
    desk.app().state.projects[0].workspace_root = "/fixture/elsewhere".into();
    desk.steps(3);
    let asked: Vec<_> = desk
        .requests()
        .into_iter()
        .filter(|(_, method, _)| *method == "server.refreshProviders")
        .collect();
    assert_eq!(asked.len(), 1, "both threads are in one folder: {asked:?}");
    let (key, _, folder) = &asked[0];
    assert_eq!(folder["instanceId"], "codex");
    let cwd = "/fixture/elsewhere";
    assert_eq!(folder["cwd"], cwd);
    typed(&mut desk, "a", "$zzz");
    assert!(desk.shows("Searching workspace skills..."));
    desk.sent();

    let mut providers = desk.app().state.config["providers"].clone();
    providers[0]["workspaceSnapshots"] = json!([{"cwd": cwd, "checkedAt": "2026-01-01T00:00:00Z",
        "slashCommands": [], "skills": [{"name": "deploy", "path": "/w/deploy", "enabled": true}]}]);
    desk.app().state.config["providers"] = providers.clone();
    let answer = Ok(json!({"providers": providers}));
    desk.app().workspace_catalog_answered(key, &answer);
    desk.steps(2);
    let skills = desk.app().provider_list(false, "skills");
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0]["name"], "deploy");
    assert!(desk.shows("No skills found. Try / to browse provider commands."));
    assert!(desk.requests().is_empty(), "nothing more to ask");
}
