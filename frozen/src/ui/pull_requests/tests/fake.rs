//! The client before a server whose forge holds what a test says, at the protocol's level: it
//! answers the reads of pull requests as T3's does for GitHub, GitLab and Forgejo.

use std::collections::HashMap;

use eframe::egui::{self, Key, Vec2};
use serde_json::{Value, json};

use crate::app::{App, PanelTab};
use crate::ui::settings_parts::testing::{Client, Sent};

/// The favicons are the process's: a project of another test's name would ask for them over and over.
pub const PROJECT: &str = "engine";

/// A forge, as an address and a project of its repository name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    GitHub,
    GitLab,
    Forgejo,
}

impl Kind {
    pub fn provider(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Forgejo => "forgejo",
        }
    }

    pub fn host(self) -> &'static str {
        match self {
            Self::GitHub => "github.com",
            Self::GitLab => "gitlab.example",
            Self::Forgejo => "git.example:3000",
        }
    }

    pub fn url(self, number: u64) -> String {
        let way = match self {
            Self::GitHub => "pull",
            Self::GitLab => "-/merge_requests",
            Self::Forgejo => "pulls",
        };
        format!("https://{}/ada/engine/{way}/{number}", self.host())
    }

    fn project(self) -> Value {
        let host = self.host();
        json!({"id": PROJECT, "title": "Engine", "workspaceRoot": "/fixture/engine",
            "repositoryIdentity": {"provider": self.provider(),
                "canonicalKey": format!("{host}/ada/engine"),
                "displayName": "ada/engine", "owner": "ada", "name": "engine",
                "locator": {"remoteUrl": format!("https://{host}/ada/engine.git")}}})
    }

    /// What it says of one that is open, green and ready.
    pub fn detail(self, number: u64) -> Value {
        json!({
            "projectId": PROJECT, "provider": self.provider(), "repository": "ada/engine",
            "number": number, "title": format!("Turn the mill {number}"),
            "body": format!("What it does, for {number}."), "state": "open", "isDraft": false,
            "url": self.url(number), "author": {"login": "ada", "name": "Ada"},
            "headBranch": format!("mill-{number}"), "baseBranch": "main",
            "mergeability": "mergeable", "createdAt": "2026-12-01T10:00:00Z",
            "updatedAt": "2026-12-02T10:00:00Z", "additions": 30, "deletions": 4,
            "changedFiles": 2, "checks": [{"name": "build", "status": "success",
                "url": "https://ci.example/build"}],
            "observedAt": 100.0, "capabilities": {"labels": true},
        })
    }

    pub fn activity(self, number: u64) -> Value {
        json!({"comments": [
                comment("first", "bob", "08:00", &format!("A word about {number}")),
                comment("second", "eve", "09:00", "Another word"),
            ],
            "commentCount": 2, "commentsTruncated": false, "reviewThreads": [],
            "commits": [{"oid": "abcdef0123456789", "messageHeadline": "Turn it",
                "committedDate": "2026-12-01T12:00:00Z", "additions": 30, "deletions": 4,
                "authors": [{"login": "ada"}]}],
            "reactions": []})
    }
}

pub fn comment(id: &str, by: &str, at: &str, body: &str) -> Value {
    json!({"id": id, "kind": "comment", "author": {"login": by}, "body": body,
        "createdAt": format!("2026-12-02T{at}:00Z"), "url": null, "path": null,
        "reviewState": null})
}

pub fn with(mut value: Value, changes: Value) -> Value {
    for (key, change) in changes.as_object().expect("the changes") {
        value[key] = change.clone();
    }
    value
}

/// What T3's next server can do, and the one in daily use, which tells no links of threads.
pub fn capabilities() -> Value {
    json!({"pullRequests": true, "pullRequestChecks": true, "threadPullRequests": true,
        "linkedThreadRefreshes": true})
}

pub struct Forge {
    pub client: Client,
    pub kind: Kind,
    /// What the forge has under each number: the detail, then the activity.
    pub held: HashMap<u64, (Value, Value)>,
    /// What each method is refused with.
    pub refuses: HashMap<&'static str, String>,
    /// Methods whose answers stay on their way.
    pub slow: Vec<&'static str>,
    /// Those on their way: the method, the key and what was asked.
    pub waiting: Vec<(&'static str, String, Value)>,
    /// What was asked since the last look.
    asked: Vec<Sent>,
}

impl Forge {
    pub fn new(kind: Kind, size: Vec2) -> Self {
        Self::with(kind, size, capabilities(), json!({}))
    }

    /// With one thread open, of `thread`'s fields besides its own.
    pub fn with(kind: Kind, size: Vec2, capabilities: Value, thread: Value) -> Self {
        let mut client = Client::new("pull-request", size, None);
        let at = "2026-12-01T10:00:00.000Z";
        let other = json!({"id": "other", "projectId": PROJECT, "title": "Another thread",
            "createdAt": at, "updatedAt": at, "latestUserMessageAt": at, "branch": "main",
            "modelSelection": {"instanceId": "codex", "model": "gpt-5"}});
        let own = with(
            other.clone(),
            json!({"id": "t", "title": "Mend the mill", "branch": "mill-12"}),
        );
        let config = json!({"type": "snapshot", "config": {
            "settings": {"enableProviderUpdateChecks": false}, "providers": [],
            "environment": {"environmentId": "e", "label": "Workshop",
                "capabilities": capabilities}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [kind.project()], "threads": [with(own, thread), other]}});
        let app = client.app();
        app.load_offline(&config, &shell).expect("the shell loads");
        app.select_thread(Some("t".into()));
        client.steps(3);
        client.sent();
        let held = [12, 13].map(|n| (n, (kind.detail(n), kind.activity(n))));
        Self {
            client,
            kind,
            held: held.into(),
            refuses: HashMap::new(),
            slow: Vec::new(),
            waiting: Vec::new(),
            asked: Vec::new(),
        }
    }

    pub fn app(&mut self) -> &mut App {
        self.client.app()
    }

    fn answer_to(&self, method: &str, asked: &Value) -> Result<Value, String> {
        if let Some(why) = self.refuses.get(method) {
            return Err(why.clone());
        }
        if method == "pullRequests.list" {
            let mut entries: Vec<&Value> = self.held.values().map(|(detail, _)| detail).collect();
            entries.sort_by_key(|detail| detail["number"].as_u64());
            let host = self.kind.host();
            let entries: Vec<Value> = entries
                .into_iter()
                .map(|detail| with(detail.clone(), json!({"host": host})))
                .collect();
            return Ok(
                json!({"entries": entries, "viewers": {host: "ada"}, "truncated": false,
                "providers": [self.kind.provider()]}),
            );
        }
        if method == "pullRequests.invalidate" {
            return Ok(json!({}));
        }
        let number = asked["number"].as_u64().unwrap_or_default();
        let place = (&asked["repository"], &asked["host"], &asked["projectId"]);
        assert_eq!(
            place,
            (
                &json!("ada/engine"),
                &json!(self.kind.host()),
                &json!(PROJECT)
            ),
            "{method}"
        );
        let Some((detail, activity)) = self.held.get(&number) else {
            return Err("Pull request not found.".to_owned());
        };
        Ok(match method {
            "pullRequests.detail" => detail.clone(),
            "pullRequests.activity" => activity.clone(),
            "pullRequests.checks" => {
                json!({"checks": detail["checks"], "observedAt": detail["observedAt"]})
            }
            "pullRequests.linkedThreads" => {
                json!({"threads": [{"id": "other", "title": "Another thread"}]})
            }
            "pullRequests.changeBreakdown" => {
                json!({"code": {"additions": 20, "deletions": 1},
                    "tests": {"additions": 10, "deletions": 3}})
            }
            _ => panic!("{method} writes, or is unknown to the forge"),
        })
    }

    /// Answers what was asked, and what the answers make the client ask, until it is quiet.
    pub fn serve(&mut self) {
        for _ in 0..20 {
            let sent = self.client.sent();
            if sent.is_empty() {
                return;
            }
            for one in sent {
                self.asked.push(one.clone());
                if let Sent::Request(method, key, payload) = one {
                    self.waiting.push((method, key, payload));
                }
            }
            let waiting = std::mem::take(&mut self.waiting);
            for (method, key, payload) in waiting {
                if self.slow.contains(&method) {
                    self.waiting.push((method, key, payload));
                    continue;
                }
                self.reply(method, &key, &payload);
            }
        }
        panic!("the client never stops asking: {:?}", self.asked);
    }

    pub fn reply(&mut self, method: &str, key: &str, payload: &Value) {
        match self.answer_to(method, payload) {
            Ok(value) => self.client.answer(key, Ok(value)),
            Err(why) => self.client.answer(key, Err(&why)),
        }
    }

    /// What was on its way arrives, the last asked first when `turned`.
    pub fn arrive(&mut self, turned: bool) {
        self.slow.clear();
        let mut waiting = std::mem::take(&mut self.waiting);
        if turned {
            waiting.reverse();
        }
        for (method, key, payload) in waiting {
            self.reply(method, &key, &payload);
        }
    }

    /// What was asked since the last look.
    pub fn asked(&mut self) -> Vec<Sent> {
        self.serve();
        std::mem::take(&mut self.asked)
    }

    /// The methods of the reads since the last look, each with the number it is about.
    pub fn reads(&mut self) -> Vec<(&'static str, u64)> {
        let asked = self.asked().into_iter().filter_map(|one| match one {
            Sent::Request(method, _, payload) => {
                let method = method.strip_prefix("pullRequests.").expect("a read");
                Some((method, payload["number"].as_u64().unwrap_or_default()))
            }
            _ => None,
        });
        asked.collect()
    }

    /// Opens one in a tab, as a link does.
    pub fn open(&mut self, number: u64) {
        let url = self.kind.url(number);
        self.app().open_pull_request_at(&url, false);
        self.client.steps(3);
        self.serve();
        self.client.steps(2);
    }

    /// What would have opened in the browser since the last look.
    pub fn browsed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.app().prs.browsed)
    }

    /// The numbers of the tabs of the open thread's panel, and the active one.
    pub fn tabs(&self) -> (Vec<u64>, Option<u64>) {
        let panel = self.client.harness.state().panel();
        let number = |tab: &PanelTab| match tab {
            PanelTab::PullRequest(opened) => Some(opened.reference.number),
            _ => None,
        };
        (
            panel.tabs.iter().filter_map(number).collect(),
            panel.active_tab().filter(|_| panel.open).and_then(number),
        )
    }

    pub fn shows(&self, wanted: &str) -> bool {
        self.client.shows(wanted)
    }

    /// Whether a screen reader is told `words` somewhere.
    pub fn said(&self, words: &str) -> bool {
        use egui_kittest::kittest::Queryable;
        let harness = &self.client.harness;
        let mut found = harness.query_all_by(|node| node.value().as_deref() == Some(words));
        found.next().is_some()
    }

    pub fn mentions(&self, part: &str) -> bool {
        self.client.mentions(part)
    }

    pub fn focus(&mut self, focused: bool) {
        self.client.harness.input_mut().focused = focused;
        let event = egui::Event::WindowFocused(focused);
        self.client.harness.event(event);
        self.client.steps(2);
    }

    /// Goes to the control named `name` with the keyboard alone, and presses Enter.
    pub fn enter_on(&mut self, name: &str) {
        self.reach(name);
        self.client.press(Key::Enter);
    }

    /// What a screen reader says of what has the keyboard: a control's name, or a text itself.
    pub fn focused(&self) -> String {
        use egui_kittest::kittest::{NodeT, Queryable};
        let harness = &self.client.harness;
        let mut found = harness.query_all_by(|node| node.is_focused());
        let name = found.next().and_then(|node| {
            let node = node.accesskit_node();
            node.label().or_else(|| node.value())
        });
        name.unwrap_or_default()
    }

    pub fn reach(&mut self, name: &str) {
        let mut seen = Vec::new();
        for _ in 0..200 {
            self.client.press(Key::Tab);
            self.client.steps(1);
            let focused = self.focused();
            if focused == name {
                self.client.ring();
                return;
            }
            seen.push(focused);
        }
        panic!("no Tab leads to {name}: {seen:?}");
    }
}
