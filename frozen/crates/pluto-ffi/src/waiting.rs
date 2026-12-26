//! What waits for the owner (`pluto_core::waiting_list`), above both places, Chat and Code.

use pluto_core::spaces::Space;
use pluto_core::timeline::parse_time;
use pluto_core::waiting_list::{self, Ask};

use crate::badge::{Badge, badge};
use crate::times::{chat_time, relative_time};
use crate::{App, Core};

/// What a row asks for, for its colour and its mark.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Enum)]
pub enum WaitKind {
    Approval,
    Answer,
    Limit,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct WaitingRow {
    /// The thread that asks: what it asks is at the end of its page.
    pub thread: String,
    pub kind: WaitKind,
    /// "Command approval", "Question"…
    pub asks: String,
    /// The conversation that it is about.
    pub title: String,
    /// The subagent of that conversation that asks, when one does.
    pub subagent: Option<String>,
    /// None for a chat.
    pub project: Option<Badge>,
    /// "5m"; empty when the server does not say.
    pub since: String,
}

fn rows(app: &App) -> Vec<WaitingRow> {
    let s = &app.session;
    let now = chrono::Utc::now();
    let threads = &s.state.threads;
    let mut rows = Vec::new();
    for asked in waiting_list::rows(threads) {
        let conversation = waiting_list::conversation(threads, asked.thread);
        let space = s.space(conversation);
        // One on the computer: opened here, it would be deleted once left.
        if space == Space::Temporary {
            continue;
        }
        let kind = match asked.ask {
            Ask::Approval(_) => WaitKind::Approval,
            Ask::Question | Ask::OfTheUser | Ask::ToDo(_) => WaitKind::Answer,
            Ask::Limit(_) => WaitKind::Limit,
        };
        let asks = match asked.ask {
            Ask::Limit(Some(until)) if parse_time(until).is_some_and(|until| until <= now) => {
                "The usage limit is over: it can go on".to_owned()
            }
            Ask::Limit(Some(until)) => {
                let format = s.prefs.get("timestampFormat").as_str().unwrap_or("locale");
                let until = chat_time(until, now, format, app.clock_24h);
                format!("{}, until {until}", asked.ask.words())
            }
            ask => ask.words().to_owned(),
        };
        let project = s.state.project(&conversation.project_id);
        rows.push(WaitingRow {
            thread: asked.thread.id.clone(),
            kind,
            asks,
            title: conversation.title.clone(),
            subagent: (conversation.id != asked.thread.id).then(|| asked.thread.title.clone()),
            project: project.filter(|_| !space.is_chat()).map(badge),
            since: asked
                .since
                .map_or_else(String::new, |since| relative_time(since, now)),
        });
    }
    rows
}

#[uniffi::export]
impl Core {
    /// What waits for the owner, the one that waits the longest first.
    pub fn waiting(&self) -> Vec<WaitingRow> {
        self.read(rows)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, SecondsFormat, Utc};
    use pluto_core::protocol::{Event, Route};
    use serde_json::{Value, json};

    use super::*;
    use crate::session::fake_server::{Server, core, online_with};

    fn ago(minutes: i64) -> String {
        (Utc::now() - Duration::minutes(minutes)).to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    /// A thread that asks an approval or a question since 5 minutes.
    fn asking(id: &str, project: &str, kind: Option<&str>) -> Value {
        json!({"id": id, "projectId": project, "title": format!("The {id}"), "status": "running",
            "createdAt": ago(90), "updatedAt": ago(5), "latestRunId": "run", "activeRunId": "run",
            "activityRunStatus": "running", "lineage": {"rootThreadId": id},
            "pendingRuntimeRequest": kind.map(|kind| json!({"id": format!("request-{id}"),
                "kind": kind, "createdAt": ago(5)}))})
    }

    fn listing(threads: &[Value]) -> (std::sync::Arc<Core>, Server) {
        let core = core();
        let config = json!({"settings": {}, "scratchWorkspaceRoot": "/fixture/scratch"});
        let server = online_with(&core, config);
        let list = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "projects": [
            {"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"},
            {"id": "c", "title": "Chats", "workspaceRoot": "/fixture/chats"},
            {"id": "t", "title": "Temporary", "workspaceRoot": "/fixture/temporary-chats"}],
            "threads": threads}});
        server.says(&core, Event::Data(Route::Shell, list));
        (core, server)
    }

    #[test]
    fn both_places_wait_in_one_list() {
        let mut below = asking("below", "p", Some("command"));
        below["lineage"] = json!({"rootThreadId": "code", "parentThreadId": "code",
            "relationshipToParent": "subagent"});
        let mut limited = asking("limited", "p", None);
        for (key, value) in [
            ("status", json!("failed")),
            ("activeRunId", Value::Null),
            ("activityRunStatus", Value::Null),
            ("lastErrorClass", json!("usage_limit")),
            ("latestRunCompletedAt", json!(ago(60))),
            ("usageLimitResetAt", json!(ago(10))),
        ] {
            limited[key] = value;
        }
        let (core, server) = listing(&[
            limited,
            asking("chat", "c", Some("user_input")),
            asking("code", "p", None),
            below,
            // On the computer: opened here, it would be deleted once left.
            asking("temporary", "t", Some("command")),
        ]);
        let demo = Some("Demo".to_owned());
        let expected = [
            (
                "below",
                WaitKind::Approval,
                "Command approval",
                "The code",
                Some("The below".to_owned()),
                demo.clone(),
                "5m",
            ),
            (
                "chat",
                WaitKind::Answer,
                "Question",
                "The chat",
                None,
                None,
                "5m",
            ),
            (
                "limited",
                WaitKind::Limit,
                "The usage limit is over: it can go on",
                "The limited",
                None,
                demo,
                "1h",
            ),
        ];
        for chat in [true, false] {
            core.set_chat(chat);
            let rows = core.waiting().into_iter();
            let rows = rows.map(|row| {
                let project = row.project.map(|project| project.title);
                let title = row.title;
                (
                    row.thread,
                    row.kind,
                    row.asks,
                    title,
                    row.subagent,
                    project,
                    row.since,
                )
            });
            let expected = expected.clone().map(|row| {
                let owned = |text: &str| text.to_owned();
                (
                    owned(row.0),
                    row.1,
                    owned(row.2),
                    owned(row.3),
                    row.4,
                    row.5,
                    owned(row.6),
                )
            });
            assert_eq!(rows.collect::<Vec<_>>(), expected, "chat: {chat}");
        }

        // Answered on the computer, it leaves here.
        let answered = json!({"kind": "thread.updated", "sequence": 2, "location": "active",
            "thread": asking("chat", "c", None)});
        server.says(&core, Event::Data(Route::Shell, answered));
        let left: Vec<_> = core.waiting().into_iter().map(|row| row.thread).collect();
        assert_eq!(left, ["below", "limited"]);
    }

    #[test]
    fn a_limit_says_until_when() {
        let mut limited = asking("limited", "p", None);
        limited["status"] = json!("failed");
        limited["activityRunStatus"] = Value::Null;
        limited["lastErrorClass"] = json!("usage_limit");
        limited["latestRunCompletedAt"] = json!(ago(1));
        let asks = |limited: &Value| {
            let (core, _server) = listing(std::slice::from_ref(limited));
            let rows = core.waiting().into_iter();
            rows.map(|row| row.asks).collect::<String>()
        };
        assert_eq!(asks(&limited), "Usage limit reached");
        limited["usageLimitResetAt"] = json!(ago(-30));
        let until = asks(&limited);
        let time = until.strip_prefix("Usage limit reached, until ");
        assert!(time.is_some_and(|time| time.contains(':')), "{until}");
    }
}
