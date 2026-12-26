//! Every settings page is whole and usable from the narrowest window that the client takes: no
//! text and no control outside the page, none over another, and each control answers the pointer
//! and the keyboard, has a name, and comes into view with the keyboard. A page added to `PAGES` is
//! checked like the others.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{
    Event, Id, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Shape, TouchPhase, Vec2,
    ViewportId,
};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use super::*;
use crate::protocol::Action;
use crate::ui::providers::testing::Client;
use crate::ui::settings_search::GENERAL_PAGE;
use crate::ui::{access_settings, diagnostics_settings};

/// The narrowest window (`with_min_inner_size` in `main.rs`) at the largest interface size, which
/// zooms the client, then at the usual size; the usual windows, and some between.
const WIDTHS: [f32; 14] = [
    576.0, 640.0, USUAL, 752.0, 800.0, 848.0, 896.0, 936.0, 1000.0, 1060.0, 1120.0, 1180.0, 1440.0,
    3840.0,
];
const NARROWEST: f32 = WIDTHS[0];
/// The narrowest window at the usual interface size.
const USUAL: f32 = 720.0;
/// Narrower than any the client promises to fit in: the page scrolls sideways there.
const TOO_NARROW: f32 = 480.0;
/// High enough that no page scrolls.
const WHOLE: f32 = 12_000.0;
/// In what is longer than its line and is not the client's own words: what the user wrote, and
/// what the server says of its programs. From the usual window up, it alone may end on an ellipsis.
const LONG: [&str; 4] = ["overlong", "ENOENT", "/nix/store/", "4bf92f3577b34da6a3"];

const CLAUDE: &str = "Claude for the work, with an overlong name of its own";

/// The hint of a field, which ends on an ellipsis in a wide window too.
const SHORTENED: [&str; 1] = ["Stored secret, enter a new value to replace"];

/// What else a page shows, once the user did something there.
type Change = fn(&mut Client);
const STATES: [(&str, usize, Change); 14] = [
    ("storage-waiting", STORAGE_PAGE, |client| {
        // The longest buttons of all.
        for (row, action) in [
            ("worktreeAfterDays", RowAction::Toggle(true)),
            (
                "worktreeKeepWhen",
                RowAction::Select("tracked-changes".into()),
            ),
            ("usage-history-retention", RowAction::Number(30)),
        ] {
            client.harness.state_mut().apply_server_row(row, &action);
        }
    }),
    ("source-control-git", SOURCE_CONTROL_PAGE, |client| {
        let app = client.harness.state_mut();
        app.source_control_expanded.insert("git".into());
    }),
    ("source-control-failed", SOURCE_CONTROL_PAGE, |client| {
        let why = "The server could not run Git: the folder of the workspace is on a disk that is \
                   not there any more, and nothing else answered in time.";
        client.harness.state_mut().discovery.result = Some(Err(why.into()));
    }),
    ("keybindings-search", KEYBINDINGS_PAGE, |client| {
        client.harness.state_mut().keybinding_search = Some("terminal".into());
    }),
    ("keybindings-none", KEYBINDINGS_PAGE, |client| {
        client.harness.state_mut().keybinding_search = Some("nothing like it".into());
    }),
    ("keybindings-new", KEYBINDINGS_PAGE, |client| {
        let edit = crate::ui::keybindings::KeybindingEdit::new_binding();
        client.harness.state_mut().new_keybinding = Some(edit);
    }),
    ("keybindings-edit", KEYBINDINGS_PAGE, |client| {
        // Another shortcut for the first one, which then waits for "Save". The list is where the last
        // window left it: all of it shows for a moment.
        resize(client, USUAL, WHOLE);
        client.click("backspace");
        client.press(Modifiers::CTRL | Modifiers::SHIFT, Key::J);
        assert!(client.harness.state().keybinding_edit.is_some());
        client.assert_shows("Save");
    }),
    ("providers-claude", PROVIDERS_PAGE, |client| {
        client.harness.state_mut().providers_selected = Some("claude_work".into());
    }),
    ("providers-new-model", PROVIDERS_PAGE, |client| {
        let error = Some("Enter a model slug.".to_owned());
        client.harness.state_mut().custom_model_input = Some(("codex".into(), "".into(), error));
    }),
    ("providers-custom-model", PROVIDERS_PAGE, |client| {
        edit_model(
            client,
            "claude_work",
            "claudeAgent",
            &["effort", "fastMode"],
        );
    }),
    ("providers-other-option", PROVIDERS_PAGE, |client| {
        // Neither the agent nor its options are known: each has the field of its id.
        edit_model(client, "claude_work", "claudeAgent", &["temperature"]);
    }),
    ("providers-grok", PROVIDERS_PAGE, |client| {
        client.harness.state_mut().providers_selected = Some("cursor".into());
    }),
    ("project-choose", PROJECT_PAGE, |client| {
        client.harness.state_mut().settings_scope.project = None;
    }),
    ("project-archived", PROJECT_PAGE, |client| {
        client.harness.state_mut().settings_scope.project = Some("attic".into());
    }),
];

/// Opens the editor of the instance's own model, with these options.
fn edit_model(client: &mut Client, instance: &str, driver: &str, options: &[&str]) {
    let options = options.iter().map(|id| {
        let choice = |id: &str| json!({"id": id, "label": "Medium", "isDefault": id == "medium"});
        json!({"id": id, "label": "Reasoning", "type": "select",
            "options": [choice("low"), choice("medium")]})
    });
    let model = json!({"slug": "claude-sonnet-experimental-2026", "name": "Sonnet",
        "capabilities": {"optionDescriptors": options.collect::<Vec<_>>()}});
    let app = client.harness.state_mut();
    app.providers_selected = Some(instance.into());
    let editor = crate::ui::custom_model_editor::CustomModelEditor::new(instance, driver, &model);
    app.custom_model_editor = Some(editor);
}

fn settings() -> Value {
    json!({
        "enableProviderUpdateChecks": false,
        "defaultModelSelection": {"instanceId": "codex", "model": "gpt-6",
            "options": [{"id": "reasoningEffort", "value": "high"}]},
        "fallbackModelSelection": {"instanceId": "codex",
            "model": "gpt-6-mini-with-a-long-name-2026-12-01"},
        "defaultAutoPull": true,
        "pullRequestMergeMethod": "squash",
        "sourceControlWriterModelSelection": {"instanceId": "codex",
            "model": "gpt-6-mini-with-a-long-name-2026-12-01"},
        "textGenerationModelSelection": {"instanceId": "codex", "model": "gpt-6"},
        "backgroundActivity": {"schemaVersion": 1, "profile": "custom", "baseProfile": "balanced",
            "overrides": {"automaticGitFetchInterval": 45_000}},
        "addProjectBaseDirectory": "~/work",
        "sidebarAutoSettleAfterDays": 14,
        "sidebarAutoSettleKeepPullRequests": true,
        "autoResumeLimitedThreads": true,
        "snoozeLimitedThreads": false,
        "keepAwakeWhileAgentsWork": false,
        "fastWorktreeCheckout": true,
        "promptSuggestionsEnabled": false,
        "threadTitleInstructions": "Lead with the subject.",
        "removeAgentCreditsOnMerge": true,
        "branchNamingMode": "semantic",
        "branchNamePrefix": "t3",
        "branchNameInstructions": "",
        "backgroundCompactionEnabled": true,
        "idleCompaction": "beforeCacheExpires",
        "worktreesDirectory": "~/worktrees",
        "usageHistoryRetentionDays": 400,
        "storageCleanup": storage_rules(),
        "textGenerators": text_generators(),
        "providerInstances": provider_instances(),
        "mcpServers": tools(),
        "mcpGatewayEnabled": true,
        "disabledAgentMcpServers": [],
        "codexMcpToolApprovals": [],
        "projectSettingsOverrides": {"p": project_settings()},
        "threadGroupsEnabled": true,
        "workflowsEnabled": true,
        "workflowSkippedRunsKept": 5_000,
        "hiddenThreadTags": ["later"],
        "snoozePresets": snooze_presets(),
    })
}

/// One option of each kind, and one that this version does not know.
fn snooze_presets() -> Value {
    json!([
        {"kind": "after", "minutes": 90},
        {"kind": "at", "day": "tomorrow", "time": "18:30"},
        {"kind": "moon"},
    ])
}

fn storage_rules() -> Value {
    json!({
        "worktreeAfterDays": 1200, "worktreeOnMerge": true, "worktreeOnDelete": false,
        "worktreeUnchanged": false, "worktreeKeepWhen": "any-local-files",
        "worktreeSettledAfterDays": null, "browserArtifactsAfterDays": 30, "logsAfterDays": null,
    })
}

fn project_settings() -> Value {
    json!({"defaultThreadEnvMode": "worktree", "defaultProjectScripts": [
        {"id": "dev", "name": "Start the development server", "icon": "play",
            "command": "pnpm run dev --host 0.0.0.0 --port 5173 --mode overlong-fixture-of-a-command",
            "runOnWorktreeCreate": true, "previewUrl": "http://localhost:5173"},
        {"id": "test", "name": "Test", "icon": "test", "command": "pnpm test"},
    ]})
}

fn text_generators() -> Value {
    json!({
        "openai": {"kind": "openaiCompatible", "enabled": true, "apiKey": "",
            "baseUrl": "https://api.openai.com/v1"},
        "attic": {"kind": "openaiCompatible", "enabled": false, "apiKey": "",
            "label": "The machine in the attic",
            "baseUrl": "http://attic.home.example:1234/openai/compatible/v1"},
    })
}

fn provider_instances() -> Value {
    json!({
        "claude_work": {"driver": "claudeAgent", "enabled": true, "displayName": CLAUDE,
            "accentColor": "#22c55e", "environment": [
                {"name": "ANTHROPIC_BASE_URL", "value": "https://proxy.example/v1",
                    "sensitive": false},
                {"name": "ANTHROPIC_AUTH_TOKEN", "value": "", "sensitive": true,
                    "valueRedacted": true}],
            "config": {"customModels": ["claude-sonnet-experimental-2026"]}},
        "cursor": {"driver": "cursor", "enabled": true, "environment": [
            {"name": "CURSOR_API_KEY", "value": "", "sensitive": true, "valueRedacted": true}]},
    })
}

fn tools() -> Value {
    json!({
        "docs": {"enabled": true, "transport": {"type": "http",
            "url": "https://docs.example.com/overlong/mcp", "headers": []}},
        "files": {"enabled": true, "transport": {"type": "stdio", "command": "npx",
            "args": ["-y", "@example/files", "/srv/shared/overlong/folder/of/notes/and/more/of/it"],
            "env": []}},
    })
}

fn providers() -> Value {
    let effort = json!({"optionDescriptors": [
        {"id": "reasoningEffort", "type": "select", "label": "Reasoning", "options": [
            {"id": "high", "label": "High"}, {"id": "low", "label": "Low"}]},
        {"id": "fastMode", "type": "boolean", "label": "Fast mode"}]});
    let model =
        |slug: &str, name: &str| json!({"slug": slug, "name": name, "capabilities": effort});
    let signed_in = json!({"status": "authenticated", "label": "Max 20x",
        "email": "firstname.lastname@research.example.org"});
    json!([
        {"instanceId": "codex", "driver": "codex", "enabled": true, "installed": true,
            "status": "ready", "version": "0.152.0", "auth": signed_in,
            "checkedAt": "2026-12-01T10:00:00.000Z",
            "setup": {"canAuthenticate": true, "canInstall": false},
            "usageLimits": {"needsUsageAccess": true},
            "models": [model("gpt-6", "GPT-6"), model("gpt-6-mini", "GPT-6 Mini"),
                model("gpt-6-mini-with-a-long-name-2026-12-01", "GPT-6 Mini with a long name")]},
        {"instanceId": "claude_work", "driver": "claudeAgent", "displayName": CLAUDE,
            "enabled": true, "installed": true, "status": "ready", "version": "2.1.170",
            "auth": signed_in, "models": [model("claude-opus-5-6", "Claude Opus 5.6")]},
        {"instanceId": "cursor", "driver": "cursor", "enabled": true, "installed": true,
            "status": "ready", "auth": {"status": "unknown"},
            "setup": {"canAuthenticate": false, "canInstall": false},
            "usageLimits": {"needsUsageAccess": true},
            "models": [{"slug": "grok-build", "name": "Grok Build Fast"}]},
    ])
}

fn keybindings() -> Value {
    let bound = |command: &str, key: &str| {
        json!({"command": command, "shortcut": {"key": key, "modKey": true, "altKey": true,
            "shiftKey": true}})
    };
    json!([
        {"command": "sidebar.toggle", "shortcut": {"key": "b", "modKey": true}},
        {"command": "terminal.toggle", "shortcut": {"key": "b", "modKey": true}},
        bound("thread.copyReference", "arrowdown"),
        bound("terminal.splitVertical", "arrowdown"),
        bound("composer.sendAndNewThread", "backspace"),
        bound("script.start-the-development-server.run", "enter"),
    ])
}

const AT: &str = "2026-12-01T10:00:00.000Z";

fn peer_links() -> Value {
    let machine = |id: &str, label: &str, fields: [Value; 3]| {
        let [access, status, error] = fields;
        json!({"environmentId": id, "label": label, "access": access, "status": status,
            "urls": [format!("https://{id}.overlong.research.example.org:3773")], "linkedAt": AT,
            "expiresAt": "2099-01-01T09:00:00.000Z", "lastReachedAt": AT, "lastError": error})
    };
    let refused = "The machine did not answer: its name leads to no address.";
    json!({"links": [
        machine("studio", "Studio", [json!("full-access"), json!("reachable"), json!(null)]),
        machine("vps", "The rented machine with an overlong name, far away",
            [json!("read-only"), json!("unreachable"), json!(refused)]),
    ]})
}

/// What the server says of itself to those who ask, by the start of the key of the question.
fn answers() -> [(&'static str, Value); 16] {
    let authenticated = json!({"status": "authenticated",
        "account": {"_tag": "Some", "value": "firstname.lastname@research.example.org"}});
    let tool = |kind: &str, label: &str, more: Value| {
        let mut tool = json!({"kind": kind, "label": label, "status": "available",
            "executable": "tool", "version": {"_tag": "Some", "value": "2.51.0"},
            "installHint": "Install it with the package manager of the server's system."});
        for (key, value) in more.as_object().expect("fields") {
            tool[key] = value.clone();
        }
        tool
    };
    let memory = json!({"version": 1, "enabled": true, "auto": true, "memories": [
        {"id": "a", "text": "Works at night, and likes answers that say first what to do and then \
            why; no lists unless there is something to compare.", "createdAt": AT,
            "updatedAt": AT}]});
    let task = |id: &str, title: &str, schedule: Value, more: Value| {
        let mut task = json!({"id": id, "title": title, "projectId": "p", "enabled": true,
            "prompt": "Read the notes of the day and write what changed since the last ones.",
            "schedule": schedule, "nextRunAt": "2099-01-01T09:00:00.000Z",
            "lastRunStatus": "never"});
        for (key, value) in more.as_object().expect("fields") {
            task[key] = value.clone();
        }
        task
    };
    let thread = |id: &str, title: &str| {
        json!({"id": id, "projectId": "p", "title": title, "createdAt": AT, "updatedAt": AT,
            "archivedAt": AT})
    };
    [
        (
            "source-control-discovery",
            json!({
            "versionControlSystems": [
                tool("git", "Git", json!({"implemented": true})),
                tool("jj", "Jujutsu", json!({"implemented": false, "status": "missing"}))],
            "sourceControlProviders": [
                tool("github", "GitHub", json!({"auth": authenticated})),
                tool("gitlab", "GitLab", json!({"auth": {"status": "unauthenticated"}})),
                tool("forgejo", "Forgejo", json!({"status": "missing",
                    "auth": {"status": "unknown"}}))]}),
        ),
        (
            "scheduled-tasks",
            json!({"tasks": [
            task("a", "Morning notes", json!({"type": "fixed_time", "timeOfDay": "09:00",
                "weekdays": [1, 2, 3, 4, 5]}), json!({})),
            task("b", "Watch the nightly build of every branch that somebody still works on",
                json!({"type": "interval", "everyMs": 900_000}),
                json!({"lastRunStatus": "failed", "lastRunError": "The agent stopped before the \
                    end: its session was closed by the server."})),
            task("c", "Read each new issue", json!({"type": "webhook"}),
                json!({"lastRunStatus": "failed", "lastRunError": "overlong ".repeat(60)})),
            ]}),
        ),
        (
            "storage-cleanup-report",
            json!({"finishedAt": AT, "bytesFreed": 734_003_200,
            "counts": {"removed": 2, "kept": 1, "failed": 1}, "entries": [
                {"kind": "worktree", "path": "/srv/worktrees/thread-of-the-notes",
                    "threadTitle": "Review the notes", "outcome": "removed", "bytes": 734_003_200,
                    "reason": "Its thread was inactive for 30 days."},
                {"kind": "logs", "outcome": "kept", "reason": "Still in use."}],
            "omittedCount": 3}),
        ),
        (
            "archived",
            json!({"projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [thread("x", "Notes"), thread("y", "Move the settings of every page to one \
                width, then look at each of them in a small window again")]}),
        ),
        (
            "chat-file:read:memory:",
            json!({"contents": memory.to_string()}),
        ),
        (
            "chat-file:read:instructions:",
            json!({"contents": json!({"version": 1, "about": "Nurse", "style": "Short"}).to_string()}),
        ),
        (
            "tools:check:",
            json!({"servers": [
            {"name": "docs", "summary": "", "signIn": "signed-out", "unavailable": null},
            {"name": "files", "summary": "", "signIn": "no-sign-in",
                "unavailable": "runs-locally"}]}),
        ),
        (
            "tools:found:",
            json!({"servers": [{"name": "Weather Station", "dropped": [], "transport":
            {"type": "stdio", "command": "uvx", "args": ["weather"], "env": []},
            "sources": [{"agent": "Claude", "driver": "claudeAgent", "file": "~/.claude.json",
                "project": null, "disabled": false}]}]}),
        ),
        ("access:live", access_settings::tests::snapshot()),
        ("peer-links:", peer_links()),
        (
            "diagnostics:processes",
            diagnostics_settings::tests::processes(),
        ),
        (
            "diagnostics:history",
            diagnostics_settings::tests::history(),
        ),
        ("diagnostics:traces", diagnostics_settings::tests::traces()),
        (
            "folders:list:",
            json!({"folders": [
            {"path": "/fixture/overlong/api", "name": "api", "state": "git"},
            {"path": "/fixture/an/overlong/path/of/folders/that/say/where/the/library/is",
                "name": "a-library-with-an-overlong-name-of-its-own", "state": "missing"},
            {"path": "/fixture/overlong/demo/notes", "name": "notes", "state": "plain"},
            {"path": "/fixture/overlong/demo/docs", "name": "docs", "state": "git",
                "discovered": true}]}),
        ),
        (
            "folders:scan:",
            json!({"workspaceRoot": "/fixture/overlong/demo", "isGitRepository": true,
            "codeWorkspaceFile": "/fixture/overlong/demo/demo.code-workspace", "folders": [
                {"path": "/fixture/overlong/web", "name": "web", "source": "code-workspace",
                    "isGitRepository": true}]}),
        ),
        (
            "worktree-layout:",
            json!({"commands": [
            {"kind": "create", "approved": false,
                "command": "./scripts/new-worktree.sh --from overlong \\\n  --with everything"},
            {"kind": "remove", "approved": true, "command": "./scripts/remove-worktree.sh"}]}),
        ),
    ]
}

/// A client whose server has something to show on every page.
fn client() -> Client {
    let mut client = Client::new(settings(), providers(), "codex");
    // A tip does not wait for the pointer to rest.
    client.harness.ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let app = client.harness.state_mut();
    // The longest of its choices, not the first one: the row has its reset too.
    app.client_settings["toolCallVisibility"] = json!("hideSuccessful");
    let config = &mut app.state.config;
    config["environment"] = json!({"environmentId": "e", "label": "Workshop of the second floor",
        "capabilities": {"threadAutoSettlementScope": true, "fastWorktreeCheckout": true,
            "settledWorktreeCleanup": true, "storageCleanupRun": true, "worktreesDirectory": true,
            "agentMcpServerUpdates": true, "projectOrganization": true, "threadGroups": true,
            "peerLinks": true, "voiceTranscription": true, "cloudVoiceTranscription": true}});
    config["keybindings"] = keybindings();
    config["scratchWorkspaceRoot"] = json!("/fixture/space/scratch");
    let chats = crate::model::Project {
        id: "chats".into(),
        title: "Chats".into(),
        workspace_root: "/fixture/space/chats".into(),
        ..Default::default()
    };
    app.state.projects.push(chats);
    crate::ui::voice::testing::Server::attach(app);
    app.state.projects[0].title =
        "A project with an overlong name for a sentence of one line".into();
    app.state.projects[0].workspace_root = "/fixture/overlong/demo".into();
    app.state.projects[0].pinned_at = Some(AT.into());
    for (id, title, root, archived) in [
        (
            "notes",
            "Notes",
            "/fixture/an/overlong/path/of/folders/that/say/where/the/notes/are",
            false,
        ),
        (
            "attic",
            "An archived project with an overlong name, kept for its threads",
            "/fixture/overlong/attic",
            true,
        ),
    ] {
        app.state.projects.push(crate::model::Project {
            id: id.into(),
            title: title.into(),
            workspace_root: root.into(),
            archived_at: archived.then(|| AT.into()),
            ..Default::default()
        });
    }
    let permissions = [
        access_settings::tests::ALL,
        diagnostics_settings::tests::ALL,
    ]
    .concat();
    let session = json!({"authenticated": true, "permissions": permissions});
    client.answer("auth-session", Ok(session));
    client
}

fn open(client: &mut Client, page: usize, project: bool) {
    let app = client.harness.state_mut();
    app.settings_edits.clear();
    // What the last state left.
    app.settings_page = None;
    app.keybinding_search = None;
    app.new_keybinding = None;
    app.keybinding_edit = None;
    app.custom_model_input = None;
    app.custom_model_editor = None;
    app.providers_selected = None;
    app.source_control_expanded.clear();
    client.harness.event(Event::PointerGone);
    client.harness.run_steps(1);
    let app = client.harness.state_mut();
    app.settings_scope.project = (project || page == PROJECT_PAGE).then(|| "p".into());
    app.settings_scope.machine = project;
    app.open_settings_page(page);
    client.harness.run_steps(2);
    answer(client);
    if page == VOICE_PAGE {
        wait_for_voices(client);
    }
    // The width at which the pages are first measured is not the last one's.
    client.harness.run_steps(2);
}

/// The Voice page asks over HTTP, away from the interface's thread.
fn wait_for_voices(client: &mut Client) {
    let late = Instant::now() + Duration::from_secs(20);
    loop {
        let voice = &client.harness.state().voice;
        if voice.status.is_some() && voice.models.is_some() && voice.keys.is_some() {
            return;
        }
        assert!(Instant::now() < late, "{:?}", voice.trouble);
        std::thread::sleep(Duration::from_millis(5));
        client.harness.run_steps(1);
    }
}

/// Answers what the page asked.
fn answer(client: &mut Client) {
    for action in client.sent() {
        let (Action::Request { key, .. } | Action::Stream { key, .. }) = action else {
            continue;
        };
        for (start, value) in answers() {
            if key.starts_with(start) {
                client.answer(&key, Ok(value));
            }
        }
    }
}

fn resize(client: &mut Client, width: f32, height: f32) {
    client.harness.set_size(Vec2::new(width, height));
    // The second frame places what the first has measured.
    client.harness.run_steps(2);
}

/// A page as a user may find it.
struct View {
    name: String,
    page: usize,
    project: bool,
    change: Option<Change>,
}

/// Each page in each scope, then the states of `STATES`.
fn views() -> Vec<View> {
    let mut views = Vec::new();
    for (page, (title, _)) in PAGES.iter().enumerate() {
        for project in [false, true] {
            let scope = if project { "-project" } else { "" };
            views.push(View {
                name: title.to_lowercase().replace(' ', "-") + scope,
                page,
                project,
                change: None,
            });
        }
    }
    let states = STATES.iter().map(|(name, page, change)| View {
        name: (*name).to_owned(),
        page: *page,
        project: false,
        change: Some(*change),
    });
    views.extend(states);
    views
}

fn show(client: &mut Client, view: &View) {
    open(client, view.page, view.project);
    if let Some(change) = view.change {
        change(client);
        client.harness.run_steps(3);
    }
}

fn each_view(client: &mut Client, mut look: impl FnMut(&mut Client, &str)) {
    for view in views() {
        show(client, &view);
        look(client, &view.name);
    }
}

fn focused(client: &Client) -> Option<Id> {
    client.harness.ctx.memory(|memory| memory.focused())
}

/// What answers the pointer in the whole window, and how much of each shows.
fn controls(client: &Client) -> Vec<(Id, Rect, Rect)> {
    client.harness.ctx.viewport(|viewport| {
        let widgets = viewport.prev_pass.widgets.layers();
        let widgets = widgets.flat_map(|(_, widgets)| widgets);
        let used =
            widgets.filter(|widget| widget.sense.senses_click() || widget.sense.senses_drag());
        let used = used.map(|widget| (widget.id, widget.rect, widget.interact_rect));
        used.collect()
    })
}

/// One line of a text.
struct Text {
    words: String,
    /// Where it has ink, and how much of it shows in what clips it.
    ink: Rect,
    clip: Rect,
    /// What shows of each of its letters.
    letters: Vec<Rect>,
    /// The whole text, when this ends on an ellipsis.
    cut: Option<String>,
}

impl Text {
    fn shown(&self) -> Rect {
        self.ink.intersect(self.clip)
    }
}

/// What a frame drew on the page.
struct Drawn {
    page: Rect,
    texts: Vec<Text>,
    /// The words that go from one line to the next.
    broken: Vec<String>,
    /// Boxes with an edge or a fill, cards to switches, and where they may be drawn.
    boxes: Vec<(Rect, Rect)>,
    /// The part that shows of each icon.
    icons: Vec<Rect>,
    controls: Vec<(Id, Rect, Rect)>,
}

impl Drawn {
    fn of(client: &Client) -> Self {
        let window = client.harness.ctx.content_rect();
        let page = Rect::from_min_max(Pos2::new(theme::SIDEBAR_WIDTH, 0.0), window.max);
        let mut drawn = Self {
            page,
            texts: Vec::new(),
            broken: Vec::new(),
            boxes: Vec::new(),
            icons: Vec::new(),
            controls: Vec::new(),
        };
        for clipped in &client.harness.output().shapes {
            drawn.add(&clipped.shape, clipped.clip_rect);
        }
        let mut used = controls(client);
        used.retain(|(_, rect, shown)| drawn.holds(*rect, *shown));
        drawn.controls = used;
        drawn
    }

    /// Whether something at `rect`, shown in `clip`, is the page's rather than the sidebar's.
    fn holds(&self, rect: Rect, clip: Rect) -> bool {
        let cut_by_page = clip.left() > self.page.left() - 8.0;
        rect.is_finite() && (cut_by_page || rect.center().x > self.page.left())
    }

    fn add(&mut self, shape: &Shape, clip: Rect) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| self.add(shape, clip)),
            Shape::Text(text) => {
                let whole = text.galley.text();
                if self.holds(text.visual_bounding_rect(), clip) {
                    for lines in text.galley.rows.windows(2) {
                        let (line, next) = (lines[0].text(), lines[1].text());
                        let inside = line.ends_with(char::is_alphanumeric)
                            && next.starts_with(char::is_alphanumeric);
                        if inside {
                            self.broken.push(format!("{line}|{next}"));
                        }
                    }
                }
                for row in &text.galley.rows {
                    let at = text.pos + row.pos.to_vec2();
                    let ink = row.visuals.mesh_bounds.translate(at.to_vec2());
                    let words = row.text();
                    if !words.trim().is_empty() && self.holds(ink, clip) {
                        let letters = row.glyphs.iter().filter(|glyph| !glyph.chr.is_whitespace());
                        let letters = letters.map(|glyph| {
                            let across = glyph.logical_rect().x_range();
                            let letter =
                                Rect::from_x_y_ranges(across, row.visuals.mesh_bounds.y_range());
                            letter.translate(at.to_vec2()).intersect(clip)
                        });
                        self.texts.push(Text {
                            words,
                            ink,
                            clip,
                            letters: letters.collect(),
                            cut: text.galley.elided.then(|| whole.to_owned()),
                        });
                    }
                }
            }
            Shape::Rect(shape) => {
                let rect = shape.rect;
                let painted = shape.fill.a() > 0 || shape.stroke.color.a() > 0;
                // Hairlines, underlines and the page's own background are no boxes.
                let thin = rect.width() < 3.0 || rect.height() < 3.0;
                let whole = rect.contains_rect(self.page.shrink(4.0));
                if painted && !thin && !whole && self.holds(rect, clip) {
                    self.boxes.push((rect, rect.intersect(clip)));
                    if shape.brush.is_some() {
                        self.icons.push(rect.intersect(clip));
                    }
                }
            }
            _ => {}
        }
    }

    /// What is wrong with the page: cut, outside it, or over something else.
    fn faults(&self) -> Vec<String> {
        let mut faults = Vec::new();
        // The page keeps its margin, but for a button's own padding.
        let inside = self.page.shrink2(Vec2::new(12.0, 0.0));
        let out = |rect: Rect, shown: Rect| {
            rect.left() < inside.left()
                || rect.right() > inside.right()
                || shown.left() > rect.left() + 1.0
                || shown.right() < rect.right() - 1.0
        };
        for text in &self.texts {
            let words = &text.words;
            // A field shows a part of what it holds.
            let in_field = |(_, field, _): &(Id, Rect, Rect)| within(text.clip, *field);
            let ink = if self.controls.iter().any(in_field) {
                text.shown()
            } else {
                text.ink
            };
            if out(ink, text.shown()) {
                faults.push(format!("{words:?} is outside: {:?}", text.ink));
            }
            let long = |whole: &str| {
                LONG.iter().any(|part| whole.contains(part)) || SHORTENED.contains(&whole)
            };
            if self.page.right() >= USUAL && text.cut.as_deref().is_some_and(|whole| !long(whole)) {
                faults.push(format!("{words:?} ends on an ellipsis"));
            }
        }
        for words in &self.broken {
            faults.push(format!("a word is broken: {words:?}"));
        }
        for (rect, shown) in &self.boxes {
            if out(*rect, *shown) {
                faults.push(format!("a box is outside: {rect:?}"));
            }
        }
        for (_, rect, shown) in &self.controls {
            if out(*rect, *shown) {
                faults.push(format!("a control is outside: {rect:?}"));
            }
        }
        for (index, text) in self.texts.iter().enumerate() {
            for other in &self.texts[index + 1..] {
                // A hidden address is drawn as a smear of itself.
                let smear = text.words == other.words && text.ink.min.distance(other.ink.min) < 8.0;
                if over(text.shown(), other.shown()) && !smear {
                    faults.push(format!("{:?} is over {:?}", text.words, other.words));
                }
            }
            // Among the letters of a line, an icon has its own place.
            for icon in &self.icons {
                if text.letters.iter().any(|letter| over(*letter, *icon)) {
                    faults.push(format!("{:?} is over an icon at {icon:?}", text.words));
                }
            }
            // The mark behind some words of a line is no box that they cross: its edges are between
            // the letters.
            let behind = |shape: &Rect| {
                let mut letters = text.letters.iter();
                shape.height() < text.ink.height() + 10.0
                    && letters.all(|letter| !over(*letter, *shape) || within(*letter, *shape))
            };
            let boxes = self.boxes.iter().map(|(_, shown)| *shown);
            let boxes = boxes.filter(|shape| !behind(shape));
            for shape in boxes.chain(self.controls.iter().map(|(_, _, shown)| *shown)) {
                // A chip stands in a paragraph.
                if over(text.shown(), shape)
                    && !within(text.shown(), shape)
                    && !within(shape, text.shown())
                {
                    let words = &text.words;
                    faults.push(format!("{words:?} {:?} crosses {shape:?}", text.shown()));
                }
            }
        }
        for (index, (_, shape)) in self.boxes.iter().enumerate() {
            for (_, other) in &self.boxes[index + 1..] {
                if over(*shape, *other) && !within(*shape, *other) && !within(*other, *shape) {
                    faults.push(format!("a box {shape:?} is over another {other:?}"));
                }
            }
        }
        for (index, (_, _, control)) in self.controls.iter().enumerate() {
            for (_, _, other) in &self.controls[index + 1..] {
                if over(*control, *other) && !within(*control, *other) && !within(*other, *control)
                {
                    faults.push(format!("a control {control:?} is over another {other:?}"));
                }
            }
        }
        faults
    }
}

/// A control of the pointer's alone, on the edge of the window.
fn is_scroll_bar(rect: Rect) -> bool {
    rect.size().min_elem() <= 8.0
}

fn over(a: Rect, b: Rect) -> bool {
    let common = a.intersect(b);
    common.width() > 1.0 && common.height() > 1.0
}

/// Within 3 px: a hidden address is smeared that much out of its button.
fn within(inner: Rect, outer: Rect) -> bool {
    outer.expand(3.0).contains_rect(inner)
}

/// What ends on an ellipsis and is whole nowhere: the pointer that rests on it reads it in a tip,
/// or a button under it shows the rest.
fn untold(client: &mut Client, drawn: &Drawn) -> Vec<String> {
    let whole = |client: &Client, wanted: &str| {
        let shapes = client.harness.output().shapes.iter();
        let told = shapes.filter(|clipped| match &clipped.shape {
            // A trace is written without its middle, and its tip has it all.
            Shape::Text(text) if !text.galley.elided => {
                let start = wanted.split("...").next().unwrap_or(wanted);
                text.galley.text().contains(start)
            }
            _ => false,
        });
        told.count()
    };
    let cut = drawn.texts.iter().filter_map(|text| {
        let more = |other: &Text| {
            let below = other.ink.top() - text.ink.bottom();
            other.words.starts_with("Show full ") && (0.0..60.0).contains(&below)
        };
        // One scrolled out of a part of the page cannot be pointed at.
        let wanted = text.cut.as_ref().filter(|_| text.shown().is_positive())?;
        (!drawn.texts.iter().any(more)).then(|| (text, wanted, whole(client, wanted)))
    });
    let cut: Vec<_> = cut.collect();
    let mut faults = Vec::new();
    for (text, wanted, before) in &cut {
        client
            .harness
            .event(Event::PointerMoved(text.shown().center()));
        // A tip shows in the frame after the one that measures it, once the last one is gone.
        let told = (0..5).any(|_| {
            client.harness.run_steps(1);
            whole(client, wanted) > *before
        });
        if !told {
            faults.push(format!("{:?} is told whole nowhere", text.words));
        }
    }
    if !cut.is_empty() {
        client.harness.event(Event::PointerGone);
        client.harness.run_steps(1);
    }
    faults
}

#[test]
fn every_page_is_whole_at_every_width() {
    let mut client = client();
    let mut faults = Vec::new();
    each_view(&mut client, |client, name| {
        for width in WIDTHS {
            resize(client, width, WHOLE);
            let drawn = Drawn::of(client);
            assert!(!drawn.texts.is_empty(), "{name} is empty");
            for fault in drawn.faults().into_iter().chain(untold(client, &drawn)) {
                faults.push(format!("{name} at {width}: {fault}"));
            }
        }
    });
    assert_none(&faults);
}

#[track_caller]
fn assert_none(faults: &[String]) {
    assert!(
        faults.is_empty(),
        "{} faults:\n{}",
        faults.len(),
        faults.join("\n")
    );
}

/// Presses each control and lets go beside it, so that nothing is chosen.
#[test]
fn every_control_answers_the_pointer_in_the_narrowest_window() {
    let mut client = client();
    let mut faults = Vec::new();
    each_view(&mut client, |client, name| {
        resize(client, NARROWEST, WHOLE);
        let controls = Drawn::of(client).controls;
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let away = Pos2::new(theme::SIDEBAR_WIDTH + 4.0, WHOLE - 4.0);
        for (id, rect, _) in &controls {
            let answer = |client: &Client| client.harness.ctx.read_response(*id);
            if !answer(client).is_some_and(|response| response.enabled()) {
                continue;
            }
            let at = place_of(*rect, &controls);
            client.harness.event(Event::PointerMoved(at));
            client.harness.event(button(at, true));
            client.harness.run_steps(1);
            if !answer(client).is_some_and(|response| response.is_pointer_button_down_on()) {
                faults.push(format!(
                    "{name}: {rect:?} does not answer a press at {at:?}"
                ));
            }
            client.harness.event(Event::PointerMoved(away));
            client.harness.event(button(away, false));
            client.harness.run_steps(1);
        }
        assert!(
            client.harness.state().open_menu.is_none(),
            "{name} opened a menu"
        );
    });
    assert_none(&faults);
}

/// In windows of ordinary heights, where a page is higher than what shows of it, and in one too
/// narrow for it: the Tab key goes to every control, and each is in view when it has the keyboard.
#[test]
fn every_control_comes_into_view_with_the_keyboard() {
    // The least window at the largest interface size and at the usual one, backwards there.
    let windows = [
        (Vec2::new(NARROWEST, 384.0), Modifiers::NONE),
        (Vec2::new(USUAL, 480.0), Modifiers::SHIFT),
        (Vec2::new(1440.0, 900.0), Modifiers::NONE),
        (Vec2::new(TOO_NARROW, 480.0), Modifiers::NONE),
    ];
    let mut client = client();
    let mut faults = Vec::new();
    each_view(&mut client, |client, name| {
        for (window, modifiers) in windows {
            // All there is, whatever shows of it.
            resize(client, window.x, WHOLE);
            let wanted = Drawn::of(client).controls;
            resize(client, window.x, window.y);
            let view = Vec2::new(window.x - theme::SIDEBAR_WIDTH, window.y);
            for fault in out_of_reach(client, wanted, view, modifiers) {
                faults.push(format!("{name} at {window}: {fault}"));
            }
        }
    });
    assert_none(&faults);
}

/// So does the sidebar, which has more pages than such a window has room for.
#[test]
fn the_sidebar_comes_into_view_with_the_keyboard() {
    let mut client = client();
    // A page with little in it: the keyboard goes through it first.
    open(&mut client, ARCHIVE_PAGE, true);
    resize(&mut client, USUAL, WHOLE);
    let mut wanted = controls(&client);
    wanted.retain(|(_, rect, _)| rect.right() < theme::SIDEBAR_WIDTH);
    assert!(wanted.len() > PAGES.len(), "{wanted:?}");
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        resize(&mut client, USUAL, 480.0);
        let view = Vec2::new(theme::SIDEBAR_WIDTH, 480.0);
        assert_none(&out_of_reach(&mut client, wanted.clone(), view, modifiers));
    }
}

/// Goes from control to control with the Tab key, and tells which of `wanted` it does not reach, or
/// leaves out of sight in the part of the window that is `view` large.
fn out_of_reach(
    client: &mut Client,
    wanted: Vec<(Id, Rect, Rect)>,
    view: Vec2,
    modifiers: Modifiers,
) -> Vec<String> {
    let answer = |client: &Client, id| client.harness.ctx.read_response(id);
    let wanted = wanted.into_iter().map(|(id, rect, _)| (id, rect));
    let mut wanted: HashMap<Id, Rect> = wanted.collect();
    wanted.retain(|id, _| answer(client, *id).is_none_or(|response| response.enabled()));
    wanted.retain(|_, rect| !is_scroll_bar(*rect));
    let mut faults = Vec::new();
    // A key each frame: the control it leads to is in view as the next one is drawn.
    let mut reached = None;
    for _ in 0..2 * wanted.len() + 40 {
        if wanted.is_empty() && reached.is_none() {
            break;
        }
        client.harness.key_press_modifiers(modifiers, Key::Tab);
        client.harness.run_steps(1);
        if let Some(id) = reached.take() {
            let control = answer(client, id).expect("the control that had the keyboard");
            let place = control.rect;
            // All of it, or as much as the window can show.
            let missing = place.size().min(view) - control.interact_rect.size();
            if missing.max_elem() > 1.0 {
                faults.push(format!("{place:?} is out of view"));
            }
        }
        reached = focused(client).filter(|id| wanted.remove(id).is_some());
    }
    let missed = wanted.values();
    faults.extend(missed.map(|rect| format!("the Tab key does not reach {rect:?}")));
    faults
}

/// Under the narrowest window that a page fits in, the wheel shows its other end.
#[test]
fn a_page_too_wide_for_the_window_scrolls_sideways() {
    let mut client = client();
    open(&mut client, 0, false);
    let right = |client: &Client| {
        let controls = Drawn::of(client).controls.into_iter();
        let controls = controls.filter(|(_, rect, _)| !is_scroll_bar(*rect));
        controls.fold(0.0, |right, (_, rect, _)| rect.right().max(right))
    };
    let wheel = |client: &mut Client| {
        let middle = Pos2::new(TOO_NARROW - 40.0, 300.0);
        client.harness.event(Event::PointerMoved(middle));
        client.harness.event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(-1000.0, 0.0),
            phase: TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        client.harness.run_steps(12);
    };
    resize(&mut client, TOO_NARROW, 600.0);
    assert!(right(&client) > TOO_NARROW, "the page fits");
    wheel(&mut client);
    assert!(right(&client) <= TOO_NARROW, "{}", right(&client));
    // It stands still where it fits, its margin beside it.
    resize(&mut client, NARROWEST, 600.0);
    wheel(&mut client);
    assert!(right(&client) <= NARROWEST - 20.0, "{}", right(&client));
}

/// What was typed in a field stays there as the window changes size, and so does the keyboard:
/// leaving the field then saves the same as if the window had not changed.
#[test]
fn what_is_typed_outlives_a_change_of_width() {
    const START: f32 = 1440.0;
    let mut client = client();
    let mut faults = Vec::new();
    let mut fields = 0;
    for view in views() {
        show(&mut client, &view);
        resize(&mut client, START, WHOLE);
        let nodes = client.harness.query_all_by(|node| {
            use eframe::egui::accesskit::Role;
            matches!(
                node.role(),
                Role::TextInput | Role::MultilineTextInput | Role::PasswordInput
            )
        });
        let edited: Vec<_> = nodes.map(|node| node.accesskit_node().locate().0).collect();
        let mut controls = Drawn::of(&client).controls;
        controls.retain(|(id, ..)| {
            let response = client.harness.ctx.read_response(*id);
            let enabled = response.is_some_and(|response| response.enabled());
            enabled && edited.contains(&id.accesskit_id())
        });
        for (id, rect, _) in controls {
            let mut type_there = |widths: &[f32]| {
                let app = client.harness.state();
                let (config, settings) = (app.state.config.clone(), app.client_settings.clone());
                show(&mut client, &view);
                resize(&mut client, START, WHOLE);
                let ctx = client.harness.ctx.clone();
                ctx.memory_mut(|memory| memory.request_focus(id));
                client.harness.run_steps(1);
                assert!(ctx.text_edit_focused(), "{}: {rect:?}", view.name);
                client.sent();
                client.harness.key_press(Key::End);
                client.harness.event(Event::Text("7".into()));
                client.harness.run_steps(1);
                for width in widths {
                    resize(&mut client, *width, WHOLE);
                    if focused(&client) != Some(id) {
                        let name = &view.name;
                        faults.push(format!("{name}: {rect:?} loses the keyboard at {width}"));
                        break;
                    }
                }
                resize(&mut client, START, WHOLE);
                let mut nodes = client.harness.query_all_by(|_| true);
                let field =
                    nodes.find(|node| node.accesskit_node().locate().0 == id.accesskit_id());
                let shown = field.and_then(|field| field.accesskit_node().value());
                drop(nodes);
                if focused(&client) == Some(id) {
                    client.harness.key_press(Key::Tab);
                } else {
                    ctx.memory_mut(|memory| memory.stop_text_input());
                }
                client.harness.run_steps(3);
                let saved = client.sent().into_iter().filter_map(|action| match action {
                    Action::Request { mut payload, .. } | Action::Dispatch(mut payload) => {
                        if payload["commandId"].is_string() {
                            payload["commandId"] = Value::Null;
                        }
                        Some(payload)
                    }
                    _ => None,
                });
                // The icon of a project is asked for when it shows.
                let saved = saved.filter(|payload| payload["resource"].is_null());
                let saved: Vec<Value> = saved.collect();
                let app = client.harness.state_mut();
                app.state.config = config;
                // Nothing answers the save, and its options would stay ahead of the server's.
                app.organize.snooze_options = Default::default();
                // Instructions that are not saved wait on their page.
                app.memory = Default::default();
                let changed = std::mem::replace(&mut app.client_settings, settings);
                ((shown, saved), changed)
            };
            fields += 1;
            let steady = type_there(&[]);
            let resized = type_there(&[1100.0, 936.0, USUAL, NARROWEST]);
            if resized != steady {
                let (name, steady, resized) = (&view.name, steady.0, resized.0);
                faults.push(format!("{name}: {rect:?} {steady:?}, else {resized:?}"));
            }
        }
    }
    assert!(fields > 30, "{fields} fields");
    assert_none(&faults);
}

#[test]
fn a_page_opens_at_its_top_whatever_the_last_one_showed() {
    let mut client = client();
    open(&mut client, PROVIDERS_PAGE, false);
    resize(&mut client, USUAL, 700.0);
    let controls = |client: &Client| Drawn::of(client).controls;
    let first = controls(&client);
    open(&mut client, 0, false);
    client
        .harness
        .event(Event::PointerMoved(Pos2::new(USUAL - 100.0, 400.0)));
    client.harness.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -300.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    client.harness.run_steps(12);
    open(&mut client, PROVIDERS_PAGE, false);
    assert_eq!(controls(&client), first);
}

/// The page of a search's result has the row that it names, which it brings into view.
#[test]
fn every_result_of_the_search_leads_to_its_row() {
    let mut client = client();
    // The servers of the agents' own configs show to who may manage them.
    let app = client.harness.state_mut();
    app.tools.set_permissions(&["providers:manage"]);
    // The owner's browser profile is a server's that runs the browser.
    app.state.config["environment"]["capabilities"]["serverBrowser"] = json!(true);
    let mut nowhere = Vec::new();
    for project in [false, true] {
        for title in crate::ui::settings_search::titles() {
            open(&mut client, GENERAL_PAGE, project);
            let mut found = client.harness.state().search_settings(&title);
            found.retain(|found| found.title == title);
            for found in found {
                let app = client.harness.state_mut();
                app.open_settings_result(found.page, found.target.clone());
                client.harness.run_steps(2);
                answer(&mut client);
                if found.page == VOICE_PAGE {
                    wait_for_voices(&mut client);
                }
                client.harness.run_steps(2);
                let target = client.harness.state().settings_target.as_ref();
                if target.is_some_and(|target| target.pulse_from.is_none()) {
                    let (page, _) = PAGES[found.page];
                    nowhere.push(format!("{title} ({}) in {page}, {project}", found.target));
                }
            }
        }
    }
    assert_none(&nowhere);
}

/// A page whose height is known only once it is drawn asks for the frame that gives it.
#[test]
fn a_page_that_moves_after_a_frame_asks_for_the_next() {
    let mut client = client();
    let mut faults = Vec::new();
    let mut moved = 0;
    each_view(&mut client, |client, name| {
        for width in WIDTHS {
            client.harness.set_size(Vec2::new(width, WHOLE));
            client.harness.run_steps(1);
            let first = client.texts();
            let output = &client.harness.output().viewport_output[&ViewportId::ROOT];
            let next = output.repaint_delay;
            client.harness.run_steps(1);
            if client.texts() != first {
                moved += 1;
                if next > Duration::ZERO {
                    faults.push(format!("{name} at {width}: the next frame is in {next:?}"));
                }
            }
        }
    });
    assert_none(&faults);
    assert!(moved > 0, "no page needs a second frame");
}

/// A screen reader has a name for each control.
#[test]
fn every_control_has_a_name() {
    let mut client = client();
    let mut faults = Vec::new();
    each_view(&mut client, |client, name| {
        for width in [NARROWEST, 1440.0] {
            resize(client, width, WHOLE);
            let nodes = client.harness.query_all_by(|_| true);
            let named = nodes.filter_map(|node| {
                let node = node.accesskit_node();
                let name = node.label().filter(|name| !name.trim().is_empty())?;
                Some((node.locate().0, name))
            });
            let named: HashMap<_, _> = named.collect();
            for (id, rect, _) in controls(client) {
                if !named.contains_key(&id.accesskit_id()) && !is_scroll_bar(rect) {
                    faults.push(format!("{name} at {width}: {rect:?} {id:?} has no name"));
                }
            }
        }
    });
    assert_none(&faults);
}

#[test]
fn a_select_shows_its_choice_whole() {
    let mut client = client();
    for (page, title, choice) in [
        (INTEGRATIONS_PAGE, "Open links in", "Your default browser"),
        (GENERAL_PAGE, "Tool calls in chat", "Hide successful"),
    ] {
        open(&mut client, page, false);
        for width in [NARROWEST, USUAL, 1440.0] {
            resize(&mut client, width, WHOLE);
            client.assert_shows(title);
            let texts = Drawn::of(&client).texts;
            let start = &choice[..12];
            let shown = texts.iter().find(|text| text.words.starts_with(start));
            assert_eq!(shown.expect(title).words, choice, "{title} at {width}");
        }
    }
}

/// The fields of a variable, in every window that has room for them, show the start of a name and
/// of an address.
#[test]
fn a_variable_shows_its_name_and_its_value() {
    let mut client = client();
    open(&mut client, PROVIDERS_PAGE, false);
    client.harness.state_mut().providers_selected = Some("claude_work".into());
    let mut faults = Vec::new();
    for width in WIDTHS {
        resize(&mut client, width, WHOLE);
        for name in ["Name of the variable", "Value of ANTHROPIC_BASE_URL"] {
            let mut fields: Vec<Rect> = Vec::new();
            for field in client.harness.query_all_by_label(name) {
                fields.push(field.rect());
            }
            assert!(!fields.is_empty(), "no {name:?} at {width}");
            for field in fields.iter().filter(|field| field.width() < 96.0) {
                faults.push(format!("{name:?} at {width}: {field:?}"));
            }
        }
    }
    assert_none(&faults);
}

/// The command of a project's action, without a shortcut beside it, has the rest of its row.
#[test]
fn a_command_has_the_room_that_its_row_leaves() {
    let mut client = client();
    open(&mut client, PROJECT_PAGE, true);
    resize(&mut client, NARROWEST, WHOLE);
    let texts = Drawn::of(&client).texts;
    let command = texts.iter().find(|text| text.words.starts_with("pnpm run"));
    let shown = command.expect("the command").shown();
    assert!(shown.width() > 160.0, "{shown:?}");
}

/// What a cleanup freed is told, not asked.
#[test]
fn the_sizes_of_the_last_cleanup_are_no_fields() {
    let mut client = client();
    open(&mut client, STORAGE_PAGE, false);
    resize(&mut client, 1440.0, WHOLE);
    let size = client.find("700 MB").expect("the size of an entry");
    let controls = Drawn::of(&client).controls;
    let over = controls.iter().find(|(_, rect, _)| rect.intersects(size));
    assert_eq!(over, None);
}

/// What was off the screen in a window of half a screen: the pointer reaches it, and it acts.
#[test]
fn the_narrowest_window_starts_a_task_and_saves_a_rule_that_deletes() {
    let mut client = client();
    open(&mut client, SCHEDULED_TASKS_PAGE, false);
    resize(&mut client, NARROWEST, WHOLE);
    client.click("New task");
    client.harness.run_steps(3);
    client.assert_shows("Base branch");

    open(&mut client, STORAGE_PAGE, false);
    let switch = |client: &Client, title: &str| {
        let title = client.find(title).expect("the row");
        let controls = Drawn::of(client)
            .controls
            .into_iter()
            .map(|(_, rect, _)| rect);
        let switches = controls.filter(|rect| rect.size() == Vec2::new(30.0, 18.0));
        let away = |rect: &Rect| (rect.center().y - title.center().y).abs();
        let nearest = switches.min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.expect("a switch").center()
    };
    let at = switch(&client, "Delete worktrees with deleted threads");
    client.click_at(at);
    let saved = |client: &mut Client| {
        let sent = client.sent().into_iter().filter_map(|action| match action {
            Action::Request {
                method: "server.updateSettings",
                payload,
                ..
            } => Some(payload),
            _ => None,
        });
        sent.map(|payload| payload["patch"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        saved(&mut client),
        [] as [Value; 0],
        "it is saved without a word"
    );
    client.click("Save and delete worktrees of deleted threads");
    let rule = json!({"storageCleanup": {"worktreeOnDelete": true}});
    assert_eq!(saved(&mut client), [rule]);
}

/// The middle of a control, or beside the smaller ones that stand on it.
fn place_of(rect: Rect, controls: &[(Id, Rect, Rect)]) -> Pos2 {
    let smaller = |at: Pos2| {
        controls.iter().any(|(_, other, _)| {
            *other != rect && within(*other, rect) && other.expand(2.0).contains(at)
        })
    };
    let steps =
        (0..40).map(|step| rect.center() - Vec2::new(rect.width() * step as f32 / 82.0, 0.0));
    let mut free = steps.filter(|at| !smaller(*at));
    free.next().unwrap_or(rect.center())
}

/// The pictures of every page, for whoever wants to look at them.
#[test]
fn the_pages_are_drawn_in_narrow_and_wide_windows() {
    let Ok(folder) = std::env::var("PLUTO_SETTINGS_SNAPSHOT_DIR") else {
        return;
    };
    let mut client = client();
    each_view(&mut client, |client, name| {
        for width in [NARROWEST, USUAL, 936.0, 1440.0] {
            resize(client, width, WHOLE);
            let texts = Drawn::of(client).texts;
            let bottom = texts.iter().map(|text| text.shown().bottom());
            let bottom = bottom.fold(720.0, f32::max) + 48.0;
            // No texture is higher than this.
            resize(client, width, bottom.min(8000.0));
            let picture = client.harness.render().expect("the picture");
            let file = std::path::Path::new(&folder).join(format!("{name}-{width}.png"));
            picture.save(file).expect("the file");
        }
    });
}
