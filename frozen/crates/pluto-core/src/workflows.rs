//! The server's workflows: programs of the user's that start agents, wait, and ask questions (T3's
//! `contracts/workflow.ts` and `client-runtime/workflows.ts`).
//!
//! This reads what the server says. `runs` puts the runs in the order a person reads them, `feed`
//! tells one run as a story, `inbox` lists what waits for an answer, `definitions` holds the files
//! that define the workflows, and `calls` is what a client may ask for.
//!
//! Every value may come from a later server. A word that is not known is kept and shown as it is,
//! an entry that cannot be told from the others is left out, and [`Listing::unread`] says so.

mod calls;
mod definitions;
mod feed;
mod inbox;
mod runs;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use serde_json::Value;

pub use calls::{Call, GET, GET_DEFINITIONS, SUBSCRIBE};
pub use definitions::{Changed, DiskChange, Files, NEW_FILE, Problem, SourceFile, file_name};
pub use feed::{AgentSummary, Beat, Entry, Feed, Focus, Outcome, step_time};
pub use inbox::{Filter, Row, RowKey};
pub use runs::{Node, Phase, SLOTS, Tone, Tree, result_lines};

/// The server's setting that starts and stops all of it.
pub const ENABLED: &str = "workflowsEnabled";
/// How many runs that a workflow skipped are kept, for each workflow.
pub const SKIPPED_KEPT: &str = "workflowSkippedRunsKept";

/// `value` when it is a text that says something.
fn words(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (!text.trim().is_empty()).then(|| text.to_owned())
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn count(value: &Value) -> u64 {
    // The server writes whole numbers, which JavaScript may write as `1e3`.
    let number = value.as_f64().unwrap_or_default();
    number.max(0.0) as u64
}

/// An address that opens in a browser. A workflow writes its links itself, so nothing else may.
fn web_address(value: &Value) -> Option<String> {
    let address = url::Url::parse(value.as_str()?).ok()?;
    matches!(address.scheme(), "http" | "https").then(|| text(value))
}

/// `WorkflowRun["status"]`.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Running,
    Waiting,
    Paused,
    Completed,
    Stopped,
    Skipped,
    Cancelled,
    /// The server's own word.
    Unknown(String),
}

impl Status {
    fn read(value: &Value) -> Self {
        match value.as_str().unwrap_or_default() {
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "stopped" => Self::Stopped,
            "skipped" => Self::Skipped,
            "cancelled" => Self::Cancelled,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

/// Something a run is about, or touched: an issue, a pull request, a thread, a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub kind: String,
    /// What it is among those of its kind.
    pub key: String,
    pub title: String,
    pub url: Option<String>,
    address: Value,
    /// Where it stands: "open", "merged".
    pub state: Option<String>,
    /// The steps that touched it.
    pub steps: Vec<String>,
}

/// What a reference is, for its icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Item {
    Issue,
    PullRequest,
    Thread,
    Other,
}

impl Reference {
    fn read(value: &Value) -> Option<Self> {
        let kind = words(&value["kind"])?;
        Some(Self {
            key: text(&value["key"]),
            title: text(&value["title"]).trim().to_owned(),
            url: web_address(&value["url"]),
            address: value["address"].clone(),
            state: words(&value["state"]),
            steps: list(&value["steps"]).iter().map(text).collect(),
            kind,
        })
    }

    /// Two references with this in common are one thing.
    pub fn id(&self) -> (&str, &str) {
        (&self.kind, &self.key)
    }

    pub fn item(&self) -> Item {
        match self.kind.as_str() {
            "issue" => return Item::Issue,
            "pullRequest" => return Item::PullRequest,
            "thread" => return Item::Thread,
            _ => {}
        }
        // Read from its path alone: an address may name another in its query.
        let url = self
            .url
            .as_deref()
            .and_then(|url| url::Url::parse(url).ok());
        let parts = url.as_ref().and_then(url::Url::path_segments);
        let parts: Vec<&str> = parts.map(Iterator::collect).unwrap_or_default();
        let numbered = |names: &[&str]| {
            let digit = |part: &str| part.starts_with(|c: char| c.is_ascii_digit());
            let mut pairs = parts.windows(2);
            pairs.any(|pair| names.contains(&pair[0]) && digit(pair[1]))
        };
        if numbered(&["pull", "pulls"]) {
            Item::PullRequest
        } else if numbered(&["issues"]) {
            Item::Issue
        } else {
            Item::Other
        }
    }

    /// The thread it is, on the run's own server.
    pub fn thread(&self) -> Option<&str> {
        let thread = self.address["threadId"].as_str();
        thread.filter(|_| self.kind == "thread")
    }

    /// `workflowReferenceLabel`: "#412" on a git host, a tracker's own key, or else its title or
    /// the host of its address.
    pub fn label(&self) -> String {
        if self.kind == "pullRequest"
            && let Some(number) = self.address["number"].as_u64()
        {
            return format!("#{number}");
        }
        if self.kind == "issue"
            && let Some(key) = words(&self.address["key"])
        {
            let number = key.bytes().all(|byte| byte.is_ascii_digit());
            return if number { format!("#{key}") } else { key };
        }
        if !self.title.is_empty() {
            return self.title.clone();
        }
        let url = self
            .url
            .as_deref()
            .and_then(|url| url::Url::parse(url).ok());
        let host = url.and_then(|url| url.host_str().map(str::to_owned));
        host.unwrap_or_else(|| self.kind.clone())
    }
}

/// The step a run is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub done: u64,
    /// The step's name, and when it began.
    pub step: Option<(String, String)>,
}

/// One execution of a workflow (`WorkflowRun`).
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: String,
    pub workflow: String,
    pub title: String,
    pub status: Status,
    /// What it waits for, or why it stopped.
    pub detail: Option<String>,
    /// In a list, a large one is cut.
    pub result: Value,
    /// How many times in a row a failing step paused it.
    pub pauses: u64,
    /// Its version is no longer registered: it cannot go on.
    pub retired: bool,
    /// When it goes on without anyone asking.
    pub resumes_at: Option<String>,
    /// The run that invoked it, and the step of that run which waits for it.
    pub parent: Option<String>,
    pub parent_step: Option<String>,
    pub tags: Vec<String>,
    pub subject: Option<Reference>,
    pub progress: Option<Progress>,
    pub started_at: String,
    pub updated_at: String,
    pub ended_at: Option<String>,
}

impl Run {
    fn read(value: &Value) -> Option<Self> {
        let id = words(&value["runId"])?;
        let workflow = text(&value["workflow"]);
        let progress = &value["progress"];
        let step = &progress["step"];
        Some(Self {
            title: words(&value["title"])
                .or_else(|| words(&value["workflow"]))
                .unwrap_or_else(|| id.clone()),
            status: Status::read(&value["status"]),
            detail: words(&value["detail"]),
            result: value["result"].clone(),
            pauses: count(&value["pauses"]),
            retired: value["retired"] == true,
            resumes_at: words(&value["resumesAt"]),
            // A run that says it invoked itself would hang under nothing.
            parent: words(&value["parentRunId"]).filter(|parent| *parent != id),
            parent_step: words(&value["parentStep"]),
            tags: list(&value["tags"]).iter().map(text).collect(),
            subject: Reference::read(&value["subject"]),
            progress: progress.is_object().then(|| Progress {
                done: count(&progress["done"]),
                step: words(&step["name"]).map(|name| (name, text(&step["startedAt"]))),
            }),
            started_at: text(&value["startedAt"]),
            updated_at: text(&value["updatedAt"]),
            ended_at: words(&value["endedAt"]),
            id,
            workflow,
        })
    }

    pub fn ended(&self) -> bool {
        self.ended_at.is_some()
    }
}

/// `WorkflowStep["kind"]`.
#[derive(Clone, Debug, PartialEq)]
pub enum StepKind {
    /// Code of the workflow's own.
    Step,
    /// It waits for something outside, or for a run it invoked.
    Wait,
    Agent,
    /// It waits for a person's answer.
    Ask,
    /// Its `detail` is when it wakes.
    Sleep,
    /// It waits for a place among others.
    Queue,
    /// The server's own word.
    Unknown(String),
}

/// `WorkflowStep["status"]`.
#[derive(Clone, Debug, PartialEq)]
pub enum StepStatus {
    Running,
    Completed,
    Failed,
    /// The server's own word.
    Unknown(String),
}

/// A thread that an agent works in, and the other server it is on, if any.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadRef {
    pub id: String,
    pub environment: Option<String>,
}

impl ThreadRef {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            id: words(&value["threadId"])?,
            environment: words(&value["environmentId"]),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub name: String,
    pub kind: StepKind,
    pub status: StepStatus,
    pub attempts: u64,
    /// Why it failed, or when a sleep wakes.
    pub detail: Option<String>,
    pub thread: Option<ThreadRef>,
    pub result: Value,
    /// What an agent said in closing, when its result is data.
    pub said: Option<String>,
    /// How many are before it in a queue.
    pub ahead: Option<u64>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

impl Step {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            name: words(&value["name"])?,
            kind: match value["kind"].as_str().unwrap_or_default() {
                "step" => StepKind::Step,
                "wait" => StepKind::Wait,
                "agent" => StepKind::Agent,
                "ask" => StepKind::Ask,
                "sleep" => StepKind::Sleep,
                "queue" => StepKind::Queue,
                other => StepKind::Unknown(other.to_owned()),
            },
            status: match value["status"].as_str().unwrap_or_default() {
                "running" => StepStatus::Running,
                "completed" => StepStatus::Completed,
                "failed" => StepStatus::Failed,
                other => StepStatus::Unknown(other.to_owned()),
            },
            attempts: count(&value["attempts"]),
            detail: words(&value["detail"]),
            thread: ThreadRef::read(value),
            result: value["result"].clone(),
            said: words(&value["said"]),
            ahead: value["ahead"].as_f64().map(|_| count(&value["ahead"])),
            started_at: text(&value["startedAt"]),
            ended_at: words(&value["endedAt"]),
        })
    }

    pub fn is_running(&self) -> bool {
        self.status == StepStatus::Running
    }
}

/// One asking of one question. A run asks one question of a name at a time, and may ask again under
/// the same name: that is another question, for which nothing given to the first is meant.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuestionKey {
    pub run: String,
    pub name: String,
    pub asked_at: String,
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Choice {
    pub value: String,
    /// What picking it does.
    pub description: Option<String>,
    /// The server refuses it without a reason.
    pub needs_reason: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// A question that a run waits on. What it shows is whatever the workflow handed over: a part that
/// is missing or of another shape is left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub run: String,
    pub name: String,
    pub kind: Option<String>,
    pub asked_at: String,
    /// The run's latest agent, to talk it through before answering.
    pub thread: Option<ThreadRef>,
    pub title: String,
    pub body: Option<String>,
    pub choices: Vec<Choice>,
    pub links: Vec<Link>,
}

impl Question {
    fn read(value: &Value) -> Option<Self> {
        let name = words(&value["name"])?;
        let request = &value["request"];
        let details = list(&request["choiceDetails"]);
        let choices = list(&request["choices"]).iter();
        let choices = choices.filter_map(Value::as_str).map(|choice| {
            let detail = details.iter().find(|detail| detail["value"] == choice);
            let detail = detail.unwrap_or(&Value::Null);
            Choice {
                value: choice.to_owned(),
                description: words(&detail["description"]),
                needs_reason: detail["requireReason"] == true,
            }
        });
        let links = list(&request["links"]).iter().filter_map(|link| {
            Some(Link {
                label: words(&link["label"])?,
                url: web_address(&link["url"])?,
            })
        });
        Some(Self {
            run: words(&value["runId"])?,
            kind: words(&value["kind"]),
            asked_at: text(&value["askedAt"]),
            thread: ThreadRef::read(&value["thread"]),
            title: words(&request["title"]).unwrap_or_else(|| name.clone()),
            body: words(&request["data"]["body"]),
            choices: choices.collect(),
            links: links.collect(),
            name,
        })
    }

    pub fn key(&self) -> QuestionKey {
        QuestionKey {
            run: self.run.clone(),
            name: self.name.clone(),
            asked_at: self.asked_at.clone(),
        }
    }

    /// What the server says of it: what waits under this name now, whenever it was asked.
    fn place(&self) -> (String, String) {
        (self.run.clone(), self.name.clone())
    }
}

/// Which loading of the definitions runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    /// It goes up whenever the files are loaded, or found wrong.
    pub revision: u64,
    /// The files on disk are not what runs.
    pub problem: Option<String>,
}

impl Loaded {
    fn read(value: &Value) -> Self {
        Self {
            revision: count(&value["revision"]),
            problem: words(&value["problem"]),
        }
    }
}

/// What waits on a person that the server leaves out of its list: it holds the newest runs alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unlisted {
    pub runs: u64,
    pub questions: u64,
}

/// The workflows, their recent runs and the questions they ask, kept live by [`SUBSCRIBE`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    /// How many workflows the server has registered.
    pub workflows: usize,
    /// What the workflows call the kinds of question they ask, in the order they declare them.
    pub kinds: Vec<(String, String)>,
    /// The newest first.
    pub runs: Vec<Arc<Run>>,
    /// The oldest first.
    pub questions: Vec<Arc<Question>>,
    pub loaded: Option<Loaded>,
    pub unlisted: Unlisted,
    /// Some of what the server sent could not be read.
    pub unread: bool,
    /// It goes up with each frame.
    pub revision: u64,
}

/// The entries of `values` that can be read; `unread` when some cannot.
fn entries<A>(
    values: &Value,
    read: impl Fn(&Value) -> Option<A>,
    unread: &mut bool,
) -> Vec<Arc<A>> {
    let values = list(values);
    let read: Vec<Arc<A>> = values.iter().filter_map(read).map(Arc::new).collect();
    *unread |= read.len() < values.len();
    read
}

/// `held` with `changed` in place of their earlier versions, the new ones before them, and `gone`
/// left out.
fn merged<A, K: Clone + Eq + Hash>(
    held: Vec<Arc<A>>,
    changed: Vec<Arc<A>>,
    gone: &HashSet<K>,
    key: impl Fn(&A) -> K,
) -> Vec<Arc<A>> {
    let order: Vec<K> = changed.iter().map(|entry| key(entry)).collect();
    let mut fresh: HashMap<K, Arc<A>> = order.iter().cloned().zip(changed).collect();
    let mut kept = Vec::with_capacity(held.len());
    for entry in held {
        let id = key(&entry);
        if !gone.contains(&id) {
            kept.push(fresh.remove(&id).unwrap_or(entry));
        }
    }
    let mut all: Vec<Arc<A>> = order.iter().filter_map(|id| fresh.remove(id)).collect();
    all.append(&mut kept);
    all
}

impl Listing {
    /// Takes a frame of [`SUBSCRIBE`]: the whole list, or what changed since the last one
    /// (`applyWorkflowRunsUpdate`).
    pub fn read(&mut self, frame: &Value) {
        self.revision += 1;
        match frame["_tag"].as_str() {
            None if frame["runs"].is_array() => self.replace(frame),
            Some("changed") => self.change(frame),
            _ => self.unread = true,
        }
    }

    fn replace(&mut self, frame: &Value) {
        let mut unread = false;
        let workflows = list(&frame["workflows"]);
        let mut kinds: Vec<(String, String)> = Vec::new();
        for ask in workflows
            .iter()
            .flat_map(|workflow| list(&workflow["asks"]))
        {
            let kind = text(&ask["kind"]);
            if !kinds.iter().any(|(known, _)| *known == kind)
                && let Some(label) = words(&ask["label"])
            {
                kinds.push((kind, label));
            }
        }
        *self = Self {
            workflows: workflows.len(),
            kinds,
            runs: entries(&frame["runs"], Run::read, &mut unread),
            questions: entries(&frame["questions"], Question::read, &mut unread),
            loaded: frame["definition"]
                .is_object()
                .then(|| Loaded::read(&frame["definition"])),
            unlisted: Unlisted::default(),
            unread,
            revision: self.revision,
        };
        self.leave_out(frame);
    }

    fn change(&mut self, frame: &Value) {
        let runs = entries(&frame["runs"], Run::read, &mut self.unread);
        let gone = list(&frame["removed"]).iter().map(text).collect();
        self.runs = merged(std::mem::take(&mut self.runs), runs, &gone, |run| {
            run.id.clone()
        });
        // Stable, so that runs of one moment keep the order they were sent in.
        self.runs
            .sort_by(|left, right| right.started_at.cmp(&left.started_at));
        let questions = entries(&frame["questions"], Question::read, &mut self.unread);
        let closed = list(&frame["closed"]).iter();
        let closed = closed
            .map(|closed| (text(&closed["runId"]), text(&closed["name"])))
            .collect();
        let held = std::mem::take(&mut self.questions);
        self.questions = merged(held, questions, &closed, Question::place);
        self.questions.sort_by(|left, right| {
            let order = |question: &Question| {
                (
                    question.asked_at.clone(),
                    question.run.clone(),
                    question.name.clone(),
                )
            };
            order(left).cmp(&order(right))
        });
        self.leave_out(frame);
    }

    fn leave_out(&mut self, frame: &Value) {
        let unlisted = &frame["unlisted"];
        self.unlisted = Unlisted {
            runs: count(&unlisted["runs"]),
            questions: count(&unlisted["questions"]),
        };
    }

    pub fn run(&self, id: &str) -> Option<&Arc<Run>> {
        self.runs.iter().find(|run| run.id == id)
    }

    /// The question of this key as it waits now. None once it is closed, or asked again since.
    pub fn question(&self, key: &QuestionKey) -> Option<&Arc<Question>> {
        self.questions.iter().find(|question| {
            question.run == key.run
                && question.name == key.name
                && question.asked_at == key.asked_at
        })
    }

    pub fn asks(&self, key: &QuestionKey) -> bool {
        self.question(key).is_some()
    }

    /// What a question of `kind` is called, in the words of the workflows.
    pub fn kind_label(&self, kind: &str) -> &str {
        let known = self.kinds.iter().find(|(name, _)| name == kind);
        known.map_or("Other", |(_, label)| label)
    }

    /// When this changes, what [`GET`] said of the run is old (`workflowRunRefreshKey`). Steps do
    /// not move a run's last change, so one under way is read again on any change of the list.
    pub fn freshness(&self, id: &str) -> (u64, String) {
        match self.run(id).filter(|run| run.ended()) {
            Some(run) => (0, run.updated_at.clone()),
            None => (self.revision, String::new()),
        }
    }

    /// Adds a run that the list leaves out, read on its own, with its questions, so that it opens
    /// and can be answered as the others.
    pub fn with(&self, detail: &Detail) -> Self {
        let mut listing = self.clone();
        if listing.run(&detail.run.id).is_none() {
            listing.runs.push(detail.run.clone());
            let questions = detail.questions.iter();
            // The list's own is the live one, though asked again since the run was read.
            let listed: HashSet<_> = self.questions.iter().map(|one| one.place()).collect();
            let new = questions.filter(|question| !listed.contains(&question.place()));
            listing.questions.extend(new.cloned());
        }
        listing
    }
}

/// One run, whole ([`GET`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub run: Arc<Run>,
    /// In the order they began.
    pub steps: Vec<Arc<Step>>,
    pub references: Vec<Reference>,
    pub questions: Vec<Arc<Question>>,
    /// The runs it invoked, those that the list leaves out too.
    pub children: Vec<Arc<Run>>,
    pub unread: bool,
}

impl Detail {
    pub fn read(value: &Value) -> Option<Self> {
        let mut unread = false;
        Some(Self {
            run: Arc::new(Run::read(&value["run"])?),
            steps: entries(&value["steps"], Step::read, &mut unread),
            references: list(&value["references"])
                .iter()
                .filter_map(Reference::read)
                .collect(),
            questions: entries(&value["questions"], Question::read, &mut unread),
            children: entries(&value["children"], Run::read, &mut unread),
            unread,
        })
    }
}
