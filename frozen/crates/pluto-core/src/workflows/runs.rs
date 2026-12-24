//! The runs as a person reads them: a run that another invoked sits under that one, so a piece of
//! work is one entry, and each says in a few words where it stands.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::Value;

use super::{Question, Run, Status};
use crate::access::counted;
use crate::timeline::parse_time;

/// Runs that invoke runs are drawn this deep. The server has no such limit, but nothing that it
/// sends may exhaust the stack.
const DEEPEST: usize = 32;
/// The dots of a run's progress.
pub const SLOTS: usize = 8;
/// Past this long without a change, a run that says it works is worth a look.
const QUIET: i64 = 15 * 60_000;

/// A run, the questions open on it, and the runs it invoked in the order they began.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub run: Arc<Run>,
    pub questions: Vec<Arc<Question>>,
    pub children: Vec<Node>,
}

/// How a state is coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    /// A person's turn.
    Input,
    Failed,
    Working,
    Quiet,
    Done,
}

/// What a run is doing, in a few words, and since when.
#[derive(Clone, Debug, PartialEq)]
pub struct Phase {
    pub text: String,
    pub tone: Tone,
    pub since: String,
}

fn first_line(text: &str) -> &str {
    text.trim().lines().next().unwrap_or_default().trim()
}

/// A result as lines to read: a sentence, or the fields of an object with their names
/// (`workflowResultLines`).
pub fn result_lines(result: &Value) -> Vec<(Option<String>, String)> {
    let told = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    match result {
        Value::Null => Vec::new(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| (Some(name.clone()), told(value)))
            .collect(),
        other => vec![(None, told(other))],
    }
}

impl Node {
    /// Someone has to act: it asks or is paused, itself or a run below it.
    pub fn needs_person(&self) -> bool {
        self.holds() || self.children.iter().any(Self::needs_person)
    }

    fn holds(&self) -> bool {
        !self.questions.is_empty() || self.run.status == Status::Paused
    }

    /// This run and all those below it, each before those it invoked.
    pub fn all(&self) -> Vec<&Self> {
        let mut all = vec![self];
        all.extend(self.children.iter().flat_map(Self::all));
        all
    }

    /// The first question open in this piece of work.
    pub fn question(&self) -> Option<&Arc<Question>> {
        self.all()
            .into_iter()
            .find_map(|node| node.questions.first())
    }

    /// Whether it is of this workflow, or invoked a run of it.
    pub fn involves(&self, workflow: &str) -> bool {
        self.all().iter().any(|node| node.run.workflow == workflow)
    }

    /// Its state in a word (`workflowRunState`).
    pub fn state(&self) -> (&str, Tone) {
        let detail = self.run.detail.as_deref().unwrap_or_default();
        if !self.questions.is_empty() {
            return ("Needs you", Tone::Input);
        }
        match &self.run.status {
            // Something below it holds it up, whatever it does meanwhile.
            Status::Running | Status::Waiting if self.children.iter().any(Self::needs_person) => {
                ("Needs you", Tone::Input)
            }
            Status::Running => ("Working", Tone::Working),
            Status::Waiting if detail.starts_with("agent ") => ("Working", Tone::Working),
            Status::Waiting if detail.starts_with("sleep ") => ("Sleeping", Tone::Quiet),
            Status::Waiting if detail.starts_with("queue ") => ("Queued", Tone::Quiet),
            Status::Waiting => ("Waiting", Tone::Quiet),
            Status::Paused => ("Paused", Tone::Failed),
            Status::Completed => ("Done", Tone::Done),
            Status::Stopped => ("Stopped", Tone::Quiet),
            Status::Skipped => ("Skipped", Tone::Quiet),
            Status::Cancelled => ("Cancelled", Tone::Quiet),
            Status::Unknown(word) if word.trim().is_empty() => ("Unknown", Tone::Quiet),
            Status::Unknown(word) => (word.as_str(), Tone::Quiet),
        }
    }

    /// What it is at, as the line under its title (`workflowRunNow`).
    pub fn now(&self) -> String {
        let detail = self.run.detail.as_deref().unwrap_or_default().trim();
        if let Some(asked) = self.questions.first() {
            return match self.questions.len() - 1 {
                0 => format!("Asks: {}", asked.title),
                more => format!("Asks: {} and {more} more", asked.title),
            };
        }
        match &self.run.status {
            Status::Paused if detail.is_empty() => "A step failed".into(),
            Status::Paused => first_line(detail).into(),
            Status::Running | Status::Waiting => self.under_way(detail),
            Status::Completed => match result_lines(&self.run.result).first() {
                None => "Finished".into(),
                Some((None, value)) => first_line(value).into(),
                Some((Some(name), value)) => first_line(&format!("{name}: {value}")).into(),
            },
            Status::Stopped | Status::Skipped | Status::Cancelled if detail.is_empty() => {
                "Ended early".into()
            }
            Status::Unknown(_) if detail.is_empty() => self.state().0.to_owned(),
            Status::Stopped | Status::Skipped | Status::Cancelled | Status::Unknown(_) => {
                first_line(detail).into()
            }
        }
    }

    fn under_way(&self, detail: &str) -> String {
        let below = self.children.iter().flat_map(Self::all);
        if let Some(holding) = below.clone().find(|node| node.holds()) {
            return format!("{}: {}", holding.run.title, holding.now());
        }
        if self.run.status == Status::Running {
            return "Running its own steps".into();
        }
        if let Some(step) = detail.strip_prefix("agent ") {
            return format!("{step} is working");
        }
        if let Some(step) = detail.strip_prefix("sleep ") {
            return format!("Sleeping at {step}");
        }
        if let Some(pool) = detail.strip_prefix("queue ") {
            return format!("Queued for {pool}");
        }
        let open: Vec<_> = below.filter(|node| !node.run.ended()).collect();
        match &open[..] {
            [one] => format!("Runs {}", one.run.title),
            [] if detail.is_empty() => "Waiting".into(),
            [] => format!("Waiting for {detail}"),
            more => format!("{} under way", counted(more.len(), "run")),
        }
    }

    /// The step it is on while it works, else its state (`useWorkflowRunPhase`).
    pub fn phase(&self, now: DateTime<Utc>) -> Phase {
        let run = &self.run;
        let (word, tone) = self.state();
        let working = !run.ended() && tone == Tone::Working;
        let step = run.progress.as_ref().and_then(|at| at.step.as_ref());
        // Only while it works: one that sleeps says so, not the step it last ran.
        let (mut text, since) = match step.filter(|_| working) {
            Some((name, since)) => (name.replace(['-', '_'], " "), since.clone()),
            None => {
                let ended = run.ended_at.clone();
                (
                    word.to_owned(),
                    ended.unwrap_or_else(|| run.updated_at.clone()),
                )
            }
        };
        let began = step.and_then(|(_, since)| parse_time(since));
        let changed = parse_time(&run.updated_at).max(began);
        let quiet = changed.is_some_and(|at| (now - at).num_milliseconds() > QUIET);
        let mut tone = tone;
        if working && quiet {
            text.push_str(" \u{b7} may be stalled");
            tone = Tone::Input;
        }
        Phase { text, tone, since }
    }

    /// How many of the [`SLOTS`] are filled: all of them only once it ended.
    pub fn filled(&self) -> usize {
        let done = self.run.progress.as_ref().map_or(0, |at| at.done);
        let most = if self.run.ended() { SLOTS } else { SLOTS - 1 };
        usize::try_from(done).unwrap_or(most).min(most)
    }
}

/// Every piece of work: what needs a person first, then what is under way, then what ended, the
/// last changed first in each (`groupWorkflowRuns`, `workflowRunLists`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub roots: Vec<Node>,
}

impl Tree {
    pub fn new(runs: &[Arc<Run>], questions: &[Arc<Question>]) -> Self {
        let listed: HashSet<&str> = runs.iter().map(|run| run.id.as_str()).collect();
        let mut asked: HashMap<&str, Vec<Arc<Question>>> = HashMap::new();
        for question in questions {
            asked
                .entry(&question.run)
                .or_default()
                .push(question.clone());
        }
        let mut below: HashMap<&str, Vec<Arc<Run>>> = HashMap::new();
        let mut tops = Vec::new();
        for run in runs {
            match run.parent.as_deref().filter(|id| listed.contains(id)) {
                Some(parent) => below.entry(parent).or_default().push(run.clone()),
                None => tops.push(run.clone()),
            }
        }
        for children in below.values_mut() {
            children.sort_by(|left, right| left.started_at.cmp(&right.started_at));
        }
        let built = tops.iter().map(|run| node(run, &below, &asked, DEEPEST));
        let mut roots: Vec<Node> = built.collect();
        roots.sort_by(|left, right| {
            let rank = |node: &Node| match (node.needs_person(), node.run.ended()) {
                (true, _) => 0,
                (false, false) => 1,
                (false, true) => 2,
            };
            let newest = || right.run.updated_at.cmp(&left.run.updated_at);
            rank(left).cmp(&rank(right)).then_with(newest)
        });
        Self { roots }
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        let mut all = self.roots.iter().flat_map(Node::all);
        all.find(|node| node.run.id == id)
    }

    /// The piece of work that a run is part of.
    pub fn root_of(&self, id: &str) -> Option<&Node> {
        let has = |root: &&Node| root.all().iter().any(|node| node.run.id == id);
        self.roots.iter().find(has)
    }

    /// The workflows that have runs here: those under way, then those that ended, then those that
    /// only run inside others.
    pub fn workflows(&self) -> Vec<String> {
        let mut ranked: HashMap<&str, u8> = HashMap::new();
        for root in &self.roots {
            for node in root.all() {
                ranked.entry(&node.run.workflow).or_insert(2);
            }
        }
        for root in self.roots.iter().filter(|root| !root.needs_person()) {
            let rank = ranked.entry(&root.run.workflow).or_insert(2);
            *rank = (*rank).min(u8::from(root.run.ended()));
        }
        let mut names: Vec<_> = ranked.into_iter().collect();
        names.sort_by_key(|(name, rank)| (*rank, name.to_lowercase()));
        names.into_iter().map(|(name, _)| name.to_owned()).collect()
    }
}

fn node(
    run: &Arc<Run>,
    below: &HashMap<&str, Vec<Arc<Run>>>,
    asked: &HashMap<&str, Vec<Arc<Question>>>,
    deep: usize,
) -> Node {
    let children = below.get(run.id.as_str()).filter(|_| deep > 0);
    let children = children.into_iter().flatten();
    Node {
        run: run.clone(),
        questions: asked.get(run.id.as_str()).cloned().unwrap_or_default(),
        children: children
            .map(|child| node(child, below, asked, deep - 1))
            .collect(),
    }
}
