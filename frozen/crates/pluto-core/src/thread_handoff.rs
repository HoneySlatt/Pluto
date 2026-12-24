//! A thread that goes on on another machine: where it stands on its way, where it may go, and the
//! calls that move it (T3's `ThreadHandoff`, `state/peerLinks.ts` and `ThreadHandoffBanner.tsx`).
//! The machine it goes to is one of `peer_links`.

#[cfg(test)]
mod tests;

use serde_json::{Value, json};

use crate::agent_requests::filled;
use crate::model::{Detail, Thread, TurnItem};
use crate::peer_links::said;
use crate::timeline::parse_time;

pub const OPTIONS: &str = "threadHandoff.options";
pub const START: &str = "threadHandoff.start";
pub const CANCEL: &str = "threadHandoff.cancel";
pub const ADOPT: &str = "threadHandoff.adopt";

/// What this connection must hold to move a thread.
pub const OPERATE: &str = "orchestration:operate";

/// Where a thread's move stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// It leaves once its turn ends.
    Pending,
    Departing,
    /// It goes on there, under this id.
    Departed(Option<String>),
    /// With the server's reason.
    Failed(Option<String>),
    /// One this version does not know, as it was sent.
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Handoff {
    pub id: String,
    /// The other machine.
    pub machine: String,
    pub label: String,
    pub stage: Stage,
}

/// The move the server tells of this thread.
pub fn of(thread: &Thread) -> Option<Handoff> {
    let sent = thread.handoff.as_ref()?;
    let machine = said(&sent["environmentId"]).unwrap_or_default();
    Some(Handoff {
        id: said(&sent["handoffId"]).unwrap_or_default(),
        label: said(&sent["label"])
            .or_else(|| Some(machine.clone()).filter(|id| !id.is_empty()))
            .unwrap_or_else(|| "another machine".into()),
        machine,
        stage: match said(&sent["state"]).as_deref() {
            Some("pending") => Stage::Pending,
            Some("departing") => Stage::Departing,
            Some("departed") => Stage::Departed(said(&sent["threadId"])),
            Some("failed") => Stage::Failed(said(&sent["lastError"])),
            Some(other) => Stage::Unknown(other.to_owned()),
            None => Stage::Unknown("no state".into()),
        },
    })
}

/// Why nothing can be sent in this thread (`threadHandoffClosesComposer`): what would be written
/// in the copy left behind reaches nobody.
pub fn closes_composer(thread: &Thread) -> Option<&'static str> {
    match of(thread)?.stage {
        Stage::Departing => Some("Moving to another machine"),
        Stage::Departed(_) => Some("This thread continues on another machine"),
        Stage::Pending | Stage::Failed(_) | Stage::Unknown(_) => None,
    }
}

/// Whether `command` gives its thread's agent something to do. The copy left behind takes none:
/// the server refuses these (`refuseMovedThread`), except the queue's, which it would start or
/// change there for nobody.
pub fn is_for_agent(command: &Value) -> bool {
    match command["type"].as_str().unwrap_or_default() {
        "message.dispatch"
        | "prepared-run.retry"
        | "queue.resume"
        | "queued-message.promote-to-steer"
        | "queued-run.edit" => true,
        // An answer. What puts the question away is not one.
        "runtime-request.respond" => command["answers"].is_object(),
        _ => false,
    }
}

/// Whether a message calls off the move of `thread`, which waits for the end of its turn
/// (`settle`): one written since the move was accepted, or one in the queue. `detail` is what the
/// thread holds by then.
pub fn is_called_off_by_message(thread: &Thread, detail: &Detail) -> bool {
    let accepted = thread.handoff.as_ref();
    let accepted = accepted.and_then(|sent| parse_time(sent["acceptedAt"].as_str()?));
    let written = |message: &Value| {
        let at = message["createdAt"].as_str().and_then(parse_time);
        message["role"] == "user" && accepted.is_some() && at > accepted
    };
    detail.messages.iter().any(written) || detail.runs.iter().any(|run| run.status == "queued")
}

/// `linkOriginIsFenced`: the thread came over a link below full access, and its agent may change
/// only what that link started.
fn fenced(thread: &Thread) -> bool {
    let origin = thread.link_origin.as_ref();
    origin.is_some_and(|origin| origin["access"] != "full-access" && origin["adopted"] != true)
}

/// The machine a thread was moved from, over a limited link, while nobody here made it a normal
/// thread (`threadAwaitsAdoption`).
pub fn awaits_adoption(thread: &Thread) -> Option<String> {
    let moved = thread.id.starts_with("thread:import:") && fenced(thread);
    let origin = thread.link_origin.as_ref().filter(|_| moved)?;
    Some(said(&origin["label"]).unwrap_or_else(|| "The other machine".into()))
}

/// Whether a move can be asked for: none is under way or done, and the server would not refuse it
/// whatever the machine.
pub fn can_start(thread: &Thread) -> bool {
    let free = of(thread).is_none_or(|handoff| matches!(handoff.stage, Stage::Failed(_)));
    free && thread.archived_at.is_none() && !fenced(thread)
}

/// Whether what the thread does now holds a move back (`threadCanMoveNow`).
pub fn is_busy(thread: &Thread) -> bool {
    let mut tasks = thread.pending_background_tasks.iter();
    thread.is_running()
        || thread.handoff_blocked == Some(true)
        || tasks.any(|task| task["kind"] == "subagent")
}

/// A project of the other machine that the thread can go on in.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub folder: String,
}

/// A project the thread may go on in, by whoever proposes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Candidate<'a> {
    /// The server proposes it.
    Listed(&'a Project),
    /// The agent named it, and the server says nothing of it. Only its id is known.
    Named(&'a str),
    /// The server found it by its repository, which is the thread's. Only its id is known.
    Found(&'a str),
}

impl<'a> Candidate<'a> {
    pub fn id(self) -> &'a str {
        match self {
            Self::Listed(project) => &project.id,
            Self::Named(id) | Self::Found(id) => id,
        }
    }
}

/// A linked machine, as a place for the thread (`ThreadHandoffOption`).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: String,
    pub label: String,
    /// Why the thread cannot go there, or why its project must be chosen first. Read it through
    /// `obstacle`.
    reason: Option<String>,
    /// It can go there once the user says in which project.
    pub choose_project: bool,
    projects: Vec<Project>,
    /// The project there that has the thread's repository, by its id.
    found: Option<String>,
    /// The thread's folder has no Git repository, and goes on without a project.
    pub without_project: bool,
}

impl Place {
    fn read(entry: &Value, without_project: bool) -> Option<Self> {
        let id = said(&entry["environmentId"])?;
        let choices = entry["projectChoices"].as_array().into_iter().flatten();
        let projects = choices.filter_map(|project| {
            let id = said(&project["id"])?;
            Some(Project {
                title: said(&project["title"]).unwrap_or_else(|| id.clone()),
                folder: said(&project["workspaceRoot"]).unwrap_or_default(),
                id,
            })
        });
        let choose_project = entry["projectSelectionRequired"] == true;
        Some(Self {
            label: said(&entry["label"]).unwrap_or_else(|| id.clone()),
            reason: match &entry["reason"] {
                Value::Null if choose_project => Some("Choose the project it continues in.".into()),
                Value::Null => None,
                // A refusal in a form this version cannot read is still one.
                reason => Some(said(reason).unwrap_or_else(|| "It cannot move there.".into())),
            },
            choose_project,
            projects: projects.collect(),
            found: said(&entry["projectId"]),
            without_project,
            id,
        })
    }

    /// Whether the thread can go there, once its project is chosen if it must be. Without one to
    /// choose from it cannot.
    pub fn takes(&self, request: Option<&TurnItem>) -> bool {
        if self.choose_project {
            !self.candidates(request).is_empty()
        } else {
            self.reason.is_none()
        }
    }

    /// Why the thread cannot go there, or why its project must be chosen first.
    pub fn obstacle(&self, request: Option<&TurnItem>) -> Option<&str> {
        // T3 then offers the projects it reads there itself, over a connection of its own.
        if self.choose_project && !self.takes(request) {
            return Some(
                "No project there is known to have this repository. Give the repository the same \
                 remote address on both machines, and add it as a project there.",
            );
        }
        self.reason.as_deref()
    }

    /// The project the agent named: it holds for the machine it named, and no other.
    pub fn suggested_project<'a>(&self, request: Option<&'a TurnItem>) -> Option<&'a str> {
        let item = request.filter(|item| filled(item, "environmentId") == Some(&self.id))?;
        filled(item, "projectId").filter(|_| !self.without_project)
    }

    /// The projects the thread may go on in there. The server takes the agent's word over its own.
    pub fn candidates<'a>(&'a self, request: Option<&'a TurnItem>) -> Vec<Candidate<'a>> {
        let known = self.projects.iter().map(Candidate::Listed);
        let known = known.chain(self.found.as_deref().map(Candidate::Found));
        let named = self.suggested_project(request);
        let named = named.filter(|id| !known.clone().any(|known| known.id() == *id));
        named
            .map(Candidate::Named)
            .into_iter()
            .chain(known)
            .collect()
    }
}

/// The server's answer to `OPTIONS`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    pub list: Vec<Place>,
    /// Machines this version cannot read, which are said to be there.
    pub unread: usize,
}

impl Places {
    pub fn read(answer: &Value) -> Result<Self, String> {
        let Some(options) = answer["options"].as_array() else {
            return Err("The server's answer could not be read.".into());
        };
        let without_project = answer["scratch"] == true;
        let list = options.iter();
        let list = list.filter_map(|entry| Place::read(entry, without_project));
        let list: Vec<_> = list.collect();
        Ok(Self {
            unread: options.len() - list.len(),
            list,
        })
    }

    /// `defaultHandoffTarget`: the machine `wanted`, or the one that an agent's `request` names,
    /// and no other in its place. Without either, the only one that can take the thread.
    pub fn chosen(&self, wanted: Option<&str>, request: Option<&TurnItem>) -> Option<&Place> {
        let mut able = self.list.iter().filter(|place| place.takes(request));
        if wanted.is_some() || request.is_some() {
            let named = request.and_then(|item| filled(item, "environmentId"));
            let id = wanted.or(named)?;
            return able.find(|place| place.id == id);
        }
        match (able.next(), able.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }
}

pub fn options(thread: &str) -> Value {
    json!({"threadId": thread})
}

/// Moves `thread` to `machine`, on its user's wish or on its agent's `request`.
pub fn start(
    thread: &str,
    machine: &str,
    project: Option<&str>,
    request: Option<&TurnItem>,
) -> Value {
    let mut payload = json!({"threadId": thread, "environmentId": machine});
    if let Some(project) = project {
        payload["projectId"] = json!(project);
    }
    if let Some(item) = request {
        payload["turnItemId"] = json!(item.id);
    }
    payload
}

/// Keeps the thread here: its move waited for the end of its turn.
pub fn keep_here(thread: &str) -> Value {
    json!({"threadId": thread})
}

/// Forgets a move that failed, and only this one.
pub fn dismiss(thread: &str, handoff: &str) -> Value {
    json!({"threadId": thread, "handoffId": handoff})
}

pub fn adopt(thread: &str) -> Value {
    json!({"threadId": thread})
}
