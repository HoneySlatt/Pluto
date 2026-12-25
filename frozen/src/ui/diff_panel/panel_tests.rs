//! The panel driven as a user drives it, against a fake server: one commit of the branch, the
//! find in the diff, the filter by repository, and the toolbar.
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Key, Modifiers, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use serde_json::{Value, json};

use crate::app::{App, PanelTab};
use crate::protocol::{Action, Connection, Event, Route};

mod task_folder;

const AT: &str = "2026-12-01T10:00:00.000Z";
const CWD: &str = "/fixture/demo";
const COMMITS: &str = "review.getBranchCommits";
const PREVIEW: &str = "review.getDiffPreview";
const TURN: &str = "orchestration.getTurnDiff";
const FOLDERS: &str = "workspace.listFolders";
const ONE: &str = "abc1234def5678abc1234def5678abc1234def56";
const TWO: &str = "0123456789abcdef0123456789abcdef01234567";
const COMMAND: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// The current match's highlight (`modified-base` at 45%).
fn current_highlight() -> Color32 {
    Color32::from_rgba_unmultiplied(0, 159, 255, 115)
}

impl App {
    /// Opens the thread's panel on the diff.
    fn show_diff_for_tests(&mut self) {
        let panel = self.panel_mut().expect("a thread is open");
        panel.open = true;
        panel.show(PanelTab::Diff, |tab| *tab == PanelTab::Diff);
    }
}

struct Sent {
    method: &'static str,
    key: String,
    payload: Value,
}

fn merged(mut into: Value, fields: Value) -> Value {
    for (key, value) in fields.as_object().expect("fields") {
        into[key] = value.clone();
    }
    into
}

/// The open thread `t` with its diff panel, and a server that answers what the test says.
struct Client {
    harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
    sent: Vec<Sent>,
}

impl Client {
    fn new() -> Self {
        Self::of(json!({}), json!({}))
    }

    /// `project` and `detail` add to the project's shell row and to the thread's projection.
    fn of(project: Value, detail: Value) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(Vec2::new(1440.0, 900.0));
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        let app = harness.state_mut();
        let config = json!({"type": "snapshot", "config": {"settings": {}, "providers": [],
            "threadFind": true, "environment": {"serverVersion": "0.0.45"},
            "keybindings": [{"command": "chat.find", "shortcut": {"key": "f", "modKey": true}}]}});
        let project = merged(
            json!({"id": "p", "title": "Demo", "workspaceRoot": CWD}),
            project,
        );
        let thread = |id: &str, worktree: Value| {
            json!({"id": id, "projectId": "p", "title": format!("Thread {id}"), "createdAt": AT,
                "updatedAt": AT, "worktreePath": worktree})
        };
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [project],
            "threads": [thread("t", Value::Null), thread("u", json!("/fixture/u"))]}});
        app.load_offline(&config, &shell).expect("the shell loads");
        app.use_connection_for_tests(connection);
        app.select_thread(Some("t".into()));
        let mut client = Self {
            harness,
            actions,
            events,
            sent: Vec::new(),
        };
        client.load(2, detail);
        client.app().show_diff_for_tests();
        client.steps(4);
        client
    }

    fn load(&mut self, sequence: u64, detail: Value) {
        let thread = json!({"thread": {"id": "t", "projectId": "p", "title": "Thread t"},
            "updatedAt": AT});
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": sequence,
            "projection": merged(thread, detail)});
        let app = self.app();
        app.load_offline_thread(&snapshot)
            .expect("the thread loads");
    }

    /// A later run changes the folder `scope` of the thread, which was `detail`.
    fn change(&mut self, mut detail: Value, scope: &str) {
        let later = json!({"id": "later", "scopeId": scope, "runId": "r2", "appRunOrdinal": 2,
            "status": "ready", "ordinalWithinScope": 5, "files": [],
            "capturedAt": "2026-12-01T11:00:00.000Z"});
        let checkpoints = detail["checkpoints"].as_array_mut();
        checkpoints.expect("checkpoints").push(later);
        self.load(3, detail);
        self.steps(3);
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    fn steps(&mut self, count: usize) {
        self.harness.run_steps(count);
    }

    /// The requests of `method` sent since the last look: key and payload.
    fn requests(&mut self, method: &str) -> Vec<(String, Value)> {
        for action in self.actions.try_iter() {
            if let Action::Request {
                key,
                method,
                payload,
            } = action
            {
                self.sent.push(Sent {
                    method,
                    key,
                    payload,
                });
            }
        }
        // The thread's header asks for its task folder too, for itself.
        let (asked, others) = std::mem::take(&mut self.sent)
            .into_iter()
            .filter(|sent| !sent.key.starts_with("thread-repositories:"))
            .partition(|sent| sent.method == method);
        self.sent = others;
        let asked: Vec<Sent> = asked;
        asked.into_iter().map(|s| (s.key, s.payload)).collect()
    }

    /// The only one.
    fn request(&mut self, method: &str) -> (String, Value) {
        let mut sent = self.requests(method);
        assert_eq!(sent.len(), 1, "{method}: {sent:?}");
        sent.remove(0)
    }

    fn answer(&mut self, key: &str, result: Result<Value, String>) {
        let route = Route::Rpc(key.to_owned());
        let event = match result {
            Ok(value) => Event::Data(route, value),
            Err(error) => Event::Failed(route, error),
        };
        self.events.send(event).expect("the client listens");
        self.steps(3);
    }

    /// Answers the only request of `method`; returns what it asked.
    fn reply(&mut self, method: &str, value: Value) -> Value {
        let (key, payload) = self.request(method);
        self.answer(&key, Ok(value));
        payload
    }

    /// The texts that show, with their place.
    fn texts(&self) -> Vec<(String, Rect)> {
        let shapes = &self.harness.output().shapes;
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    let rect = text.galley.rect.translate(text.pos.to_vec2());
                    clipped
                        .clip_rect
                        .intersects(rect)
                        .then(|| (text.galley.text().to_owned(), rect))
                }
                _ => None,
            })
            .collect()
    }

    /// Where the panel, or a menu over it, shows `wanted`: the topmost place.
    fn in_panel(&self, wanted: &str) -> Option<Rect> {
        let left = self.harness.ctx.content_rect().right() - self.harness.state().panel_width;
        let shown = self.texts().into_iter().rev();
        let mut inside = shown.filter(|(text, rect)| text == wanted && rect.left() >= left);
        inside.next().map(|(_, rect)| rect)
    }

    /// Where `wanted` shows: in the panel rather than beside it.
    fn find(&self, wanted: &str) -> Option<Rect> {
        let mut anywhere = self.texts().into_iter().filter(|(text, _)| text == wanted);
        let anywhere = anywhere.next_back().map(|(_, rect)| rect);
        self.in_panel(wanted).or(anywhere)
    }

    fn shows(&self, wanted: &str) -> bool {
        self.find(wanted).is_some()
    }

    fn shows_part(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(wanted))
    }

    fn rect(&self, wanted: &str) -> Rect {
        self.find(wanted)
            .unwrap_or_else(|| panic!("no {wanted:?} in {:?}", self.texts()))
    }

    fn hover(&mut self, wanted: &str) {
        let pos = self.rect(wanted).center();
        self.harness.event(egui::Event::PointerMoved(pos));
        // A submenu opens on the next frame, and measures itself unseen on its first.
        self.steps(4);
    }

    fn click_at(&mut self, pos: Pos2) {
        self.click_with(egui::PointerButton::Primary, pos);
    }

    fn click_with(&mut self, button: egui::PointerButton, pos: Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            });
            self.steps(1);
        }
        self.steps(2);
    }

    fn click(&mut self, wanted: &str) {
        let pos = self.rect(wanted).center();
        self.click_at(pos);
    }

    /// Folds or unfolds a file by its chevron: its path opens it in a tab.
    fn fold(&mut self, path: &str) {
        let path = self.rect(path);
        self.click_at(Pos2::new(path.left() - 42.0, path.center().y));
    }

    /// Writes a comment on a line, through its number.
    fn comment(&mut self, line: &str, text: &str) {
        let line = self.rect(line);
        self.click_at(Pos2::new(line.left() - 30.0, line.center().y));
        self.type_text(text);
    }

    fn press(&mut self, modifiers: Modifiers, key: Key) {
        self.harness.key_press_modifiers(modifiers, key);
        self.steps(3);
    }

    fn type_text(&mut self, text: &str) {
        self.harness.event(egui::Event::Text(text.to_owned()));
        self.steps(2);
    }

    /// The search runs beside the interface: waits until `wanted` shows.
    fn wait_for(&mut self, wanted: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.shows(wanted) {
            assert!(
                Instant::now() < deadline,
                "no {wanted:?} in {:?}",
                self.texts()
            );
            std::thread::sleep(Duration::from_millis(2));
            self.steps(1);
        }
        self.steps(4);
    }

    /// Opens the find on the diff's own ground, and types.
    fn search(&mut self, query: &str) {
        self.press(COMMAND, Key::F);
        self.type_text(query);
    }

    /// The current match's highlights that are seen whole.
    fn seen(&self) -> Vec<Rect> {
        let shapes = &self.harness.output().shapes;
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(shape) if shape.fill == current_highlight() => clipped
                    .clip_rect
                    .contains_rect(shape.rect)
                    .then_some(shape.rect),
                _ => None,
            })
            .collect()
    }

    /// The branch's own diff, asked for when the panel opens.
    fn branch(&mut self, patch: &str) -> Value {
        self.reply(PREVIEW, source("branch-range", patch, json!({})))
    }
}

/// A preview that holds one source.
fn source(kind: &str, patch: &str, fields: Value) -> Value {
    let source = json!({"kind": kind, "diff": patch, "headRef": "feature", "baseRef": "main"});
    json!({"cwd": CWD, "sources": [merged(source, fields)]})
}

/// The patch of a file whose only hunk adds `lines`.
fn added(path: &str, lines: &[&str]) -> String {
    let body: String = lines.iter().map(|line| format!("+{line}\n")).collect();
    format!(
        "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,0 +1,{} @@\n{body}",
        lines.len()
    )
}

fn commit(sha: &str, subject: &str, minutes: i64) -> Value {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes);
    json!({"sha": sha, "subject": subject, "committedAt": at.to_rfc3339()})
}

fn commits(list: Value, truncated: bool) -> Value {
    json!({"commits": list, "truncated": truncated})
}

/// Opens the scope menu and its commits.
fn open_commits(client: &mut Client, scope: &str) {
    // Those of the menu's earlier openings, for something else.
    client.requests(COMMITS);
    client.click(scope);
    client.hover("Commits");
}

// One commit of the branch.

#[test]
fn the_commits_are_asked_for_only_when_the_menu_opens() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    client.steps(5);
    assert!(client.requests(COMMITS).is_empty());

    client.click("Changes");
    let (key, payload) = client.request(COMMITS);
    assert_eq!(payload, json!({"cwd": CWD}));
    client.hover("Commits");
    assert!(client.shows("Loading commits..."), "{:?}", client.texts());
    let list = json!([
        commit(ONE, "Fix the parser", 5),
        commit(TWO, "Start", 60 * 24 * 3)
    ]);
    client.answer(&key, Ok(commits(list, false)));
    client.hover("Commits");
    for shown in [
        "Fix the parser",
        "5m ago  abc1234",
        "Start",
        "3d ago  0123456",
    ] {
        assert!(client.shows(shown), "no {shown:?} in {:?}", client.texts());
    }
    assert!(!client.shows("Loading commits..."));
    client.steps(10);
    assert!(client.requests(COMMITS).is_empty(), "asked once a menu");

    // The next opening asks again, against the base the branch is compared with.
    client.press(Modifiers::NONE, Key::Escape);
    client.app().diff_base_refs.insert("t".into(), "dev".into());
    client.steps(3);
    open_commits(&mut client, "Changes");
    let (key, payload) = client.request(COMMITS);
    assert_eq!(payload, json!({"cwd": CWD, "baseRef": "dev"}));
    client.answer(&key, Ok(commits(json!([commit(ONE, "Only", 0)]), true)));
    client.hover("Commits");
    assert!(client.shows("just now  abc1234"));
    assert!(client.shows("Showing latest 1 commits"));
}

#[test]
fn an_empty_list_a_failure_and_a_malformed_answer_say_so() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    for (answer, said) in [
        (Ok(commits(json!([]), false)), "No commits on this branch."),
        (Err("Base ref not found.".to_owned()), "Base ref not found."),
        // Entries the client cannot read are not commits it can show.
        (
            Ok(json!({"commits": [3, {"subject": "No sha"}]})),
            "No commits on this branch.",
        ),
        (Ok(Value::Null), "No commits on this branch."),
    ] {
        open_commits(&mut client, "Changes");
        let (key, _) = client.request(COMMITS);
        client.answer(&key, answer);
        client.hover("Commits");
        assert!(client.shows(said), "no {said:?} in {:?}", client.texts());
        client.press(Modifiers::NONE, Key::Escape);
    }
}

/// Opens the menu, whose list holds `ONE` and `TWO`, and picks `subject`.
fn pick(client: &mut Client, scope: &str, subject: &str) {
    open_commits(client, scope);
    let list = json!([commit(ONE, "Fix the parser", 5), commit(TWO, "Start", 90)]);
    client.reply(COMMITS, commits(list, false));
    client.hover("Commits");
    client.click(subject);
}

fn commit_source(sha: &str, subject: &str, patch: &str) -> Value {
    source(
        "commit",
        patch,
        json!({"headRef": sha, "baseRef": "parent", "commitSubject": subject}),
    )
}

#[test]
fn a_picked_commit_shows_its_own_diff() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    assert!(client.shows("main"), "the branch names its base");
    pick(&mut client, "Changes", "Fix the parser");
    let (key, payload) = client.request(PREVIEW);
    assert_eq!(
        payload,
        json!({"cwd": CWD, "ignoreWhitespace": true, "commitSha": ONE})
    );
    assert!(client.shows("Loading commit..."));
    assert!(client.shows("Commit"));
    client.answer(
        &key,
        Ok(commit_source(
            ONE,
            "Fix the parser",
            &added("b.rs", &["two"]),
        )),
    );
    for shown in ["Fix the parser", "abc1234", "b.rs"] {
        assert!(client.shows(shown), "no {shown:?} in {:?}", client.texts());
    }
    // The branch's files, and the picker of a base that a commit does not have.
    for gone in ["a.rs", "main", "Changes"] {
        assert!(!client.shows(gone), "{gone:?} in {:?}", client.texts());
    }

    // Picked again, it leaves for the branch.
    pick(&mut client, "Fix the parser", "Fix the parser");
    assert!(client.shows("Changes"));
    assert!(client.shows("a.rs"));
}

#[test]
fn a_cut_commit_loads_its_files_one_by_one() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    client.app().diff_base_refs.insert("t".into(), "dev".into());
    client.steps(3);
    client.requests(PREVIEW);
    pick(&mut client, "Changes", "Fix the parser");
    let (key, payload) = client.request(PREVIEW);
    assert_eq!(payload["baseRef"], "dev");
    client.answer(
        &key,
        Ok(source(
            "commit",
            "",
            json!({"headRef": ONE, "baseRef": "parent", "truncated": true,
                "files": [{"path": "big.rs", "additions": 1, "deletions": 0}]}),
        )),
    );
    client.fold("big.rs");
    let asked = client.reply(
        PREVIEW,
        commit_source(ONE, "", &added("big.rs", &["late line"])),
    );
    assert_eq!(asked["commitSha"], ONE);
    assert_eq!(asked["file"]["sourceKind"], "commit");
    // The branch's base, not the commit's parent.
    assert_eq!(asked["baseRef"], "dev");
    assert!(client.shows("late line"), "{:?}", client.texts());

    // The find reads the patch the file has of its own.
    let ground = client.rect("late line").center();
    client.click_at(ground);
    client.search("late");
    client.wait_for("1 of 1");
    assert_eq!(client.seen().len(), 1);
}

#[test]
fn a_late_answer_for_another_scope_or_thread_is_ignored() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    let (first, _) = client.request(PREVIEW);
    pick(&mut client, "Commit", "Start");
    let (second, _) = client.request(PREVIEW);
    client.answer(
        &first,
        Ok(commit_source(
            ONE,
            "Fix the parser",
            &added("b.rs", &["two"]),
        )),
    );
    assert!(client.shows("Loading commit..."));
    assert!(!client.shows("b.rs"));
    client.answer(
        &second,
        Ok(commit_source(TWO, "Start", &added("c.rs", &["three"]))),
    );
    assert!(client.shows("c.rs"));

    // The list of a thread left with its menu open is not the next thread's.
    open_commits(&mut client, "Start");
    let (late, _) = client.request(COMMITS);
    client.app().select_thread(Some("u".into()));
    client.app().show_diff_for_tests();
    client.steps(4);
    let (key, payload) = client.request(COMMITS);
    assert_eq!(payload["cwd"], "/fixture/u");
    client.answer(
        &late,
        Ok(commits(json!([commit(ONE, "Of thread t", 5)]), false)),
    );
    client.hover("Commits");
    assert!(!client.shows("Of thread t"), "{:?}", client.texts());
    assert!(client.shows("Loading commits..."));
    client.answer(
        &key,
        Ok(commits(json!([commit(ONE, "Of thread u", 5)]), false)),
    );
    client.hover("Commits");
    assert!(client.shows("Of thread u"));
}

#[test]
fn a_commit_gone_after_a_rebase_says_so_and_leaves_the_menu() {
    const GONE: &str = "Selected commit is invalid or no longer available.";
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    client.reply(
        PREVIEW,
        commit_source(ONE, "Fix the parser", &added("b.rs", &["two"])),
    );
    // Refresh stays, as for the branch.
    client.app().diffs.clear();
    client.steps(2);
    let (key, _) = client.request(PREVIEW);
    client.answer(&key, Err(GONE.into()));
    for shown in [GONE, "No patch available for this selection.", "Commit"] {
        assert!(client.shows(shown), "no {shown:?} in {:?}", client.texts());
    }
    client.click("Commit");
    client.click("Changes");
    assert!(client.shows("Changes"));
    assert!(!client.shows(GONE));
}

#[test]
fn a_server_without_the_method_keeps_the_menu_it_had() {
    // What the client reads in the answer to a method the server does not know.
    const REFUSED: &str = "The server rejected the request";
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    client.click("Changes");
    let (key, _) = client.request(COMMITS);
    client.answer(&key, Err(REFUSED.into()));
    assert!(client.shows("Uncommitted"));
    assert!(!client.shows("Commits"), "{:?}", client.texts());
    client.press(Modifiers::NONE, Key::Escape);
    client.click("Changes");
    assert!(client.requests(COMMITS).is_empty());
    assert!(!client.shows("Commits"));
    client.press(Modifiers::NONE, Key::Escape);

    // Updated, the server is asked again.
    client.app().state.config["environment"]["serverVersion"] = json!("0.1.17");
    open_commits(&mut client, "Changes");
    client.reply(COMMITS, commits(json!([]), false));
    client.hover("Commits");
    assert!(client.shows("No commits on this branch."));
}

#[test]
fn a_server_that_ignores_the_commit_does_not_show_the_branch_as_it() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    client.branch(&added("a.rs", &["one"]));
    assert!(client.shows("Failed to load diff"), "{:?}", client.texts());
    assert!(!client.shows("a.rs"));
    assert!(!client.shows("No net changes in this selection."));
}

#[test]
fn only_one_commits_diff_stays_in_memory() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    client.reply(
        PREVIEW,
        commit_source(ONE, "Fix the parser", &added("b.rs", &["two"])),
    );
    client.fold("b.rs");
    let only = |client: &mut Client, sha: &str| {
        let app = client.app();
        let of_commits = app.diffs.keys().filter(|key| key.contains(":commit:"));
        let kept: Vec<&String> = of_commits.collect();
        let only = matches!(kept[..], [key] if key.ends_with(sha));
        assert!(only, "{kept:?} are in memory");
        let folded = |key: &String| !key.contains(":commit:") || key.contains(sha);
        assert!(app.diff_open_files.iter().all(folded));
        assert!(app.workspace_refreshes.keys().all(folded));
    };
    only(&mut client, ONE);
    pick(&mut client, "Fix the parser", "Start");
    let (late, _) = client.request(PREVIEW);
    only(&mut client, TWO);
    pick(&mut client, "Commit", "Fix the parser");
    client.answer(
        &late,
        Ok(commit_source(TWO, "Start", &added("c.rs", &["three"]))),
    );
    only(&mut client, ONE);
    pick(&mut client, "Commit", "Start");
    client.requests(PREVIEW);
    client.answer(
        &late,
        Ok(commit_source(TWO, "Start", &added("c.rs", &["three"]))),
    );
    only(&mut client, TWO);
    // The branch's own is not one of them.
    client.click("Start");
    client.click("Changes");
    assert!(client.shows("a.rs"));
}

#[test]
fn a_commit_is_read_from_the_base_it_is_listed_from() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    let (first, _) = client.request(PREVIEW);
    client.app().diff_base_refs.insert("t".into(), "dev".into());
    client.steps(3);
    let (second, payload) = client.request(PREVIEW);
    assert_eq!(payload["baseRef"], "dev");
    client.answer(
        &first,
        Ok(commit_source(ONE, "Old", &added("old.rs", &["old"]))),
    );
    assert!(client.shows("Loading commit...") && !client.shows("old.rs"));
    client.answer(
        &second,
        Ok(commit_source(ONE, "New", &added("new.rs", &["new"]))),
    );
    assert!(client.shows("new.rs"));
}

#[test]
fn the_unchanged_lines_of_a_commit_are_read_at_the_commit() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -5,1 +5,1 @@\n-old\n+new\n";
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    client.reply(PREVIEW, commit_source(ONE, "Fix the parser", patch));
    client.fold("a.rs");
    client.click("More unchanged context may be available");
    let (_, asked) = client.request("review.getDiffFileContents");
    assert_eq!(
        asked,
        json!({"cwd": CWD, "sourceKind": "commit", "changeType": "change", "baseRef": "parent",
            "headRef": ONE, "oldPath": "a.rs", "newPath": "a.rs"})
    );
}

#[test]
fn a_change_seen_from_a_commit_loads_the_branch_again() {
    let new = json!({"checkpointScopes": [{"id": "s", "cwd": CWD}], "checkpoints": []});
    // A thread that changed files before, and one whose first change this is.
    for detail in [repositories(), new] {
        let mut client = Client::of(json!({}), detail.clone());
        client.branch(&added("a.rs", &["one"]));
        pick(&mut client, "Changes", "Fix the parser");
        client.reply(
            PREVIEW,
            commit_source(ONE, "Fix the parser", &added("b.rs", &["two"])),
        );
        client.change(detail, "s");
        client.requests(PREVIEW);
        client.click("Fix the parser");
        client.click("Changes");
        // What it was shows until the new one comes.
        assert!(client.shows("a.rs"));
        client.branch(&added("a.rs", &["one", "more"]));
        assert!(client.shows("+2"), "{:?}", client.texts());

        // Nothing changed since: nothing is asked for.
        client.click("Changes");
        client.click("Uncommitted");
        client.reply(PREVIEW, source("working-tree", "", json!({})));
        client.click("Uncommitted");
        client.click("Changes");
        assert!(client.shows("a.rs") && client.requests(PREVIEW).is_empty());
    }
}

// The find.

#[test]
fn the_find_opens_where_the_focus_is() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    client.press(COMMAND, Key::F);
    assert!(client.shows("Find in thread"));
    assert!(!client.shows("Search"));
    client.press(Modifiers::NONE, Key::Escape);

    let below = client.rect("a.rs").center() + Vec2::new(0.0, 200.0);
    client.click_at(below);
    client.press(COMMAND, Key::F);
    assert!(client.shows("Search"), "{:?}", client.texts());
    assert!(!client.shows("Find in thread"));
    // Escape closes the one that has the focus.
    client.press(Modifiers::NONE, Key::Escape);
    assert!(!client.shows("Search"));

    client.click_at(Pos2::new(500.0, 300.0));
    client.press(COMMAND, Key::F);
    assert!(client.shows("Find in thread"));
}

#[test]
fn the_find_closes_after_the_menus_and_with_its_diff() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["one"]));
    // Maximized, the panel has the focus wherever the last press was.
    client
        .app()
        .panel_mut()
        .expect("a thread is open")
        .maximized = true;
    client.steps(3);
    client.search("one");
    client.wait_for("1 of 1");
    client.click("Changes");
    assert!(client.shows("Uncommitted"));
    client.press(Modifiers::NONE, Key::Escape);
    assert!(!client.shows("Uncommitted"));
    assert!(client.shows("1 of 1"), "{:?}", client.texts());

    client.click("Changes");
    client.click("Uncommitted");
    assert!(!client.shows("1 of 1"), "{:?}", client.texts());
}

/// Opens the find of a diff whose only match is on the first line of `a.rs`.
fn find_one(client: &mut Client) {
    client.branch(&added("a.rs", &["one needle", "two"]));
    client.fold("a.rs");
    let ground = client.rect("two").center();
    client.click_at(ground);
    client.search("needle");
    client.wait_for("1 of 1");
}

#[test]
fn the_find_closes_when_another_tab_or_thread_shows() {
    let mut client = Client::new();
    find_one(&mut client);
    let files = PanelTab::Files { file: None };
    let panel = client.app().panel_mut().expect("a thread is open");
    panel.show(files, |tab| matches!(tab, PanelTab::Files { .. }));
    client.steps(3);
    assert!(!client.shows("a.rs"));
    client.app().show_diff_for_tests();
    client.steps(3);
    assert!(client.shows("a.rs") && !client.shows("1 of 1"));

    let ground = client.rect("two").center();
    client.click_at(ground);
    client.search("needle");
    client.wait_for("1 of 1");
    client.app().select_thread(Some("u".into()));
    client.app().show_diff_for_tests();
    client.steps(3);
    client.branch(&added("u.rs", &["another needle"]));
    assert!(client.shows("u.rs"));
    let open = client.shows("Search") || client.shows("needle") || client.shows("1 of 1");
    assert!(!open, "{:?}", client.texts());
}

#[test]
fn escape_leaves_a_comment_before_the_find() {
    let mut client = Client::new();
    find_one(&mut client);
    client.press(Modifiers::NONE, Key::Escape);
    client.comment("two", "a note");
    client.press(Modifiers::NONE, Key::Escape);
    assert!(!client.shows("Cancel"), "a comment alone");

    client.search("needle");
    client.wait_for("1 of 1");
    client.comment("two", "a note");
    assert!(client.shows("Cancel") && client.shows("a note"));
    client.press(Modifiers::NONE, Key::Escape);
    assert!(!client.shows("Cancel"), "{:?}", client.texts());
    assert!(client.shows("1 of 1"), "{:?}", client.texts());
    client.press(Modifiers::NONE, Key::Escape);
    assert!(!client.shows("1 of 1"));

    // From its own field, the find closes and the comment waits.
    client.search("needle");
    client.wait_for("1 of 1");
    client.comment("two", "a note");
    client.press(COMMAND, Key::F);
    client.press(Modifiers::NONE, Key::Escape);
    assert!(client.shows("Cancel") && !client.shows("1 of 1"));

    // The thread's find leaves the key to the comment too.
    client.click_at(Pos2::new(500.0, 300.0));
    client.press(COMMAND, Key::F);
    assert!(client.shows("Find in thread"));
    let comment = client.rect("a note").center();
    client.click_at(comment);
    client.press(Modifiers::NONE, Key::Escape);
    assert!(client.shows("Find in thread") && !client.shows("Cancel"));
}

/// Three files: `a.rs` unfolded, `b.rs` folded, and `c.rs` unfolded with its match far below
/// what is drawn.
fn three_files(client: &mut Client) {
    let long: Vec<String> = (0..400)
        .map(|n| match n {
            390 => "the last Needle".to_owned(),
            _ => format!("line {n}"),
        })
        .collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    let patch = [
        added("a.rs", &["first needle", "nothing"]),
        added("b.rs", &["a folded needle"]),
        added("c.rs", &long),
    ]
    .concat();
    client.branch(&patch);
    client.fold("c.rs");
    client.fold("a.rs");
    assert!(client.shows("nothing") && client.shows("line 1"));
    assert!(!client.shows("a folded needle") && !client.shows("the last Needle"));
    let ground = client.rect("nothing").center();
    client.click_at(ground);
}

#[test]
fn a_find_goes_through_every_file_and_wraps_around() {
    let mut client = Client::new();
    three_files(&mut client);
    client.search("needle");
    client.wait_for("1 of 3");
    assert_eq!(client.seen().len(), 1);
    let first = client.rect("first needle");
    assert!(first.expand(2.0).contains_rect(client.seen()[0]));

    // The folded file opens, and the far line is scrolled to.
    client.press(Modifiers::NONE, Key::Enter);
    assert!(client.shows("2 of 3"));
    let second = client.rect("a folded needle");
    assert!(second.expand(2.0).contains_rect(client.seen()[0]));
    client.press(Modifiers::NONE, Key::Enter);
    assert!(client.shows("3 of 3"));
    let last = client.rect("the last Needle");
    assert_eq!(client.seen().len(), 1, "the far match is seen");
    assert!(last.expand(2.0).contains_rect(client.seen()[0]));

    // Around both ends, by the keys and find-again's.
    client.press(Modifiers::NONE, Key::Enter);
    assert!(client.shows("1 of 3"));
    assert_eq!(client.seen().len(), 1);
    client.press(Modifiers::SHIFT, Key::Enter);
    assert!(client.shows("3 of 3"));
    client.press(COMMAND, Key::G);
    assert!(client.shows("1 of 3"));

    // Case counts when asked to.
    client.click("Aa");
    client.wait_for("1 of 2");
    client.type_text("s");
    client.wait_for("No results");
    assert!(client.seen().is_empty());
}

#[test]
fn an_idle_find_neither_searches_nor_draws() {
    let mut client = Client::new();
    three_files(&mut client);
    client.search("needle");
    client.wait_for("1 of 3");
    // The caret blinks: without the focus nothing is left to move.
    let ground = client.rect("nothing").center();
    client.click_at(ground);
    // The rest of the window has timers that end, such as the one that saves the drafts.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        client.steps(1);
        let window = &client.harness.output().viewport_output[&egui::ViewportId::ROOT];
        if window.repaint_delay >= Duration::from_secs(1) {
            break;
        }
        let causes = client.harness.ctx.repaint_causes();
        assert!(Instant::now() < deadline, "still drawn for {causes:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_diff_that_changes_under_an_open_find_is_searched_again() {
    let mut client = Client::new();
    client.branch(&added("a.rs", &["needle one", "needle two"]));
    client.fold("a.rs");
    let ground = client.rect("needle one").center();
    client.click_at(ground);
    client.search("needle");
    client.wait_for("1 of 2");
    client.press(Modifiers::NONE, Key::Enter);
    assert!(client.shows("2 of 2"));

    // The current match is still there: it stays the current one, among more.
    client.app().diffs.clear();
    client.steps(2);
    client.branch(&added("a.rs", &["needle one", "needle two", "needle 3"]));
    client.wait_for("2 of 3");
    let second = client.rect("needle two");
    assert!(second.expand(2.0).contains_rect(client.seen()[0]));

    // It is gone: none is current until the next step.
    client.app().diffs.clear();
    client.steps(2);
    client.branch(&added("a.rs", &["needle one"]));
    client.wait_for("1 result");
    assert!(client.seen().is_empty());
    client.press(Modifiers::NONE, Key::Enter);
    assert!(client.shows("1 of 1"));

    // Nothing left to search.
    client.app().diffs.clear();
    client.steps(2);
    client.branch("");
    assert!(client.shows("No net changes in this selection."));
}

#[test]
fn the_current_match_stays_in_its_file() {
    let mut client = Client::new();
    let files = |names: &[&str]| -> String {
        let one = |name: &&str| added(name, &["the needle"]);
        names.iter().map(one).collect()
    };
    client.branch(&files(&["b.rs", "c.rs"]));
    let below = client.rect("c.rs").center() + Vec2::new(0.0, 300.0);
    client.click_at(below);
    client.search("needle");
    client.wait_for("1 of 2");
    client.press(Modifiers::NONE, Key::Enter);
    assert!(client.shows("2 of 2"));
    // The same line of a file listed before it now matches too.
    client.app().diffs.clear();
    client.steps(2);
    client.branch(&files(&["a.rs", "b.rs", "c.rs", "d.rs"]));
    client.wait_for("3 of 4");
}

#[test]
fn hidden_context_is_found_once_the_file_is_loaded() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
        @@ -500,1 +500,1 @@\n-old\n+new\n";
    let mut client = Client::new();
    client.branch(patch);
    client.fold("a.rs");
    client.click("More unchanged context may be available");
    let text: String = (1..=900)
        .map(|n| match n {
            250 => "a hidden needle\n".to_owned(),
            500 => "new\n".to_owned(),
            _ => format!("line {n}\n"),
        })
        .collect();
    client.reply(
        "review.getDiffFileContents",
        json!({"oldContents": "", "newContents": text}),
    );
    assert!(client.shows("499 unmodified lines"));
    let ground = client.rect("499 unmodified lines").center() - Vec2::new(150.0, 0.0);
    client.click_at(ground);
    client.search("needle");
    client.wait_for("1 of 1");
    let line = client.rect("a hidden needle");
    assert!(line.expand(2.0).contains_rect(client.seen()[0]));
}

#[test]
fn a_split_diff_is_searched_on_both_sides() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
        @@ -1,2 +1,2 @@\n shared needle\n-old needle\n+new needle\n";
    let mut client = Client::new();
    client.app().diff_split = true;
    client.branch(patch);
    client.fold("a.rs");
    let ground = client.rect("old needle").center();
    client.click_at(ground);
    client.search("NEEDLE");
    client.wait_for("1 of 4");
    let mut places = Vec::new();
    for _ in 0..4 {
        places.push(client.seen()[0].min);
        client.press(Modifiers::NONE, Key::Enter);
    }
    // Row by row, the old side first.
    assert!(places[0].x < places[1].x && places[0].y == places[1].y);
    assert!(places[2].x < places[3].x && places[2].y == places[3].y);
    assert!(places[1].y < places[2].y);
}

#[test]
fn a_match_past_the_edge_of_an_unwrapped_line_is_seen() {
    let mut client = Client::new();
    client.app().diff_wrap = false;
    let line = format!("{}needle", "word ".repeat(200));
    client.branch(&added("a.rs", &["short", &line]));
    client.fold("a.rs");
    let ground = client.rect("short").center();
    client.click_at(ground);
    client.search("needle");
    client.wait_for("1 of 1");
    assert_eq!(client.seen().len(), 1);
}

#[test]
fn a_wrapped_line_stays_in_its_column() {
    let mut client = Client::new();
    let line = "needle".repeat(40);
    client.branch(&added("a.rs", &["short", &line]));
    client.fold("a.rs");
    let ground = client.rect("short").center();
    let left = client.rect(&line).left();
    client.click_at(ground);
    client.search("needle");
    client.wait_for("1 of 40");
    // Some of these end where their row does.
    for _ in 0..40 {
        assert_eq!(client.rect(&line).left(), left);
        client.press(Modifiers::NONE, Key::Enter);
    }
}

// The reading place.

/// The first line of the diff in view, and how much of it the top of the view cuts.
fn read(client: &Client) -> (String, f32) {
    let shapes = client.harness.output().shapes.iter();
    let mut lines = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Text(text) if text.galley.text().starts_with("line ") => {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            let cut = (clipped.clip_rect.top() - rect.top()) / rect.height();
            (cut < 1.0).then(|| (text.galley.text().to_owned(), cut))
        }
        _ => None,
    });
    lines.next().expect("a line in view")
}

/// Lines that wrap otherwise at another width leave the one that is read where it is.
#[test]
fn a_diff_keeps_its_reading_place_when_its_width_changes() {
    let mut client = Client::new();
    let lines = |file: &str| -> Vec<String> {
        let words = |n: usize| format!("line {n} of {file} {}", "word ".repeat(10 + n % 30));
        (0..150).map(words).collect()
    };
    let patch = |file: &str| {
        let lines = lines(file);
        added(file, &lines.iter().map(String::as_str).collect::<Vec<_>>())
    };
    client.branch(&(patch("a.rs") + &patch("b.rs")));
    client.fold("b.rs");
    client.fold("a.rs");
    for split in [false, true] {
        client.app().set_diff_layout(split);
        client.steps(3);
        for scrolled in [900.0, 5000.0] {
            let list = client.harness.ctx.content_rect().right_bottom() - Vec2::new(200.0, 200.0);
            client.harness.event(egui::Event::PointerMoved(list));
            client.harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -scrolled),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            });
            client.steps(30);
            let before = read(&client);
            for width in [760.0, 420.0, 540.0] {
                client.app().panel_width = width;
                client.steps(3);
                let after = read(&client);
                assert_eq!(after.0, before.0, "{split} {scrolled} {width}");
                let away = after.1 - before.1;
                assert!(away.abs() < 0.1, "{split} {scrolled} {width}: {away}");
            }
        }
    }
}

// The filter by repository.

/// A thread whose first run changed its own folder and the repositories `/work/lib`, then
/// `/work/shop/api` and `/fixture/demo/tools`.
fn repositories() -> Value {
    let checkpoint = |id: &str, scope: &str, ordinal: u64| {
        json!({"id": id, "scopeId": scope, "runId": "r", "appRunOrdinal": 1, "status": "ready",
            "ordinalWithinScope": ordinal, "capturedAt": AT, "files": []})
    };
    let scope = |id: &str, path: &str, label: &str| {
        json!({"id": id, "parentScopeId": "s", "cwd": path, "repositoryPath": path,
            "label": label})
    };
    json!({"checkpointScopes": [{"id": "s", "cwd": CWD}, scope("lib", "/work/lib", "lib"),
            scope("api", "/work/shop/api", "api"),
            scope("tools", "/fixture/demo/tools", "tools")],
        "checkpoints": [checkpoint("c", "s", 1), checkpoint("d", "lib", 2),
            checkpoint("e", "api", 1), checkpoint("f", "tools", 1)]})
}

#[test]
fn a_plain_folder_offers_the_diff_when_the_thread_reaches_repositories() {
    let tracked = json!({"trackedFolders": [{"path": "/work/lib", "name": "lib"}]});
    for (project, detail, offered) in [
        (json!({}), json!({}), false),
        (tracked, json!({}), true),
        (json!({}), repositories(), true),
    ] {
        let mut client = Client::of(project, detail);
        client.app().vcs = Some((CWD.into(), json!({"isRepo": false})));
        let panel = client.app().panel_mut().expect("a thread is open");
        panel.tabs.clear();
        client.steps(3);
        assert!(client.shows("Open a surface"), "{:?}", client.texts());
        client.click("Diff");
        let opened = client.app().panel().active_tab() == Some(&PanelTab::Diff);
        assert_eq!(opened, offered);
    }
}

#[test]
fn a_turn_is_narrowed_to_one_repository() {
    let mut client = Client::of(json!({}), repositories());
    client.branch(&added("a.rs", &["one"]));
    client.click("Changes");
    // One run, though each repository has its own checkpoint of it.
    client.hover("Turn");
    let turns = client.texts();
    let turns = turns.iter().filter(|(text, _)| text == "Turn 1").count();
    assert_eq!(turns, 1);
    client.click("Latest turn");
    client.reply(
        TURN,
        json!({"diff": added("main.rs", &["own"]), "repositories": [
            {"name": "lib", "repositoryPath": "/work/lib", "relativePath": "../../work/lib",
                "diff": added("lib.rs", &["theirs"])},
            {"name": "api", "repositoryPath": "/work/shop/api", "relativePath": "api",
                "diff": " \n"}]}),
    );
    assert!(client.shows("main.rs") && client.shows("../../work/lib/lib.rs"));
    client.click("All repositories");
    assert!(client.shows("Demo") && client.shows("../../work/lib"));
    assert!(!client.shows("api"), "it has nothing to show");
    client.click("lib");
    assert!(!client.shows("main.rs"), "{:?}", client.texts());
    assert!(client.shows("../../work/lib/lib.rs") && client.shows("lib"));
    client.click("lib");
    client.click("Demo");
    assert!(client.shows("main.rs") && !client.shows("../../work/lib/lib.rs"));

    // A file asked for from the chat may sit outside the repository it was narrowed to.
    client
        .app()
        .open_diff("r", Some("../../work/lib/lib.rs".into()));
    client.steps(3);
    assert!(client.shows("All repositories") && client.shows("theirs"));
}

#[test]
fn a_turn_of_one_repository_has_no_filter() {
    let mut client = Client::of(json!({}), repositories());
    client.branch("");
    client.click("Changes");
    client.click("Latest turn");
    client.reply(TURN, json!({"diff": added("main.rs", &["own"])}));
    assert!(client.shows("main.rs"));
    assert!(!client.shows("All repositories"));
}

#[test]
fn the_git_scopes_read_the_chosen_repository() {
    let mut client = Client::of(json!({}), repositories());
    client.app().diff_base_refs.insert("t".into(), "dev".into());
    client.steps(2);
    client.requests(PREVIEW);
    client.click("Demo");
    // The last one changed first, then by name.
    let tops: Vec<f32> = ["lib", "api", "tools"]
        .iter()
        .map(|name| client.rect(name).top())
        .collect();
    assert!(tops[0] < tops[1] && tops[1] < tops[2], "{tops:?}");
    client.click("lib");
    let (key, payload) = client.request(PREVIEW);
    // A base of the repository being left means nothing in the next one.
    assert_eq!(
        payload,
        json!({"cwd": "/work/lib", "ignoreWhitespace": true})
    );
    client.answer(
        &key,
        Ok(source(
            "branch-range",
            &added("lib.rs", &["theirs"]),
            json!({}),
        )),
    );
    assert!(client.shows("lib.rs"));

    // Its commits, and the branch again when the repository changes.
    pick(&mut client, "Changes", "Fix the parser");
    let asked = client.reply(
        PREVIEW,
        commit_source(ONE, "Fix the parser", &added("lib.rs", &["theirs"])),
    );
    assert_eq!(asked["cwd"], "/work/lib");
    // The tab reads below the thread's folder: this file opens in the editor.
    client.app().state.config["availableEditors"] = json!(["zed"]);
    client.click("lib.rs");
    let (_, opened) = client.request("shell.openInEditor");
    assert_eq!(opened, json!({"cwd": "/work/lib/lib.rs", "editor": "zed"}));

    client.click("lib");
    client.click("tools");
    assert!(client.shows("Changes"));
    let asked = client.reply(
        PREVIEW,
        source("branch-range", &added("x.rs", &["x"]), json!({})),
    );
    assert_eq!(asked["cwd"], "/fixture/demo/tools");
    // Its paths start at its own folder: the file opens where it is in the thread's.
    client.click("x.rs");
    let panel = client.app().panel();
    let shown = panel.active_tab().cloned();
    assert!(
        shown
            == Some(PanelTab::Files {
                file: Some("tools/x.rs".into())
            })
    );
}

#[test]
fn the_base_stays_readable_beside_a_repository() {
    let mut client = Client::of(json!({}), repositories());
    client.app().panel_width = 540.0;
    client.branch(&added("a.rs", &["line"; 1000]));
    // The head is the thread's own branch: it gives way, as do counts that each file repeats.
    assert!(
        client.shows("vs") && !client.shows("feature"),
        "{:?}",
        client.texts()
    );
    let narrow = client.rect("main");
    client.app().panel_width = 700.0;
    client.steps(3);
    assert!(client.shows("feature") && !client.shows("vs"));
    assert!(client.shows("-0"));
    assert_eq!(narrow.width(), client.rect("main").width(), "it was cut");
}

#[test]
fn a_folder_without_history_starts_on_the_last_repository_changed() {
    let mut client = Client::of(json!({}), repositories());
    client.requests(PREVIEW);
    client.app().vcs = Some((CWD.into(), json!({"isRepo": false})));
    client.steps(3);
    let (_, payload) = client.request(PREVIEW);
    assert_eq!(payload["cwd"], "/work/lib");
    client.click("lib");
    assert!(client.in_panel("api").is_some());
    let own = client.in_panel("Demo");
    assert_eq!(own, None, "the folder has no changes to read");
}

#[test]
fn the_projects_other_repositories_are_listed_once() {
    let tracked = json!({"trackedFolders": [{"path": "/work/lib", "name": "lib"}]});
    let mut client = Client::of(tracked, json!({}));
    client.branch(&added("a.rs", &["one"]));
    client.steps(5);
    let (key, payload) = client.request(FOLDERS);
    assert_eq!(payload, json!({"projectId": "p"}));
    assert!(!client.shows("Demo ") && client.requests(FOLDERS).is_empty());
    client.answer(
        &key,
        Ok(
            json!({"folders": [{"name": "Demo", "path": CWD, "state": "git"},
            {"name": "lib", "path": "/work/lib", "state": "git"},
            {"name": "notes", "path": "/work/notes", "state": "plain"}, 3]}),
        ),
    );
    client.click("Demo");
    assert!(client.shows("lib") && !client.shows("notes"));
    client.click("lib");
    let (_, payload) = client.request(PREVIEW);
    assert_eq!(payload["cwd"], "/work/lib");

    // A worktree's own repositories are its task folder's; the project's are not asked for.
    client.app().select_thread(Some("u".into()));
    client.app().show_diff_for_tests();
    client.steps(3);
    let (key, payload) = client.request("workspace.taskFolder");
    assert_eq!(payload, json!({"worktreePath": "/fixture/u"}));
    assert!(client.requests(FOLDERS).is_empty());
    client.answer(&key, Ok(json!({"taskFolder": null})));
    let (_, payload) = client.request(PREVIEW);
    assert_eq!(payload["cwd"], "/fixture/u");
}

#[test]
fn a_project_that_tracks_nothing_is_not_asked_for_folders() {
    for tracked in [Value::Null, json!([]), json!("malformed")] {
        let mut client = Client::of(json!({"trackedFolders": tracked}), json!({}));
        client.branch(&added("a.rs", &["one"]));
        assert!(client.requests(FOLDERS).is_empty());
        assert!(client.shows("a.rs"));
    }
}

/// Reads another repository from the one shown, whose branch then adds `line` to a README.
fn read_repository(client: &mut Client, from: &str, to: &str, line: &str) {
    client.click(from);
    client.click(to);
    client.branch(&added("README.md", &[line]));
    client.fold("README.md");
}

#[test]
fn a_comment_belongs_to_its_repository() {
    let mut client = Client::of(json!({}), repositories());
    client.branch(&added("README.md", &["of the thread"]));
    client.fold("README.md");
    client.comment("of the thread", "mine");
    client.click("Comment");
    read_repository(&mut client, "Demo", "lib", "of lib");
    assert!(client.in_panel("mine").is_none(), "it is on lib's README");
    client.comment("of lib", "theirs");
    // A draft stays where it was begun too.
    read_repository(&mut client, "lib", "tools", "of tools");
    assert!(client.in_panel("theirs").is_none());
    client.comment("of tools", "ours");
    client.click("Comment");
    client.click("tools");
    client.click("lib");
    assert!(client.shows("theirs"));
    client.click("Comment");
    client.click("Changes");
    client.click("Uncommitted");
    client.reply(
        PREVIEW,
        source("working-tree", &added("README.md", &["not yet"]), json!({})),
    );
    client.fold("README.md");
    client.comment("not yet", "soon");
    client.click("Comment");
    pick(&mut client, "Uncommitted", "Fix the parser");
    client.reply(
        PREVIEW,
        commit_source(ONE, "Fix the parser", &added("README.md", &["then"])),
    );
    client.fold("README.md");
    client.comment("then", "done");
    client.click("Comment");

    // What the agent reads: the file from the thread's folder, and whose change it is in.
    let of_a_commit = format!("commit:{ONE}:/work/lib");
    let said: Vec<_> = client
        .app()
        .composer_contexts
        .iter()
        .map(|record| {
            let text = |key: &str| record[key].as_str().unwrap_or_default().to_owned();
            [
                text("text"),
                text("sectionId"),
                text("sectionTitle"),
                text("filePath"),
            ]
        })
        .collect();
    assert_eq!(
        said,
        [
            ["mine", "branch", "Changes", "README.md"],
            [
                "ours",
                "branch:/fixture/demo/tools",
                "Changes (tools)",
                "tools/README.md"
            ],
            [
                "theirs",
                "branch:/work/lib",
                "Changes (lib)",
                "/work/lib/README.md"
            ],
            [
                "soon",
                "unstaged:/work/lib",
                "Uncommitted (lib)",
                "/work/lib/README.md"
            ],
            [
                "done",
                &of_a_commit,
                "Fix the parser (lib)",
                "/work/lib/README.md"
            ],
        ]
    );
    // Deleted from the composer, a comment leaves the diff.
    client.app().composer_contexts.clear();
    client.steps(3);
    assert!(client.in_panel("done").is_none());
}

#[test]
fn a_commit_keeps_the_repository_it_was_picked_in() {
    let mut client = Client::of(json!({}), repositories());
    client.requests(PREVIEW);
    // Without a history of its own, the folder shows the last repository changed.
    client.app().vcs = Some((CWD.into(), json!({"isRepo": false})));
    client.steps(3);
    client.branch(&added("lib.rs", &["one"]));
    pick(&mut client, "Changes", "Fix the parser");
    let asked = client.reply(
        PREVIEW,
        commit_source(ONE, "Fix the parser", &added("lib.rs", &["two"])),
    );
    assert_eq!(asked["cwd"], "/work/lib");
    client.change(repositories(), "api");
    for (_, asked) in client.requests(PREVIEW) {
        assert_eq!(asked["cwd"], "/work/lib", "{asked}");
    }
    assert!(client.in_panel("lib").is_some() && client.in_panel("api").is_none());
}

#[test]
fn a_turns_file_outside_the_folder_opens_in_the_editor() {
    let mut client = Client::of(json!({}), repositories());
    client.app().state.config["availableEditors"] = json!(["zed"]);
    client.branch("");
    client.click("Changes");
    client.click("Latest turn");
    let turn = json!({"diff": "", "repositories": [
        {"name": "lib", "repositoryPath": "/work/lib", "relativePath": "../../work/lib",
            "diff": added("lib.rs", &["theirs"]) + &added("../way.rs", &["out"])},
        {"name": "gone", "repositoryPath": "/work/gone", "relativePath": "../../work/gone",
            "diff": added("gone.rs", &["gone"])},
        {"name": "api", "repositoryPath": "/work/shop/api", "relativePath": "api",
            "diff": added("api.rs", &["ours"])}]});
    client.reply(TURN, turn);
    client.click("../../work/lib/lib.rs");
    let (_, opened) = client.request("shell.openInEditor");
    assert_eq!(opened, json!({"cwd": "/work/lib/lib.rs", "editor": "zed"}));
    let file = client.rect("../../work/lib/lib.rs").center();
    client.click_with(egui::PointerButton::Secondary, file);
    client.hover("Open with");
    client.click("Zed");
    let (_, opened) = client.request("shell.openInEditor");
    assert_eq!(opened, json!({"cwd": "/work/lib/lib.rs", "editor": "zed"}));

    // A path that climbs out of its repository, and a repository whose folder is not known.
    for unknown in ["../../work/lib/../way.rs", "../../work/gone/gone.rs"] {
        client.click(unknown);
        assert!(client.requests("shell.openInEditor").is_empty());
        assert!(client.shows(unknown), "the diff is still shown");
    }
    client.click("api/api.rs");
    let shown = client.app().panel().active_tab().cloned();
    let file = Some("api/api.rs".to_owned());
    assert!(shown == Some(PanelTab::Files { file }));
}

#[test]
fn another_repositorys_commit_has_no_link() {
    let github = json!({"repositoryIdentity": {"provider": "github",
        "canonicalKey": "github.com/acme/demo"}});
    let mut client = Client::of(github, repositories());
    client.branch(&added("a.rs", &["one"]));
    let mut linked = |scope: &str| {
        pick(&mut client, scope, "Fix the parser");
        client.reply(
            PREVIEW,
            commit_source(ONE, "Fix the parser", &added("b.rs", &["two"])),
        );
        client.hover("abc1234");
        let cursor = client.harness.output().platform_output.cursor_icon;
        client.click("Fix the parser");
        client.click("Changes");
        let shown = client.in_panel("Demo").is_some();
        client.click(if shown { "Demo" } else { "lib" });
        client.click(if shown { "lib" } else { "Demo" });
        client.requests(PREVIEW);
        cursor == egui::CursorIcon::PointingHand
    };
    assert!(linked("Changes"), "the project's own commit is on its host");
    assert!(!linked("Changes"), "lib's commit is not");
}

/// The project tracks `/work/lib`, which its threads did not change.
fn tracks_lib(detail: Value) -> Client {
    let tracked = json!({"trackedFolders": [{"path": "/work/lib", "name": "lib"}]});
    Client::of(tracked, detail)
}

/// The project's folder and `/work/lib`, as the server lists them.
fn folders() -> Value {
    json!({"folders": [{"name": "Own", "path": CWD, "state": "git"},
        {"name": "lib", "path": "/work/lib", "state": "git"}]})
}

#[test]
fn the_threads_own_folder_is_not_listed_whichever_thread_is_open() {
    let mut client = tracks_lib(json!({}));
    client.branch(&added("a.rs", &["one"]));
    let (key, _) = client.request(FOLDERS);
    client.app().select_thread(Some("u".into()));
    client.steps(2);
    client.answer(&key, Ok(folders()));
    client.app().select_thread(Some("t".into()));
    client.steps(4);
    client.click("Demo");
    assert!(client.shows("lib") && !client.shows("Own"));
}

#[test]
fn the_threads_folder_is_not_read_while_its_repository_is_looked_for() {
    let mut client = tracks_lib(json!({}));
    client.branch(&added("a.rs", &["one"]));
    client.reply(FOLDERS, folders());
    client.click("Demo");
    client.click("lib");
    client.requests(PREVIEW);
    // Another thread's panel leaves this one's list behind.
    client.app().select_thread(Some("u".into()));
    client.app().show_diff_for_tests();
    client.steps(3);
    client.requests(PREVIEW);
    client.app().select_thread(Some("t".into()));
    client.steps(3);
    assert!(client.shows("Loading changes...") && !client.shows("a.rs"));
    assert!(client.requests(PREVIEW).is_empty());
    client.reply(FOLDERS, folders());
    assert!(client.in_panel("lib").is_some());
}

#[test]
fn known_repositories_stay_while_they_are_listed_again() {
    // The thread's own folder is the only one its runs changed.
    let own = json!({"checkpointScopes": [{"id": "s", "cwd": CWD}], "checkpoints": []});
    let mut client = tracks_lib(own.clone());
    client.branch(&added("a.rs", &["one"]));
    client.reply(FOLDERS, folders());
    client.click("Demo");
    client.click("lib");
    client.branch(&added("lib.rs", &["theirs"]));
    client.change(own, "s");
    let (key, _) = client.request(FOLDERS);
    assert!(client.in_panel("lib").is_some() && client.shows("lib.rs"));
    client.answer(&key, Ok(json!({"folders": []})));
    assert!(client.in_panel("lib").is_none(), "it is tracked no more");
}

// The toolbar.

/// The room of the toolbar's rows, from its top to the files' own.
fn toolbar(client: &Client) -> Vec<(String, Rect)> {
    let left = client.harness.ctx.content_rect().right() - client.harness.state().panel_width;
    let drawn = client.harness.output().shapes.iter();
    let mut parts: Vec<(String, Rect)> = drawn
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            // An icon.
            egui::Shape::Rect(shape) if shape.brush.is_some() => Some(("icon".into(), shape.rect)),
            _ => None,
        })
        .filter(|(_, rect)| rect.left() >= left && rect.top() > 50.0)
        .collect();
    let files = client.rect("a.rs").top();
    parts.retain(|(_, rect)| rect.bottom() < files);
    parts
}

#[test]
fn the_toolbar_shows_its_pickers_whole_at_every_width() {
    const LONG: &str = "release/2026-12-with-a-long-name";
    for own in [json!({}), repositories()] {
        for base in ["main", LONG] {
            let mut client = Client::of(json!({}), own.clone());
            let patch = added("a.rs", &["line"; 1000]);
            client.reply(
                PREVIEW,
                source("branch-range", &patch, json!({"baseRef": base})),
            );
            let check = |client: &mut Client, whole: &[&str], cut: &[&str]| {
                client.app().panel_width = 900.0;
                client.steps(3);
                let wanted: Vec<f32> = whole.iter().map(|text| client.rect(text).width()).collect();
                for width in [360.0, 400.0, 479.0, 480.0, 540.0, 640.0, 700.0] {
                    client.app().panel_width = width;
                    client.steps(3);
                    let parts = toolbar(client);
                    for (index, (one, place)) in parts.iter().enumerate() {
                        for (other, beside) in &parts[index + 1..] {
                            assert!(
                                !place.shrink(0.5).intersects(beside.shrink(0.5)),
                                "{one:?} is over {other:?} at {width}: {parts:?}"
                            );
                        }
                    }
                    for (text, wanted) in whole.iter().zip(&wanted) {
                        let drawn = client.in_panel(text).map(|rect| rect.width());
                        assert_eq!(drawn, Some(*wanted), "{text:?} at {width}: {parts:?}");
                    }
                    for text in cut {
                        let drawn = client.in_panel(text).map_or(0.0, |rect| rect.width());
                        assert!(drawn >= 60.0, "{text:?} at {width}: {parts:?}");
                    }
                }
            };
            let repository: &[&str] = match own["checkpointScopes"].is_array() {
                true => &["Demo"],
                false => &[],
            };
            let (short, long): (&[&str], &[&str]) = match base {
                "main" => (&["main"], &[]),
                _ => (&[], &[LONG]),
            };
            check(
                &mut client,
                &[&["Changes"], repository, short].concat(),
                long,
            );
            let subject = "Fix the parser when a token ends the input";
            open_commits(&mut client, "Changes");
            client.reply(COMMITS, commits(json!([commit(ONE, subject, 5)]), false));
            client.hover("Commits");
            client.click(subject);
            client.reply(PREVIEW, commit_source(ONE, subject, &patch));
            check(
                &mut client,
                &[&["abc1234"], repository].concat(),
                &[subject],
            );
        }
    }
}

/// The composer is not on screen beside a maximized panel: the comment is in it, and the keyboard
/// is not sent where a screen reader would find nothing.
#[test]
fn a_comment_reaches_the_composer_from_a_diff_beside_it_or_over_it() {
    for maximized in [false, true] {
        let mut client = Client::of(json!({}), repositories());
        client.branch(&added("README.md", &["of the thread"]));
        client.fold("README.md");
        client.app().panel_mut().unwrap().maximized = maximized;
        client.steps(3);
        client.comment("of the thread", "mine");
        client.click("Comment");
        client.steps(3);
        assert_eq!(client.app().composer_contexts.len(), 1, "{maximized}");
        let field = client.app().cite.prompt_field();
        let focused = client.harness.ctx.memory(|memory| memory.focused());
        assert_eq!(focused.is_some() && focused == field, !maximized);
    }
}
