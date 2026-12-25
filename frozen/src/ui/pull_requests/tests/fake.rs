//! The client before a server whose forge holds what a test says, at the protocol's level: it
//! answers the reads of pull requests as T3's does for GitHub, GitLab and Forgejo, and does the
//! writes of one that its account may act on (`Kind::own`).

use std::collections::HashMap;

use eframe::egui::{self, Key, Vec2};
use pluto_core::pull_requests::Reference;
use serde_json::{Value, json};

use crate::app::{App, PanelTab};
use crate::ui::settings_parts::testing::{Client, Sent};

/// The favicons are the process's: a project of another test's name would ask for them over and over.
pub const PROJECT: &str = "engine";

/// The commit that the ones an account may act on are at.
pub const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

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

    /// The same for an account that may do everything the forge can: the `CAPABILITIES` of
    /// `GitHubPullRequestProvider.ts`, `GitLabPullRequestProvider.ts` and
    /// `ForgejoPullRequestProvider.ts`, and the `changeRequestActions` of their definitions.
    pub fn own(self, number: u64) -> Value {
        let (github, forgejo) = (self == Self::GitHub, self == Self::Forgejo);
        let mut actions = vec!["merge", "close", "reopen", "update-branch"];
        actions.extend(["enable-auto-merge", "disable-auto-merge"]);
        if !forgejo {
            actions.extend(["ready", "draft", "revert", "delete-branch"]);
        }
        if github {
            actions.push("approve-workflows");
        }
        let methods = match forgejo {
            true => json!(["merge", "squash", "rebase", "fast-forward"]),
            false => json!(["merge", "squash", "rebase"]),
        };
        // GitLab has nothing that merges the base into the branch.
        let updates = match self {
            Self::GitLab => json!(["rebase"]),
            _ => json!(["merge", "rebase"]),
        };
        let verdicts = json!(["comment", "approve", "request-changes"]);
        with(
            self.detail(number),
            json!({
                "headSha": SHA, "viewer": "ada", "autoMergeEnabled": false,
                "mergeCapabilities": {"merge": true, "squash": true, "rebase": true,
                    "fast-forward": forgejo},
                "maintainerCanModify": false,
                "capabilities": {"actions": actions, "comment": true, "labels": true,
                    "mergeMethods": methods, "updateMethods": updates, "deleteBranch": !forgejo,
                    "reactions": true, "stacks": github, "stackActions": github,
                    "review": {"reply": !forgejo, "resolve": !forgejo, "verdicts": verdicts},
                    "reviewers": {"request": true, "listCandidates": true,
                        "searchCandidates": !forgejo},
                    "edit": {"changeRequest": true, "maintainerEdits": !forgejo}},
                "viewerPermissions": {"actions": actions, "comment": true, "resolve": !forgejo,
                    "verdicts": verdicts, "requestReviewers": true, "labels": true,
                    "updateMethods": updates, "maintainerEdits": !forgejo,
                    "editChangeRequest": true},
            }),
        )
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

    /// A server that ties a merge and a review to the commit that was read, and number 12, which
    /// its account may act on.
    pub fn acting(kind: Kind, size: Vec2) -> Self {
        let mut forge = Self::new(kind, size);
        forge.serves("0.1.17");
        forge.held.insert(12, (kind.own(12), kind.activity(12)));
        forge
    }

    /// The server says that it is of this version.
    pub fn serves(&mut self, version: &str) {
        self.app().state.config["environment"]["serverVersion"] = json!(version);
        self.client.steps(2);
    }

    /// What the forge holds of number 12 changes, as if somebody did it there.
    pub fn change(&mut self, changes: Value) {
        let (detail, _) = self.held.get_mut(&12).expect("number 12");
        *detail = with(detail.take(), changes);
    }

    /// The page reads number 12 again, as it does by itself after a while.
    pub fn read_again(&mut self) {
        let host = Some(self.kind.host());
        let reference = Reference::new(PROJECT, host, "ada/engine", 12);
        self.app().prs.cache.written(&reference);
        self.client.steps(2);
        self.serve();
        self.client.steps(2);
    }

    /// The second press of what takes two, which a double click does not make.
    pub fn confirm(&mut self, words: &str) {
        self.client.pass(0.4);
        self.client.click(words);
    }

    /// Does a write as T3's server and the forge do; `None` when `method` reads.
    fn perform(&mut self, method: &str, asked: &Value) -> Option<Result<Value, String>> {
        let number = asked["number"].as_u64()?;
        let action = asked["action"].as_str().unwrap_or_default();
        let head = self.held.get(&number)?.0["headSha"].clone();
        let expected = &asked["expectedHeadSha"];
        if !expected.is_null() && *expected != head {
            // `pinnedHead` of `PullRequestService.ts`.
            let (now, then) = (head.as_str()?, expected.as_str()?);
            return Some(Err(format!(
                "The head is now {now}, not {then}. Review the new commits first."
            )));
        }
        let (detail, activity) = self.held.get_mut(&number)?;
        let said =
            |body: &Value, id: &str| comment(id, "ada", "12:00", body.as_str().expect("words"));
        match (method, action) {
            ("pullRequests.runAction", _) => {
                *detail = with(
                    detail.take(),
                    match action {
                        "merge" => json!({"state": "merged", "mergedAt": "2026-12-03T10:00:00Z"}),
                        "close" => json!({"state": "closed"}),
                        "reopen" => json!({"state": "open"}),
                        "ready" => json!({"isDraft": false}),
                        "draft" => json!({"isDraft": true}),
                        "enable-auto-merge" => json!({"autoMergeEnabled": true,
                            "autoMergeMethod": asked["mergeMethod"]}),
                        "disable-auto-merge" => json!({"autoMergeEnabled": false}),
                        "update-branch" => json!({"baseComparison": "ahead", "behindBy": 0,
                            "headSha": "fedcba9876543210"}),
                        "approve-workflows" => json!({"workflowApprovalsRequired": 0}),
                        "delete-branch" | "revert" => json!({}),
                        other => panic!("{other} is no action"),
                    },
                );
            }
            ("pullRequests.comment", _) => {
                let comments = activity["comments"].as_array_mut().expect("the comments");
                let id = format!("own-{}", comments.len());
                comments.push(said(&asked["body"], &id));
                activity["commentCount"] = json!(comments.len());
            }
            ("pullRequests.replyToThread", _) => {
                let threads = activity["reviewThreads"]
                    .as_array_mut()
                    .expect("the threads");
                let own = threads
                    .iter_mut()
                    .find(|one| one["id"] == asked["threadId"]);
                let comments = own.expect("the thread")["comments"].as_array_mut();
                comments
                    .expect("its comments")
                    .push(said(&asked["body"], "answer"));
            }
            ("pullRequests.setThreadResolution", _) => {
                let threads = activity["reviewThreads"]
                    .as_array_mut()
                    .expect("the threads");
                let own = threads
                    .iter_mut()
                    .find(|one| one["id"] == asked["threadId"]);
                own.expect("the thread")["isResolved"] = asked["resolved"].clone();
            }
            ("pullRequests.update", _) => {
                for (sent, held) in [
                    ("title", "title"),
                    ("body", "body"),
                    ("maintainerCanModify", "maintainerCanModify"),
                ] {
                    if !asked[sent].is_null() {
                        detail[held] = asked[sent].clone();
                    }
                }
            }
            (
                "pullRequests.submitReview"
                | "pullRequests.setReaction"
                | "pullRequests.requestReviewers"
                | "pullRequests.setLabels",
                _,
            ) => {}
            _ => return None,
        }
        // The server answers a write with nothing.
        Some(Ok(Value::Null))
    }

    /// What was written since the last look: the method, and what it says besides which pull
    /// request it is for.
    pub fn writes(&mut self) -> Vec<(&'static str, Value)> {
        const READS: [&str; 10] = [
            "list",
            "detail",
            "activity",
            "checks",
            "invalidate",
            "linkedThreads",
            "changeBreakdown",
            "stack",
            "reviewerCandidates",
            "labelCandidates",
        ];
        let asked = self.asked().into_iter().filter_map(|one| match one {
            Sent::Request(method, _, mut payload) => {
                let method = method
                    .strip_prefix("pullRequests.")
                    .expect("a pull request's");
                let own = payload.as_object_mut().expect("a payload");
                for place in ["projectId", "host", "repository", "number"] {
                    own.remove(place);
                }
                (!READS.contains(&method)).then_some((method, payload))
            }
            _ => None,
        });
        asked.collect()
    }

    fn answer_to(&mut self, method: &str, asked: &Value) -> Result<Value, String> {
        if let Some(why) = self.refuses.get(method) {
            return Err(why.clone());
        }
        if let Some(done) = self.perform(method, asked) {
            return done;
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
            "pullRequests.stack" => detail["stack"].clone(),
            "pullRequests.reviewerCandidates" => {
                let query = asked["query"].as_str().unwrap_or_default();
                let all = [
                    ("u-zoe", "user", "zoe", true),
                    ("u-bob", "user", "bob", false),
                    ("t-mill", "team", "millers", false),
                    ("u-far", "user", "faraday", false),
                ];
                // The last one is only found by whoever looks for it.
                let sent = all.iter().filter(|(.., login, _)| match query {
                    "" => *login != "faraday",
                    query => login.contains(query),
                });
                let sent = sent.map(|(id, kind, login, requested)| {
                    json!({"id": id, "kind": kind, "login": login, "isRequested": requested})
                });
                json!({"candidates": sent.collect::<Vec<Value>>(), "truncated": query.is_empty()})
            }
            "pullRequests.labelCandidates" => json!({"candidates": [
                {"name": "mill", "color": "0e8a16", "isApplied": true},
                {"name": "wind", "color": "d93f0b", "isApplied": false},
                {"name": "sails", "isApplied": false}], "truncated": false}),
            _ => panic!("{method} is unknown to the forge"),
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
