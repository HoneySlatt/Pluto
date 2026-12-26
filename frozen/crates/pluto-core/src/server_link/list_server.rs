//! A server on this computer that gives its list of threads as T3's does (`ws.ts`,
//! `subscribeOrchestrationV2Shell`; `ShellStream.ts`): whole or trimmed, and from where a client was.

use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::Message;

/// `NEWEST_SETTLED_KEPT`.
pub(super) const NEWEST_SETTLED: usize = 25;

pub(super) struct Host {
    /// The configuration that it tells, `environment` included.
    pub config: Value,
    pub threads: Vec<Value>,
    pub sequence: u64,
    /// The threads that changed, each with the sequence of its change.
    changes: Vec<(u64, String)>,
    /// It no longer holds the changes made up to here.
    pub pruned: u64,
    /// The `subscribeShell` inputs that came.
    pub asked: Vec<Value>,
    /// What left on the wire.
    pub bytes: usize,
    /// The time it took to make its lists: not the client's.
    pub took: Duration,
    /// Counts the times it cut its clients.
    cuts: usize,
}

/// A thread as T3 gives it, `n` minutes before noon; settled unless it is one of the first `open`.
pub(super) fn thread(n: usize, open: usize) -> Value {
    let hours = n / 60;
    let day = 26 - (hours / 24) % 25;
    let month = 12 - hours / 24 / 25;
    let at = format!(
        "2026-{month:02}-{day:02}T{:02}:{:02}:00.000Z",
        23 - hours % 24,
        59 - n % 60
    );
    let settled = n >= open;
    let run = format!("run-{n:06}-6f1b2c3d4e5f60718293a4b5c6d7e8f9");
    let mut thread = json!({"createdBy": "user", "creationSource": "desktop",
        "id": format!("thread-{n:06}"), "projectId": format!("project-{}", n % 12),
        "title": format!("Synthetic thread {n}: tidy the parser and its tests"),
        "providerInstanceId": "codex",
        "modelSelection": {"instanceId": "codex", "model": "gpt-synthetic",
            "options": [{"id": "reasoningEffort", "value": "high"}]},
        "runtimeMode": "full-access", "interactionMode": "default",
        "branch": format!("pluto/synthetic-{n:06}"),
        "worktreePath": format!("/fixture/worktrees/project-{}/pluto-{n:06}", n % 12),
        "pullRequests": [], "linkedPullRequest": null, "branchPullRequest": null, "issues": [],
        "lineage": {"rootThreadId": format!("thread-{n:06}"), "parentThreadId": null,
            "relationshipToParent": null},
        "forkedFrom": null, "activeProviderThreadId": format!("provider-{n:06}"),
        "latestVisibleMessage": {"id": format!("message-{n:06}"), "role": "assistant",
            "text": "Done: the parser reads both forms now, and its tests cover the empty file.",
            "updatedAt": at},
        "latestUserMessageAt": at, "latestUserAuthoredMessageAt": at,
        "hasActionableProposedPlan": false, "pendingBackgroundTasks": [],
        "providerInstanceHistory": ["codex"], "goal": null});
    let state = json!({"latestRunId": run, "latestRunRequestedAt": at, "latestRunStartedAt": at,
        "latestRunCompletedAt": at, "activeRunId": null, "activityRunStartedAt": null,
        "activityRunStatus": null, "status": "completed", "lastError": null,
        "lastErrorClass": null, "usageLimitResetAt": null, "pendingRuntimeRequest": null,
        "itemCount": 42,
        "visibleItemCount": 30, "createdAt": at, "updatedAt": at, "archivedAt": null,
        "settledOverride": settled.then_some("settled"), "settledAt": settled.then_some(&at),
        "unsettledAt": null, "snoozedUntil": null, "snoozedAt": null, "pinnedAt": null,
        "tags": [], "group": null, "lastVisitedAt": at, "deletedAt": null});
    for (field, value) in state.as_object().expect("fields") {
        thread[field] = value.clone();
    }
    thread
}

fn is_subagent(thread: &Value) -> bool {
    thread["lineage"]["relationshipToParent"] == "subagent"
}

impl Host {
    fn new(threads: Vec<Value>) -> Self {
        Self {
            config: json!({"environment": {"environmentId": "home", "serverVersion": "0.1.17",
                "databaseMigration": 7, "orchestrationProtocolVersion": 2},
                "shellThreadFamilies": true, "shellOlderSettled": true}),
            threads,
            sequence: 100,
            changes: Vec::new(),
            pruned: 0,
            asked: Vec::new(),
            bytes: 0,
            took: Duration::ZERO,
            cuts: 0,
        }
    }

    /// Changes the thread `id`, or removes it.
    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut Value) -> bool) {
        self.sequence += 1;
        self.changes.push((self.sequence, id.to_owned()));
        let at = self.threads.iter().position(|thread| thread["id"] == id);
        let at = at.expect("a thread of the server");
        if !change(&mut self.threads[at]) {
            self.threads.remove(at);
        }
    }

    /// Ends every connection.
    pub fn cut(&mut self) {
        self.cuts += 1;
    }

    fn snapshot(&self, input: &Value) -> Value {
        let mut settled: Vec<&str> = self
            .threads
            .iter()
            .filter(|thread| !is_subagent(thread))
            .filter_map(|thread| thread["settledAt"].as_str())
            .collect();
        settled.sort_unstable();
        let cut = settled.iter().rev().take(NEWEST_SETTLED).next_back();
        let cut = cut.copied().unwrap_or("2026-12-26T12:00:00.000Z");
        let old = |thread: &Value| {
            let at = thread["settledAt"].as_str();
            !is_subagent(thread) && at.is_some_and(|at| at < cut)
        };
        let families = input["omitIdleSubagents"] == true;
        let trimmed = input["omitOlderSettled"] == true;
        let threads = self.threads.iter();
        let kept: Vec<&Value> = threads
            .filter(|thread| !(families && is_subagent(thread) && thread["activeRunId"].is_null()))
            .filter(|thread| !(trimmed && old(thread)))
            .collect();
        let projects: Vec<Value> = (0..12)
            .map(|n| {
                json!({"id": format!("project-{n}"), "title": format!("Project {n}"),
                    "workspaceRoot": format!("/fixture/project-{n}")})
            })
            .collect();
        let mut snapshot = json!({"schemaVersion": 1, "snapshotSequence": self.sequence,
            "projects": projects, "threads": kept, "archivedThreads": []});
        if trimmed {
            let count = |project: &Value| {
                let of_it = |thread: &&Value| thread["projectId"] == project["id"] && old(thread);
                self.threads.iter().filter(of_it).count()
            };
            let counts = projects.iter().map(|project| (project, count(project)));
            let counts: Vec<Value> = counts
                .filter(|(_, count)| *count > 0)
                .map(|(project, count)| json!({"projectId": project["id"], "count": count}))
                .collect();
            snapshot["olderSettled"] =
                json!({"before": cut, "asOfSequence": self.sequence, "counts": counts});
        }
        json!({"kind": "snapshot", "snapshot": snapshot})
    }

    /// What `subscribeShell` says at first.
    fn listing(&self, input: &Value) -> Vec<Value> {
        let marker = input["requestCompletionMarker"] == true;
        let after = input["afterSequence"].as_u64();
        let after = after.filter(|after| (self.pruned..=self.sequence).contains(after));
        let Some(after) = after else {
            let mut items = vec![self.snapshot(input)];
            items.extend(marker.then(|| json!({"kind": "synchronized"})));
            return items;
        };
        let mut items = vec![
            json!({"kind": "snapshot", "resolvedRepositoryIdentityRoots": [],
            "snapshot": {"schemaVersion": 1, "snapshotSequence": self.sequence, "projects": [],
                "threads": [], "archivedThreads": []}}),
        ];
        for (at, (sequence, id)) in self.changes.iter().enumerate() {
            // Its last change alone.
            if *sequence <= after || self.changes[at + 1..].iter().any(|(_, later)| later == id) {
                continue;
            }
            let thread = self
                .threads
                .iter()
                .find(|thread| thread["id"] == id.as_str());
            items.push(match thread {
                Some(thread) => json!({"kind": "thread.updated", "sequence": sequence,
                    "location": "active", "thread": thread}),
                None => json!({"kind": "thread.removed", "sequence": sequence, "threadId": id}),
            });
        }
        let through = self.sequence;
        items.extend(marker.then(|| json!({"kind": "synchronized", "throughSequence": through})));
        items
    }
}

/// The server's side, that the test looks at and changes while it serves.
#[derive(Clone)]
pub(super) struct Server(Arc<Mutex<Host>>);

impl Server {
    /// A server of these threads, and its address.
    pub fn of(threads: Vec<Value>) -> (Self, SocketAddr) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("an address");
        let server = Self(Arc::new(Mutex::new(Host::new(threads))));
        let host = server.clone();
        std::thread::spawn(move || {
            loop {
                host.serve(&listener);
            }
        });
        (server, address)
    }

    pub fn host(&self) -> MutexGuard<'_, Host> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Serves one client until it leaves, or is cut.
    fn serve(&self, listener: &TcpListener) {
        let (tcp, _) = listener.accept().expect("the client");
        let mut socket = tungstenite::accept(tcp).expect("a handshake");
        // Between two reads, it looks whether it is to cut.
        let glance = Some(std::time::Duration::from_millis(5));
        let timeout = socket.get_ref().set_read_timeout(glance);
        timeout.expect("a timeout");
        let cuts = self.host().cuts;
        while self.host().cuts == cuts {
            let text = match socket.read() {
                Ok(Message::Text(text)) => text,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(_) => return,
            };
            let frame: Value = serde_json::from_str(&text).expect("JSON");
            let began = Instant::now();
            let values = match frame["tag"].as_str() {
                Some("subscribeServerConfig") => {
                    let config = &self.host().config;
                    vec![json!({"type": "snapshot", "config": config})]
                }
                Some("orchestration.subscribeShell") => {
                    let mut host = self.host();
                    host.asked.push(frame["payload"].clone());
                    host.listing(&frame["payload"])
                }
                _ => continue,
            };
            let chunk = json!({"_tag": "Chunk", "requestId": frame["id"], "values": values});
            let chunk = chunk.to_string();
            let mut host = self.host();
            host.bytes += chunk.len();
            host.took += began.elapsed();
            drop(host);
            if socket.send(Message::Text(chunk.into())).is_err() {
                return;
            }
        }
    }
}
