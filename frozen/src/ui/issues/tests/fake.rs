//! The client before a server whose trackers hold what a test says, at the protocol's level: it
//! answers the reads of issues as T3's does (`IssueService.ts` for the list, its pages and its
//! repositories, `linkedThreads.ts` for the threads), a link of a thread by its receipt, then by the
//! thread as it is now (`ThreadIssueService.ts`), and does what a write asks as its tracker would.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Key, Pos2, Rect, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use pluto_core::issues::Reference;
use pluto_core::protocol::Connection;
use serde_json::{Map, Value, json};

use crate::app::App;
use crate::protocol::{Action, Event, Route};
use crate::ui::settings_parts::testing::{Client, Sent};

/// The favicons are the process's: a project of another test's name would ask for them over and
/// over.
pub const ENGINE: &str = "engine";
pub const MILL: &str = "mill";

pub const AT: &str = "2026-12-01T10:00:00.000Z";

pub const PLACES: [(&str, &str, &str, &str, &str); 3] = [
    (ENGINE, "Engine", "github", "github.com", "ada/engine"),
    (MILL, "Mill", "gitlab", "gitlab.example", "ada/mill"),
    ("loom", "Loom", "forgejo", "git.example:3000", "ada/loom"),
];

fn place_of(project: &str) -> (&str, &str, &str, &str, &str) {
    let found = PLACES.into_iter().find(|place| place.0 == project);
    found.expect("a project of the fixture's")
}

pub fn with(mut value: Value, changes: Value) -> Value {
    for (key, change) in changes.as_object().expect("the changes") {
        value[key] = change.clone();
    }
    value
}

/// An open issue of a project's repository.
pub fn entry(project: &str, number: u64) -> Value {
    let (id, title, tracker, host, scope) = place_of(project);
    let way = if tracker == "gitlab" {
        "-/issues"
    } else {
        "issues"
    };
    json!({
        "projectId": id, "projectTitle": title, "tracker": tracker, "host": host, "scope": scope,
        "key": number.to_string(), "displayKey": format!("#{number}"),
        "title": format!("The mill stops {number}"),
        "url": format!("https://{host}/{scope}/{way}/{number}"),
        "author": {"login": "bob", "name": "Bob"},
        "state": {"category": "open", "name": "Open"},
        "createdAt": "2026-11-20T10:00:00Z",
        "updatedAt": format!("2026-11-{:02}T{:02}:00:00Z", 28 - number / 24 % 28, 23 - number % 24),
        "closedAt": null, "assignees": [], "labels": [], "commentCount": 0,
    })
}

pub fn reference(project: &str, number: u64) -> Reference {
    Reference::of(&entry(project, number)).expect("an issue")
}

/// Such an issue as a thread names it.
pub fn link(project: &str, number: u64) -> Value {
    let entry = entry(project, number);
    let mut link = json!({"source": "manual", "linkedAt": "2026-12-01T09:00:00Z"});
    for name in [
        "tracker",
        "host",
        "scope",
        "key",
        "projectId",
        "url",
        "displayKey",
        "title",
    ] {
        link[name] = entry[name].clone();
    }
    link
}

/// What `issues.detail` says of an issue that this account may do everything to, in the states of
/// GitHub (`ISSUE_STATES`).
pub fn open_to_all() -> Value {
    json!({
        "capabilities": {"create": true, "edit": true, "comment": true, "labels": true,
            "assignees": true, "reactions": true, "candidates": true, "templates": true},
        "viewerPermissions": {"setState": true, "comment": true, "edit": true, "labels": true,
            "assignees": true},
        "states": [{"category": "open", "name": "Open"},
            {"category": "closed", "name": "Completed", "closeReason": "completed"},
            {"category": "closed", "name": "Not planned", "closeReason": "not_planned"},
            {"category": "closed", "name": "Duplicate", "closeReason": "duplicate"}],
    })
}

/// What was said on an issue, at a minute of its day.
pub fn remark(id: &str, minute: u32, body: &str) -> Value {
    json!({"id": id, "author": {"login": "mary"}, "body": body,
        "createdAt": format!("2026-11-21T{:02}:{:02}:00Z", minute / 60, minute % 60),
        "url": format!("https://github.com/ada/engine/issues/12#{id}"), "reactions": []})
}

/// The methods that change something on a tracker.
const WRITES: [&str; 5] = [
    "issues.comment",
    "issues.update",
    "issues.setState",
    "issues.react",
    "issues.create",
];

/// What T3's next server can do.
pub fn capabilities() -> Value {
    json!({"issues": true, "issueLinkedThreads": true, "gitLabIssueSummaries": true,
        "linkedThreadRefreshes": true, "pullRequests": true, "threadPullRequests": true})
}

pub struct Desk {
    pub client: Client,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
    /// The issues of every tracker.
    pub held: Vec<Value>,
    /// What `issues.detail` says of one besides its row, by its display key.
    pub details: HashMap<String, Value>,
    /// How many of a repository one answer holds, whatever is asked, which is never more.
    pub page: usize,
    /// What the summaries of the trackers and the failures are, when they are not as usual.
    pub trackers: Map<String, Value>,
    pub errors: Vec<Value>,
    /// The threads that name any issue.
    pub threads: Value,
    pub candidates: Value,
    /// The pages of comments after the first, by their cursors.
    pub pages: HashMap<&'static str, Value>,
    pub templates: Value,
    /// What each method is refused with.
    pub refuses: HashMap<&'static str, String>,
    /// Methods whose answers stay on their way.
    pub slow: Vec<&'static str>,
    /// Those on their way: the method, the key and what was asked.
    pub waiting: Vec<(&'static str, String, Value)>,
    asked: Vec<Sent>,
    /// The commands sent, whose receipts stay on their way.
    commands: RefCell<Vec<Value>>,
    /// The projects and the threads as the shell has them.
    shell: Value,
}

impl Desk {
    pub fn new(size: Vec2) -> Self {
        Self::with(size, capabilities(), json!({}))
    }

    /// With one thread open, of `thread`'s fields besides its own.
    pub fn with(size: Vec2, capabilities: Value, thread: Value) -> Self {
        Self::allowed(size, capabilities, thread, None)
    }

    pub fn allowed(
        size: Vec2,
        capabilities: Value,
        thread: Value,
        permissions: Option<&[&str]>,
    ) -> Self {
        let mut client = Client::new("issue", size, permissions);
        let other = json!({"id": "other", "projectId": MILL, "title": "Another thread",
            "createdAt": AT, "updatedAt": AT, "latestUserMessageAt": AT, "branch": "main",
            "modelSelection": {"instanceId": "codex", "model": "gpt-5"}});
        let own = with(
            other.clone(),
            json!({"id": "t", "projectId": ENGINE, "title": "Mend the mill",
                "updatedAt": "2026-12-01T11:00:00.000Z"}),
        );
        let config = json!({"type": "snapshot", "config": {
            "settings": {"enableProviderUpdateChecks": false}, "providers": [],
            "environment": {"environmentId": "e", "label": "Workshop",
                "capabilities": capabilities}}});
        let projects = PLACES.map(|(id, title, provider, host, scope)| {
            let (owner, name) = scope.split_once('/').expect("a repository");
            json!({"id": id, "title": title, "workspaceRoot": format!("/fixture/{id}"),
                "repositoryIdentity": {"provider": provider,
                    "canonicalKey": format!("{host}/{scope}"), "displayName": scope,
                    "owner": owner, "name": name,
                    "locator": {"remoteUrl": format!("https://{host}/{scope}.git")}}})
        });
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": projects[..2], "threads": [with(own, thread), other]}});
        let (connection, actions, events) = Connection::fake(crate::repaint(&client.harness.ctx));
        let app = client.app();
        app.load_offline(&config, &shell).expect("the shell loads");
        app.use_connection_for_tests(connection);
        app.select_thread(Some("t".into()));
        client.steps(3);
        let mut desk = Self {
            client,
            actions,
            events,
            held: vec![entry(ENGINE, 12), entry(ENGINE, 13), entry(MILL, 5)],
            details: HashMap::new(),
            page: 50,
            trackers: Map::new(),
            errors: Vec::new(),
            threads: json!([]),
            candidates: json!({"labels": [], "assignees": [], "truncated": false}),
            pages: HashMap::new(),
            templates: json!({"templates": [], "blankIssuesEnabled": true}),
            refuses: HashMap::new(),
            slow: Vec::new(),
            waiting: Vec::new(),
            asked: Vec::new(),
            commands: RefCell::default(),
            shell,
        };
        assert_eq!(desk.asked(), [], "nothing is asked before anything shows");
        desk
    }

    pub fn app(&mut self) -> &mut App {
        self.client.app()
    }

    /// The projects of the server are these from now on.
    pub fn projects(&mut self, change: impl FnOnce(&mut Vec<Value>)) {
        let projects = self.shell["snapshot"]["projects"].as_array_mut();
        change(projects.expect("the projects"));
        self.tell_shell();
    }

    /// The open thread names these issues from now on.
    pub fn names(&mut self, issues: Value) {
        self.shell["snapshot"]["threads"][0]["issues"] = issues;
        self.tell_shell();
    }

    /// The threads of the server are these from now on.
    pub fn threads(&mut self, change: impl FnOnce(&mut Vec<Value>)) {
        let threads = self.shell["snapshot"]["threads"].as_array_mut();
        change(threads.expect("the threads"));
        self.tell_shell();
    }

    /// The tag filter is on and hides these tags, or off.
    pub fn hide_tags(&mut self, tags: Option<&[&str]>) {
        let settings = &mut self.app().state.config["settings"];
        settings["hideTaggedThreads"] = json!(tags.is_some());
        settings["hiddenThreadTags"] = json!(tags.unwrap_or_default());
        self.client.steps(2);
    }

    fn tell_shell(&mut self) {
        let shell = self.shell.clone();
        self.app().load_offline_shell(&shell).expect("the shell");
        self.client.steps(2);
    }

    /// Opens the page as the palette does, and answers it.
    pub fn open_page(&mut self) {
        self.app().open_issues();
        self.client.steps(3);
        self.serve();
        self.client.steps(2);
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.client.steps(3);
    }

    pub fn answer(&mut self, key: &str, result: Result<Value, String>) {
        let route = Route::Rpc(key.to_owned());
        self.receive(match result {
            Ok(value) => Event::Data(route, value),
            Err(error) => Event::Failed(route, error),
        });
    }

    /// The receipt of the last command, or why it was refused.
    pub fn settle(&mut self, refusal: Option<&str>) {
        let command = self.commands.borrow_mut().pop().expect("a command");
        let id = command["commandId"].as_str().expect("its id").to_owned();
        self.receive(match refusal {
            None => Event::Data(Route::Command(id), json!({"sequence": 2})),
            Some(why) => Event::Failed(Route::Command(id), why.to_owned()),
        });
    }

    pub fn lose_connection(&mut self) {
        self.receive(Event::Disconnected("The server went away".into()));
        assert!(!self.client.harness.state().connected());
        self.waiting.clear();
    }

    pub fn reconnect(&mut self) {
        let (connection, actions, events) =
            Connection::fake(crate::repaint(&self.client.harness.ctx));
        self.app().use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
        self.client.steps(3);
    }

    fn sent(&mut self) -> Vec<Sent> {
        let sent = self.actions.try_iter().filter_map(|action| match action {
            Action::Request {
                key,
                method,
                payload,
            } if key.starts_with("issue") => Some(Sent::Request(method, key, payload)),
            Action::Stream {
                key,
                method,
                payload,
            } if key.starts_with("issue") => Some(Sent::Stream(method, key, payload)),
            Action::StopStream(key) if key.starts_with("issue") => Some(Sent::Stop(key)),
            Action::Dispatch(command) => {
                self.commands.borrow_mut().push(command);
                None
            }
            _ => None,
        });
        sent.collect()
    }

    /// The commands sent since the last look that no receipt came for, without what changes at
    /// each run.
    pub fn commands(&mut self) -> Vec<Value> {
        let sent = self.sent();
        self.asked.extend(sent);
        let commands = self.commands.borrow().clone().into_iter();
        let commands = commands.map(|mut command| {
            let own = command.as_object_mut().expect("a command");
            assert!(own.remove("commandId").is_some_and(|id| id.is_string()));
            command
        });
        commands.collect()
    }

    fn list(&self, asked: &Value) -> Value {
        let projects = self.shell["snapshot"]["projects"].as_array();
        let left_out = |id: &Value| {
            let hidden = asked["excludeProjectIds"].as_array();
            hidden.is_some_and(|hidden| hidden.contains(id))
        };
        let projects = projects.expect("the projects").iter();
        let projects = projects.filter(|project| !left_out(&project["id"]));
        let (mut trackers, mut entries) = (Vec::new(), Vec::new());
        let (mut scopes, mut next) = (Vec::new(), Map::new());
        for project in projects {
            let (id, _, tracker, host, scope) = place_of(project["id"].as_str().expect("its id"));
            let usual = json!({"tracker": tracker, "host": host, "projectCount": 1,
                "configured": true, "detail": null,
                "capabilities": {"search": true, "labels": true, "assignees": true,
                    "create": true, "templates": true}});
            let tracker = with(usual, self.trackers.get(host).cloned().unwrap_or(json!({})));
            let configured = tracker["configured"] == true;
            trackers.push(tracker);
            let name = format!("{host} {scope}");
            let from = match &asked["cursors"] {
                Value::Null => 0,
                cursors => match cursors[&name].as_str() {
                    Some(cursor) => cursor.parse().expect("a cursor of this server's"),
                    None => continue,
                },
            };
            let elsewhere = asked["host"].as_str().is_some_and(|own| own != host);
            if elsewhere || !configured {
                continue;
            }
            scopes.push(
                json!({"projectId": id, "tracker": trackers[trackers.len() - 1]["tracker"],
                "host": host, "scope": scope}),
            );
            let mut found: Vec<&Value> = self
                .held
                .iter()
                .filter(|issue| issue["projectId"] == id && matches(issue, asked))
                .collect();
            let by = match asked["sort"].as_str() {
                Some("created") => "createdAt",
                _ => "updatedAt",
            };
            found.sort_by(|a, b| b[by].as_str().cmp(&a[by].as_str()));
            let asked = asked["limit"].as_u64().expect("a limit") as usize;
            let to = from + self.page.min(asked);
            entries.extend(found.iter().skip(from).take(to - from).copied().cloned());
            if to < found.len() {
                next.insert(name, json!(to.to_string()));
            }
        }
        json!({"viewers": {}, "trackers": trackers, "entries": entries, "errors": self.errors,
            "nextCursors": next, "scopes": scopes})
    }

    /// Does what a write asks, as its tracker would.
    fn write(&mut self, method: &str, asked: &Value) -> Value {
        if method == "issues.create" {
            let project = asked["projectId"].as_str().expect("a project");
            let new = entry(project, 31);
            let answer = json!({"key": "31", "displayKey": "#31", "url": new["url"]});
            self.held.push(with(new, json!({"title": asked["title"]})));
            self.details.insert("#31".into(), open_to_all());
            return answer;
        }
        let label = format!("#{}", asked["key"].as_str().expect("a key"));
        let mut held = self.held.iter_mut();
        let issue = held.find(|issue| issue["displayKey"] == *label);
        let issue = issue.expect("an issue of this server's");
        let detail = self.details.entry(label).or_insert_with(|| json!({}));
        match method {
            "issues.comment" => {
                let count = issue["commentCount"].as_u64().unwrap_or(0) + 1;
                issue["commentCount"] = json!(count);
                let body = asked["body"].as_str().expect("the words");
                let new = remark(&format!("new-{count}"), 600, body);
                // GitLab gives the oldest first: the last page is the one of what is new.
                let mut pages = self.pages.values_mut();
                let last = pages.find(|page| page["nextCursor"].is_null());
                let last = last.filter(|_| issue["tracker"] == "gitlab");
                if let Some(page) = last {
                    let by = json!({"author": {"login": "ada"},
                        "createdAt": chrono::Utc::now().to_rfc3339()});
                    let page = page["comments"].as_array_mut().expect("the comments");
                    page.push(with(new, by));
                    return Value::Null;
                }
                match detail["comments"].as_array_mut() {
                    Some(all) => all.push(new),
                    None => detail["comments"] = json!([new]),
                }
            }
            "issues.setState" => {
                let states = detail["states"].as_array().expect("its states");
                let to = states.iter().find(|state| state["name"] == asked["state"]);
                issue["state"] = to.expect("a state of its own").clone();
            }
            "issues.react" => {
                let own = json!([{"content": asked["content"], "viewerHasReacted": true,
                    "count": u64::from(asked["reacted"] == true)}]);
                detail["reactions"] = own;
            }
            _ => {
                for (field, value) in asked.as_object().expect("the fields") {
                    let all = value.as_array().into_iter().flatten();
                    match field.as_str() {
                        "title" => issue["title"] = value.clone(),
                        "body" => detail["body"] = value.clone(),
                        "labels" => issue["labels"] = all.map(|one| json!({"name": one})).collect(),
                        "assignees" => {
                            issue["assignees"] = all.map(|one| json!({"login": one})).collect();
                        }
                        _ => {}
                    }
                }
            }
        }
        Value::Null
    }

    /// What the server says to a request as things are now.
    pub fn answer_to(&mut self, method: &str, asked: &Value) -> Result<Value, String> {
        if let Some(why) = self.refuses.get(method) {
            return Err(why.clone());
        }
        if WRITES.contains(&method) {
            return Ok(self.write(method, asked));
        }
        let is = |issue: &&Value, key: &Value| {
            let places = ["tracker", "host", "scope"];
            places.iter().all(|name| issue[*name] == asked[*name]) && issue["key"] == *key
        };
        let found = |key: &Value| self.held.iter().find(|issue| is(issue, key));
        Ok(match method {
            "issues.list" => self.list(asked),
            "issues.detail" => {
                let issue = found(&asked["key"]).ok_or("Issue not found.")?;
                let more = json!({"writable": true, "capabilities": {}, "states": [],
                    "viewerPermissions": {}, "viewer": "ada", "comments": [], "events": [],
                    "body": format!("What {} is about.", issue["displayKey"].as_str().unwrap())});
                let detail = with(issue.clone(), more);
                let own = self.details.get(issue["displayKey"].as_str().unwrap());
                with(detail, own.cloned().unwrap_or(json!({})))
            }
            "issues.summaries" => {
                let keys = asked["keys"].as_array().expect("the keys");
                let issues = keys.iter().filter_map(found).cloned();
                let issues = issues.map(|mut issue| {
                    let own = issue.as_object_mut().expect("an issue");
                    own.remove("projectId");
                    own.remove("projectTitle");
                    issue
                });
                Value::Array(issues.collect())
            }
            "issues.linkedThreads" => json!({"threads": self.threads}),
            "issues.candidates" => self.candidates.clone(),
            "issues.templates" => self.templates.clone(),
            "issues.comments" => {
                let cursor = asked["cursor"].as_str().expect("a cursor");
                self.pages
                    .get(cursor)
                    .expect("a page of this issue's")
                    .clone()
            }
            _ => panic!("{method} is unknown to the server"),
        })
    }

    /// Answers what was asked, and what the answers make the client ask, until it is quiet.
    pub fn serve(&mut self) {
        for _ in 0..200 {
            let sent = self.sent();
            if sent.is_empty() {
                return;
            }
            for one in sent {
                self.asked.push(one.clone());
                if let Sent::Request(method, key, payload) = one {
                    self.waiting.push((method, key, payload));
                }
            }
            for (method, key, payload) in std::mem::take(&mut self.waiting) {
                if self.slow.contains(&method) {
                    self.waiting.push((method, key, payload));
                    continue;
                }
                let answer = self.answer_to(method, &payload);
                self.answer(&key, answer);
            }
        }
        panic!("the client never stops asking: {:?}", self.asked);
    }

    /// What was on its way arrives, the last asked first when `turned`.
    pub fn arrive(&mut self, turned: bool) {
        self.slow.clear();
        let mut waiting = std::mem::take(&mut self.waiting);
        if turned {
            waiting.reverse();
        }
        for (method, key, payload) in waiting {
            let answer = self.answer_to(method, &payload);
            self.answer(&key, answer);
        }
        self.serve();
    }

    /// What was asked since the last look.
    pub fn asked(&mut self) -> Vec<Sent> {
        self.serve();
        std::mem::take(&mut self.asked)
    }

    /// The requests since the last look, each with what it says.
    pub fn requests(&mut self) -> Vec<(&'static str, Value)> {
        let asked = self.asked().into_iter().filter_map(|one| match one {
            Sent::Request(method, _, payload) => Some((method, payload)),
            _ => None,
        });
        asked.collect()
    }

    /// The writes since the last look: the last part of the method, and what it says besides which
    /// issue it is for, or which repository.
    pub fn writes(&mut self) -> Vec<(&'static str, Value)> {
        let mut writes = self.requests();
        writes.retain(|(method, _)| WRITES.contains(method));
        let writes = writes.into_iter().map(|(method, mut payload)| {
            let own = payload.as_object_mut().expect("the fields");
            for name in ["projectId", "tracker", "host", "scope"] {
                assert!(own.remove(name).is_some_and(|value| value.is_string()));
            }
            assert_eq!(own.remove("key").is_some(), method != "issues.create");
            (method.trim_start_matches("issues."), payload)
        });
        writes.collect()
    }

    /// Presses `words` again, once the press before is too old to be a double click with it.
    pub fn confirm(&mut self, words: &str) {
        self.client.pass(1.0);
        self.client.click(words);
    }

    /// Opens the issue `number` beside the list, by the pointer, with these fields besides those
    /// that let this account do everything to it.
    pub fn open_issue(&mut self, number: u64, detail: Value) {
        let label = format!("#{number}");
        self.details
            .insert(label.clone(), with(open_to_all(), detail));
        self.open_page();
        self.client.click(&label);
        self.serve();
        self.client.steps(2);
        self.asked();
    }

    /// What the last list asked for said, besides how many rows it wants.
    pub fn listed(&mut self) -> Value {
        let requests = self.requests();
        let last = requests.into_iter().rfind(|one| one.0 == "issues.list");
        let (_, mut payload) = last.expect("a list");
        let limit = payload.as_object_mut().and_then(|own| own.remove("limit"));
        assert_eq!(limit, Some(json!(50)));
        payload
    }

    /// What would have opened in the browser since the last look.
    pub fn browsed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.app().prs.browsed)
    }

    pub fn shows(&self, wanted: &str) -> bool {
        self.client.shows(wanted)
    }

    pub fn mentions(&self, part: &str) -> bool {
        self.client.mentions(part)
    }

    /// Rests the pointer at `at` until what it says there shows.
    pub fn hover(&mut self, at: Pos2) {
        self.client.harness.event(egui::Event::PointerMoved(at));
        self.client.steps(2);
        self.client.pass(1.0);
    }

    /// Where the words `wanted` are, once nothing moves them any more.
    pub fn at_rest(&mut self, wanted: &str) -> Rect {
        let mut last = None;
        for _ in 0..200 {
            let texts = self.client.texts();
            let place = texts.iter().find(|one| one.0 == wanted).map(|one| one.1);
            if let Some(place) = place.filter(|_| place == last) {
                return place;
            }
            last = place;
            self.client.steps(1);
        }
        panic!("{wanted} is never at rest: {:?}", self.client.texts());
    }

    /// What stands in the field called `name`.
    pub fn typed(&self, name: &str) -> String {
        let field = self.client.named(name);
        field.accesskit_node().value().expect("a field")
    }

    /// Whether the button named `name` takes a press.
    pub fn takes(&self, name: &str) -> bool {
        !self.client.named(name).accesskit_node().is_disabled()
    }

    /// The numbers of the rows on screen, from the top down.
    pub fn rows(&self) -> Vec<String> {
        let mut rows: Vec<_> = self.client.texts();
        rows.retain(|(text, _)| {
            let digits = text.strip_prefix('#');
            digits.is_some_and(|digits| digits.parse::<u64>().is_ok())
        });
        rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        rows.into_iter().map(|(text, _)| text).collect()
    }

    /// How long nothing is drawn once nothing happens, no field having the keyboard: its cursor
    /// blinks.
    pub fn rest(&mut self) -> std::time::Duration {
        self.client.harness.ctx.memory_mut(|memory| {
            if let Some(field) = memory.focused() {
                memory.surrender_focus(field);
            }
        });
        self.client.rest()
    }

    /// Whether something on screen is called `name`, once or more.
    pub fn has(&self, name: &str) -> bool {
        self.client.harness.query_all_by_label(name).count() > 0
    }

    /// What a screen reader says of what has the keyboard: a control's name, or a text itself.
    pub fn focused(&self) -> Option<String> {
        let mut found = self.client.harness.query_all_by(|node| node.is_focused());
        let node = found.next()?.accesskit_node();
        node.label().or_else(|| node.value())
    }

    /// Goes to the control named `name` with the keyboard alone.
    pub fn reach(&mut self, name: &str) {
        let mut seen = Vec::new();
        for _ in 0..200 {
            self.client.press(Key::Tab);
            self.client.steps(1);
            let focused = self.focused().unwrap_or_default();
            if focused == name {
                self.client.ring();
                return;
            }
            seen.push(focused);
        }
        panic!("no Tab leads to {name}: {seen:?}");
    }

    /// Goes there, and presses Enter.
    pub fn enter_on(&mut self, name: &str) {
        self.reach(name);
        self.client.press(Key::Enter);
    }
}

/// Whether a tracker finds an issue for what was asked.
fn matches(issue: &Value, asked: &Value) -> bool {
    let state = asked["state"].as_str().expect("a state");
    let title = issue["title"].as_str().unwrap_or_default().to_lowercase();
    let query = asked["query"].as_str().unwrap_or_default().to_lowercase();
    let named = |list: &str, field: &str, name: &Value| {
        let list = issue[list].as_array().expect("a list");
        list.iter().any(|one| one[field] == *name)
    };
    let mut labels = asked["labels"].as_array().into_iter().flatten();
    (state == "all" || issue["state"]["category"] == state)
        && title.contains(&query)
        && labels.all(|label| named("labels", "name", label))
        && (asked["assignee"].is_null() || named("assignees", "login", &asked["assignee"]))
}
