//! One run told as a story (`buildWorkflowTimeline`, `buildWorkflowFeed`): what took time or
//! involved someone stands alone, what ran at once stands together, and the quick steps between
//! fold into one line, since a journal of them hides where the run is.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::{Question, Run, Status, Step, StepKind, StepStatus, result_lines, words};
use crate::timeline::{format_duration, parse_time};

/// A step this short is bookkeeping between the parts of a run that take time.
const QUICK: i64 = 1_000;
/// What an agent's result shows of itself: short facts, and not too many.
const FACT: usize = 48;
const FACTS: usize = 6;
/// A text this long is the agent talking, not a fact about its work.
const PROSE: usize = 80;

fn moment(iso: &str) -> Option<i64> {
    parse_time(iso).map(|at| at.timestamp_millis())
}

/// A time still counting is told to the second: its tenths would only flicker.
fn whole_seconds(ms: i64) -> i64 {
    ((ms + 500) / 1_000).max(1) * 1_000
}

/// A step that stands alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub step: Arc<Step>,
    /// The run that this step invoked and waits for. It takes the step's place.
    pub child: Option<Arc<Run>>,
    start: i64,
    /// None while it is under way.
    end: Option<i64>,
}

impl Beat {
    /// How long it took in milliseconds, or has taken at `now`.
    pub fn elapsed(&self, now: i64) -> i64 {
        match self.end {
            Some(end) => end - self.start,
            // A caller's clock can be behind the server's.
            None => whole_seconds((now - self.start).max(0)),
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        let before_end = |at: i64, end: Option<i64>| end.is_none_or(|end| at < end);
        before_end(self.start, other.end) && before_end(other.start, self.end)
    }

    /// Any wait that needs nobody.
    fn is_wait(&self) -> bool {
        self.child.is_none()
            && matches!(
                self.step.kind,
                StepKind::Sleep | StepKind::Wait | StepKind::Queue
            )
    }

    /// It is under way, and waits neither for a time nor for a person.
    pub fn works(&self) -> bool {
        self.step.is_running() && !self.is_wait() && self.step.kind != StepKind::Ask
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Quick(Vec<Arc<Step>>),
    Beat(Beat),
    /// They were under way at the same time.
    Together(Vec<Beat>),
}

impl Entry {
    pub fn beats(&self) -> &[Beat] {
        match self {
            Self::Quick(_) => &[],
            Self::Beat(beat) => std::slice::from_ref(beat),
            Self::Together(beats) => beats,
        }
    }

    /// How long all of it took in milliseconds, or has taken at `now`.
    pub fn elapsed(&self, now: i64) -> i64 {
        let start = |at: &str| moment(at).unwrap_or(now);
        match self {
            Self::Quick(steps) => {
                let first = steps.first().map_or(now, |step| start(&step.started_at));
                let last = steps.last().map_or(now, |step| {
                    start(step.ended_at.as_ref().unwrap_or(&step.started_at))
                });
                (last - first).max(0)
            }
            Self::Beat(beat) => beat.elapsed(now),
            Self::Together(beats) => {
                let first = beats.iter().map(|beat| beat.start).min().unwrap_or(now);
                match beats
                    .iter()
                    .map(|beat| beat.end)
                    .collect::<Option<Vec<_>>>()
                {
                    Some(ends) => ends.into_iter().max().unwrap_or(now) - first,
                    None => whole_seconds((now - first).max(0)),
                }
            }
        }
    }
}

/// A part of the story, as the panel beside it names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Focus {
    Step(String),
    /// The quick steps that begin with this one.
    Quick(String),
    /// A question whose step is not in the story yet.
    Question(String),
    /// The run is paused, and at no step that failed.
    Pause,
    End,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub entries: Vec<Entry>,
}

impl Feed {
    /// `children` are the runs that `run` invoked.
    pub fn new(run: &Run, steps: &[Arc<Step>], children: &[Arc<Run>]) -> Self {
        let invoked = children.iter().filter_map(|child| {
            let here = child.parent.as_deref() == Some(&run.id);
            Some((child.parent_step.as_deref().filter(|_| here)?, child))
        });
        let invoked: HashMap<&str, &Arc<Run>> = invoked.collect();
        let mut entries: Vec<Entry> = Vec::new();
        let mut start = moment(&run.started_at).unwrap_or_default();
        for step in steps {
            // The step that started an invoked run is told by the wait that follows it.
            let starts = step.name.strip_suffix("/start");
            if step.kind == StepKind::Step && starts.is_some_and(|name| invoked.contains_key(name))
            {
                continue;
            }
            // One without a time that can be read stands where the server put it.
            start = moment(&step.started_at).unwrap_or(start);
            let end = step.ended_at.as_deref().and_then(moment);
            let end = (!step.is_running()).then(|| end.unwrap_or(start).max(start));
            // A place given at once is bookkeeping too; a wait for one is not.
            let short = matches!(step.kind, StepKind::Step | StepKind::Queue)
                && step.status == StepStatus::Completed
                && step.attempts <= 1
                && end.is_some_and(|end| end - start < QUICK);
            if short {
                match entries.last_mut() {
                    Some(Entry::Quick(steps)) => steps.push(step.clone()),
                    _ => entries.push(Entry::Quick(vec![step.clone()])),
                }
                continue;
            }
            let child = invoked.get(step.name.as_str());
            let beat = Beat {
                step: step.clone(),
                child: child
                    .filter(|_| step.kind == StepKind::Wait)
                    .map(|child| (*child).clone()),
                start,
                end,
            };
            match entries.last_mut() {
                Some(Entry::Beat(last)) if last.overlaps(&beat) => {
                    let last = last.clone();
                    entries.pop();
                    entries.push(Entry::Together(vec![last, beat]));
                }
                Some(Entry::Together(beats)) if beats.iter().any(|one| one.overlaps(&beat)) => {
                    beats.push(beat);
                }
                _ => entries.push(Entry::Beat(beat)),
            }
        }
        Self { entries }
    }

    pub fn beats(&self) -> impl DoubleEndedIterator<Item = &Beat> {
        self.entries.iter().flat_map(Entry::beats)
    }

    pub fn beat(&self, name: &str) -> Option<&Beat> {
        self.beats().find(|beat| beat.step.name == name)
    }

    pub fn quick(&self, first: &str) -> Option<&[Arc<Step>]> {
        self.entries.iter().find_map(|entry| match entry {
            Entry::Quick(steps) if steps[0].name == first => Some(&steps[..]),
            _ => None,
        })
    }

    /// The step a paused run stopped at: the last that failed, unless the run went on after it,
    /// since its workflow then caught that failure (`workflowPausedBeat`).
    pub fn paused_at(&self, run: &Run) -> Option<&Beat> {
        if run.status != Status::Paused {
            return None;
        }
        let failed = |beat: &&Beat| beat.step.status == StepStatus::Failed;
        let failed = self.beats().rev().find(failed)?;
        let end = failed.end.unwrap_or(failed.start);
        let went_on = self.entries.iter().any(|entry| match entry {
            Entry::Quick(steps) => moment(&steps[0].started_at).is_some_and(|at| at >= end),
            _ => entry
                .beats()
                .iter()
                .any(|beat| !std::ptr::eq(beat, failed) && beat.start >= end),
        });
        (!went_on).then_some(failed)
    }

    /// The questions of `asked` that no step tells yet.
    pub fn untold<'a>(&self, asked: &'a [Arc<Question>]) -> Vec<&'a Arc<Question>> {
        let told = |question: &Question| {
            let beat = self.beat(&question.name);
            beat.is_some_and(|beat| beat.step.kind == StepKind::Ask && beat.step.is_running())
        };
        asked.iter().filter(|question| !told(question)).collect()
    }

    /// What the panel beside the story opens on when the user picked nothing: what led to a
    /// question that waits, where the run failed, what it came to, or what is under way.
    pub fn focus(&self, run: &Run, asked: &[Arc<Question>]) -> Option<Focus> {
        let step = |beat: &Beat| Focus::Step(beat.step.name.clone());
        let asks = |beat: &Beat| beat.step.kind == StepKind::Ask && beat.step.is_running();
        if run.ended() {
            return Some(self.came_to(run));
        }
        // Answered, a question is gone a moment before its step says that it is done.
        if !asked.is_empty() || self.beats().any(asks) {
            return self.led_to_question();
        }
        if run.status == Status::Paused {
            return Some(self.paused_at(run).map_or(Focus::Pause, step));
        }
        let running = self.beats().rev().find(|beat| beat.step.is_running());
        running.or_else(|| self.beats().next_back()).map(step)
    }

    fn last_agent(&self, wanted: impl Fn(&Step) -> bool) -> Option<&Beat> {
        let agents = self.beats().filter(|beat| {
            beat.step.kind == StepKind::Agent && !beat.step.is_running() && wanted(&beat.step)
        });
        agents.max_by_key(|beat| beat.end)
    }

    /// The last agent's reply is what a person weighs before answering; failing that, the last
    /// step that left something behind.
    fn led_to_question(&self) -> Option<Focus> {
        let told = |beat: &&Beat| {
            !beat.step.is_running() && beat.step.kind != StepKind::Ask && !beat.is_wait()
        };
        let beat = self.last_agent(|_| true);
        let beat = beat.or_else(|| self.beats().rev().find(told));
        if let Some(beat) = beat {
            return Some(Focus::Step(beat.step.name.clone()));
        }
        self.entries.iter().rev().find_map(|entry| match entry {
            Entry::Quick(steps) => Some(Focus::Quick(steps[0].name.clone())),
            _ => None,
        })
    }

    /// A run that ended opens on its result when that says more than the last answer did, else on
    /// the last agent's reply.
    fn came_to(&self, run: &Run) -> Focus {
        if run.status != Status::Completed {
            return Focus::End;
        }
        let asks = |beat: &&Beat| {
            beat.step.kind == StepKind::Ask && beat.step.status == StepStatus::Completed
        };
        let answer = self.beats().rev().find(asks);
        let answer = answer.map(|beat| Outcome::read(&beat.step.result));
        let says_more = match (&result_lines(&run.result)[..], &answer) {
            ([], _) => false,
            ([(_, line)], Some(Outcome::Answered { choice, .. })) => line != choice,
            _ => true,
        };
        let agent = self.last_agent(|step| step.status == StepStatus::Completed);
        match agent.filter(|_| !says_more) {
            Some(agent) => Focus::Step(agent.step.name.clone()),
            None => Focus::End,
        }
    }

    /// Whether `focus` is still a part of this story.
    pub fn has(&self, focus: &Focus, run: &Run, asked: &[Arc<Question>]) -> bool {
        match focus {
            Focus::Step(name) => self.beat(name).is_some(),
            Focus::Quick(first) => self.quick(first).is_some(),
            Focus::Question(name) => self.untold(asked).iter().any(|ask| ask.name == *name),
            Focus::Pause => run.status == Status::Paused && self.paused_at(run).is_none(),
            Focus::End => run.ended(),
        }
    }
}

/// What came of a question.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Answered {
        choice: String,
        reason: Option<String>,
        /// The client, tool or agent that answered; none on an answer older than this field.
        by: Option<String>,
        /// The session of the client that answered. Two devices may share a name.
        session: Option<String>,
        at: Option<String>,
    },
    Withdrawn {
        by: String,
        reason: Option<String>,
    },
    Nobody,
}

impl Outcome {
    pub fn read(result: &Value) -> Self {
        if let Some(choice) = result["choice"].as_str() {
            return Self::Answered {
                choice: choice.to_owned(),
                reason: words(&result["reason"]),
                by: words(&result["answeredBy"]),
                session: words(&result["answeredBySession"]),
                at: words(&result["answeredAt"]),
            };
        }
        let withdrawn = &result["withdrawn"];
        match withdrawn["by"].as_str() {
            Some(by) => Self::Withdrawn {
                by: by.to_owned(),
                reason: words(&withdrawn["reason"]),
            },
            None => Self::Nobody,
        }
    }

    /// "You said Merge", as the client whose session is `own` reads it.
    pub fn line(&self, own: Option<&str>) -> String {
        match self {
            Self::Answered {
                choice,
                by,
                session,
                ..
            } => {
                let mine = session.is_some() && session.as_deref() == own;
                let who = by.as_deref().filter(|_| !mine).unwrap_or("You");
                format!("{who} said {choice}")
            }
            Self::Withdrawn { by, .. } => format!("withdrawn by {by}"),
            Self::Nobody => "nobody answered".into(),
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Answered { reason, .. } | Self::Withdrawn { reason, .. } => reason.as_deref(),
            Self::Nobody => None,
        }
    }
}

/// What an agent's step has to say for itself (`workflowAgentSummary`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentSummary {
    /// Its closing words, or the longest prose of its result.
    pub said: Option<String>,
    pub facts: Vec<(String, String)>,
}

impl AgentSummary {
    pub fn of(step: &Step) -> Self {
        let trimmed = |text: &str| text.trim().to_owned();
        let said = step.said.as_deref().map(trimmed);
        match &step.result {
            Value::String(text) => Self {
                said: said.or_else(|| Some(trimmed(text)).filter(|text| !text.is_empty())),
                facts: Vec::new(),
            },
            Value::Object(fields) => {
                let long = |text: &&str| text.chars().count() >= PROSE;
                let prose = fields.values().filter_map(Value::as_str).map(str::trim);
                let prose = prose.filter(long).max_by_key(|text| text.len());
                let facts = fields
                    .iter()
                    .filter_map(|(name, value)| Some((spaced(name), fact(value)?)));
                Self {
                    said: said.or_else(|| prose.map(str::to_owned)),
                    facts: facts.take(FACTS).collect(),
                }
            }
            _ => Self {
                said,
                facts: Vec::new(),
            },
        }
    }
}

/// "prUrl" and "pr_url" as "pr url".
fn spaced(name: &str) -> String {
    let mut spaced = String::with_capacity(name.len() + 4);
    let mut small = false;
    for letter in name.chars() {
        if small && letter.is_ascii_uppercase() {
            spaced.push(' ');
        }
        small = letter.is_ascii_lowercase() || letter.is_ascii_digit();
        match letter {
            '_' | '-' if spaced.ends_with(' ') => {}
            '_' | '-' => spaced.push(' '),
            _ => spaced.extend(letter.to_lowercase()),
        }
    }
    spaced
}

fn fact(value: &Value) -> Option<String> {
    let short = |text: &str| text.chars().count() <= FACT;
    match value {
        Value::Bool(yes) => Some(if *yes { "yes" } else { "no" }.into()),
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => {
            let text = text.trim();
            let fits = !text.is_empty() && short(text) && !text.contains('\n');
            fits.then(|| text.to_owned())
        }
        Value::Array(values) if (1..=4).contains(&values.len()) => {
            let parts: Option<Vec<String>> = values.iter().map(fact).collect();
            parts
                .map(|parts| parts.join(", "))
                .filter(|text| short(text))
        }
        _ => None,
    }
}

/// A step's time in one shape down a column: 0.3s, 9.7s, 12s, then minutes (`workflowStepTime`).
pub fn step_time(ms: i64) -> String {
    if ms < 9_950 && ms % 1_000 != 0 {
        return format!("{:.1}s", ms.max(100) as f64 / 1_000.0);
    }
    let seconds = (ms + 500) / 1_000;
    if seconds < 60 {
        return format!("{seconds}s");
    }
    format_duration(ms)
}
