//! What the editor holds of a task (`DraftState`): how it is read from the server's, the schedule it
//! makes, and what becomes of it when the task changes on the server while the form is open.

use std::collections::BTreeSet;

use pluto_core::webhook_tasks::{self, Parts};
use serde_json::{Value, json};

use super::{RUN_AT_FORMAT, local_run_at};
use crate::model::ModelSelection;

/// `ScheduleMode`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Fixed,
    Once,
    Interval,
    Webhook,
    /// A kind this client does not know: shown, and saved as it was.
    Unknown,
}

/// What a run works in (`workspaceStrategy`).
#[derive(Clone)]
pub(super) struct Place {
    /// `root`, `worktree` or `existing_worktree`.
    pub kind: &'static str,
    pub base_ref: String,
    pub from_origin: bool,
    pub path: String,
}

/// When a task runs. What a webhook has more is apart.
#[derive(Clone)]
pub(super) struct Timing {
    pub mode: Mode,
    pub interval_minutes: String,
    pub time_of_day: String,
    pub weekdays: BTreeSet<u64>,
    /// Local date and time of a one-time task, as `YYYY-MM-DD HH:MM`.
    pub run_at: String,
}

pub(super) struct Draft {
    pub editing: Option<String>,
    /// The task as the server had it last; null for a new one. Where the form says otherwise, the
    /// user changed it.
    task: Value,
    pub title: String,
    pub prompt: String,
    pub enabled: bool,
    pub project_id: String,
    pub place: Place,
    pub model: Option<ModelSelection>,
    pub timing: Timing,
    pub webhook: webhook_tasks::Draft,
    // Sent back as they are: the form does not show them.
    pub thread_id: Option<String>,
    pub runtime_mode: String,
    pub interaction_mode: String,
    /// What both the user and the server changed since the form opened, each differently.
    clashing: BTreeSet<&'static str>,
    /// The webhook's addresses are shown whole.
    pub address_shown: bool,
    /// Which of them was copied last, and when.
    pub copied: Option<(usize, f64)>,
    pub rotation: Option<Rotation>,
    /// A secret was typed, and forgotten as the connection dropped.
    pub secret_lost: bool,
    pub error: Option<String>,
    /// The save on its way.
    pub saving: Option<u64>,
}

/// The replacement of a webhook's address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Rotation {
    /// To be confirmed.
    Asked,
    /// On its way, by the number of its request.
    Sent(u64),
}

/// `mine` is the server's value unless the user changed it. True when the server changed it too,
/// and otherwise.
fn settle<T: Clone + PartialEq>(mine: &mut T, read: &T, live: &T) -> bool {
    if mine == read {
        mine.clone_from(live);
    }
    mine != live && read != live
}

/// A choice and the fields of what is chosen. Two are equal when a save would write them alike:
/// the fields of what is not chosen do not count.
trait Choice: Clone + PartialEq {
    /// Both chose the same, whatever its fields.
    fn alike(&self, other: &Self) -> bool;

    /// `settle` for each field, both having chosen the same.
    fn settle_fields(&mut self, read: &Self, live: &Self) -> bool;

    /// `settle` for the whole. A choice that the user made, or whose fields they changed, stays:
    /// what they typed would else go with what the server chose. `moved` tells that the server
    /// changed it since.
    fn settle(&mut self, read: &Self, live: &Self, moved: bool) -> bool {
        if self == read {
            self.clone_from(live);
        }
        if self == live {
            false
        } else if self.alike(live) && read.alike(live) {
            self.settle_fields(read, live)
        } else {
            moved
        }
    }
}

impl PartialEq for Place {
    fn eq(&self, other: &Self) -> bool {
        self.alike(other)
            && match self.kind {
                "worktree" => {
                    self.base_ref == other.base_ref && self.from_origin == other.from_origin
                }
                "existing_worktree" => self.path == other.path,
                _ => true,
            }
    }
}

impl Choice for Place {
    fn alike(&self, other: &Self) -> bool {
        self.kind == other.kind
    }

    fn settle_fields(&mut self, read: &Self, live: &Self) -> bool {
        let clashes = [
            settle(&mut self.base_ref, &read.base_ref, &live.base_ref),
            settle(&mut self.from_origin, &read.from_origin, &live.from_origin),
            settle(&mut self.path, &read.path, &live.path),
        ];
        clashes.contains(&true)
    }
}

impl PartialEq for Timing {
    fn eq(&self, other: &Self) -> bool {
        self.alike(other)
            && match self.mode {
                Mode::Fixed => {
                    self.time_of_day == other.time_of_day && self.weekdays == other.weekdays
                }
                Mode::Once => self.run_at == other.run_at,
                Mode::Interval => self.interval_minutes == other.interval_minutes,
                Mode::Webhook | Mode::Unknown => true,
            }
    }
}

impl Choice for Timing {
    fn alike(&self, other: &Self) -> bool {
        self.mode == other.mode
    }

    fn settle_fields(&mut self, read: &Self, live: &Self) -> bool {
        let clashes = [
            settle(&mut self.time_of_day, &read.time_of_day, &live.time_of_day),
            settle(&mut self.weekdays, &read.weekdays, &live.weekdays),
            settle(
                &mut self.interval_minutes,
                &read.interval_minutes,
                &live.interval_minutes,
            ),
            settle(&mut self.run_at, &read.run_at, &live.run_at),
        ];
        clashes.contains(&true)
    }
}

impl Draft {
    pub fn new(project_id: String, model: Option<ModelSelection>) -> Self {
        Self {
            editing: None,
            task: Value::Null,
            title: String::new(),
            prompt: String::new(),
            enabled: true,
            project_id,
            place: Place {
                kind: "worktree",
                base_ref: "main".into(),
                from_origin: true,
                path: String::new(),
            },
            model,
            timing: Timing {
                mode: Mode::Fixed,
                interval_minutes: "15".into(),
                time_of_day: "09:00".into(),
                weekdays: [1, 2, 3, 4, 5].into_iter().collect(),
                run_at: String::new(),
            },
            webhook: webhook_tasks::Draft::read(&Value::Null),
            thread_id: None,
            runtime_mode: "full-access".into(),
            interaction_mode: "default".into(),
            clashing: BTreeSet::new(),
            address_shown: false,
            copied: None,
            rotation: None,
            secret_lost: false,
            error: None,
            saving: None,
        }
    }

    /// `taskToDraft`.
    pub fn from_task(task: &Value) -> Self {
        let schedule = &task["schedule"];
        let strategy = &task["workspaceStrategy"];
        let weekdays: BTreeSet<u64> = schedule["weekdays"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        Self {
            editing: task["id"].as_str().map(str::to_owned),
            task: task.clone(),
            title: text(&task["title"]),
            prompt: text(&task["prompt"]),
            enabled: task["enabled"] == true,
            project_id: text(&task["projectId"]),
            place: Place {
                kind: match strategy["type"].as_str() {
                    Some("root") => "root",
                    Some("existing_worktree") => "existing_worktree",
                    _ => "worktree",
                },
                base_ref: strategy["baseRef"].as_str().unwrap_or("main").to_owned(),
                from_origin: if strategy["type"] == "worktree" {
                    strategy["startFromOrigin"] == true
                } else {
                    true
                },
                path: text(&strategy["worktreePath"]),
            },
            model: serde_json::from_value(task["modelSelection"].clone()).ok(),
            timing: Timing {
                mode: match schedule["type"].as_str() {
                    Some("interval") => Mode::Interval,
                    Some("webhook") => Mode::Webhook,
                    Some("once") => Mode::Once,
                    Some("fixed_time") => Mode::Fixed,
                    _ => Mode::Unknown,
                },
                interval_minutes: schedule["everyMs"]
                    .as_f64()
                    .map(|ms| format!("{}", (ms / 60_000.0).max(1.0)))
                    .unwrap_or_else(|| "15".into()),
                time_of_day: schedule["timeOfDay"].as_str().unwrap_or("09:00").to_owned(),
                weekdays: if weekdays.is_empty() {
                    (0..7).collect()
                } else {
                    weekdays
                },
                run_at: local_run_at(schedule),
            },
            webhook: webhook_tasks::Draft::read(schedule),
            thread_id: task["threadId"].as_str().map(str::to_owned),
            runtime_mode: task["runtimeMode"]
                .as_str()
                .unwrap_or("full-access")
                .to_owned(),
            interaction_mode: task["interactionMode"]
                .as_str()
                .unwrap_or("default")
                .to_owned(),
            ..Self::new(String::new(), None)
        }
    }

    /// The schedule as the server has it; null for a new task.
    pub fn stored(&self) -> &Value {
        &self.task["schedule"]
    }

    /// Takes what changed of the task on the server. Where the user changed nothing the form is as
    /// the server has it; where both did, each differently, it stays the user's: see `clashes`.
    pub fn follow(&mut self, task: &Value) {
        // What this form is saving comes back in the list before the answer does.
        if self.saving.is_some() || self.task == *task {
            return;
        }
        let (read, live) = (Self::from_task(&self.task), Self::from_task(task));
        settle(&mut self.enabled, &read.enabled, &live.enabled);
        let moved = read.place != live.place;
        let clashes = [
            ("name", settle(&mut self.title, &read.title, &live.title)),
            (
                "prompt",
                settle(&mut self.prompt, &read.prompt, &live.prompt),
            ),
            (
                "project",
                settle(&mut self.project_id, &read.project_id, &live.project_id),
            ),
            (
                "workspace",
                self.place.settle(&read.place, &live.place, moved),
            ),
            ("model", settle(&mut self.model, &read.model, &live.model)),
        ];
        let clashes = clashes.into_iter().filter(|(_, clash)| *clash);
        self.clashing.extend(clashes.map(|(name, _)| name));
        self.follow_schedule(&read, &live);
        self.thread_id = live.thread_id;
        self.runtime_mode = live.runtime_mode;
        self.interaction_mode = live.interaction_mode;
        self.task.clone_from(task);
    }

    fn follow_schedule(&mut self, read: &Self, live: &Self) {
        let hook = |draft: &Self| draft.timing.mode == Mode::Webhook;
        let moved = read.stored() != live.stored();
        if hook(self) && !hook(live) && self.webhook.changed() != Parts::default() {
            // What the user changed of the webhook would go with it: it stays whole, to be another.
            if moved {
                self.clashing.insert("schedule");
            }
            return;
        }
        if self.timing.settle(&read.timing, &live.timing, moved) {
            self.clashing.insert("schedule");
        }
        let both = self.webhook.follow(live.stored());
        let parts = parts(both).into_iter().filter(|(_, clash)| *clash);
        self.clashing.extend(parts.map(|(name, _)| name));
    }

    /// What a save would write over a change made on the server while the form was open.
    pub fn clashes(&self) -> Vec<&'static str> {
        if self.clashing.is_empty() {
            return Vec::new();
        }
        let live = Self::from_task(&self.task);
        let hook = self.timing.mode == Mode::Webhook;
        let changed = if hook {
            self.webhook.changed()
        } else {
            Parts::default()
        };
        let differs = [
            ("name", self.title != live.title),
            ("prompt", self.prompt != live.prompt),
            ("project", self.project_id != live.project_id),
            ("workspace", self.place != live.place),
            ("model", self.model != live.model),
            ("schedule", self.timing != live.timing),
        ];
        let differs = differs.into_iter().chain(parts(changed));
        differs
            .filter(|(name, differs)| *differs && self.clashing.contains(name))
            .map(|(name, _)| name)
            .collect()
    }

    /// Drops the blanks around what was typed, as the server does: what it says of the task once
    /// it is saved is then no change made elsewhere.
    pub fn trim(&mut self) {
        let (place, timing) = (&mut self.place, &mut self.timing);
        for text in [
            &mut self.title,
            &mut self.prompt,
            &mut place.base_ref,
            &mut place.path,
            &mut timing.interval_minutes,
            &mut timing.time_of_day,
            &mut timing.run_at,
        ] {
            *text = text.trim().to_owned();
        }
        if place.base_ref.is_empty() {
            place.base_ref = "main".into();
        }
    }

    /// `scheduleFromDraft`; `Err` names what is wrong.
    pub fn schedule(&self) -> Result<Value, String> {
        let timing = &self.timing;
        match timing.mode {
            Mode::Webhook => self.webhook.schedule(),
            Mode::Once => {
                let stored = self.stored();
                if stored["type"] == "once" && timing.run_at.trim() == local_run_at(stored) {
                    return Ok(stored.clone());
                }
                let at = chrono::NaiveDateTime::parse_from_str(timing.run_at.trim(), RUN_AT_FORMAT)
                    .map_err(|_| "Enter the date and time as YYYY-MM-DD HH:MM.".to_owned())?
                    .and_local_timezone(chrono::Local)
                    .earliest()
                    .ok_or("This time does not exist that day: the clocks change.")?
                    .to_utc();
                let mut schedule = self.kept("once");
                schedule["runAt"] = json!(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
                Ok(schedule)
            }
            Mode::Unknown => Ok(self.stored().clone()),
            Mode::Interval => {
                let minutes: f64 = timing.interval_minutes.trim().parse().unwrap_or(0.0);
                let every = (minutes * 60_000.0).round();
                if every.is_nan() || every < 60_000.0 {
                    return Err("Enter an interval of at least one minute.".into());
                }
                let mut schedule = self.kept("interval");
                schedule["everyMs"] = json!(every as u64);
                Ok(schedule)
            }
            Mode::Fixed => {
                let time = if timing.time_of_day.trim().is_empty() {
                    "09:00".to_owned()
                } else {
                    timing.time_of_day.trim().to_owned()
                };
                let valid = time.len() == 5
                    && time.as_bytes()[2] == b':'
                    && time[..2].parse::<u8>().is_ok_and(|h| h < 24)
                    && time[3..].parse::<u8>().is_ok_and(|m| m < 60);
                if !valid {
                    return Err("Enter the time as HH:MM.".into());
                }
                let every_day = timing.weekdays.is_empty() || timing.weekdays.len() == 7;
                let mut schedule = self.kept("fixed_time");
                schedule["timeOfDay"] = json!(time);
                if every_day {
                    schedule.as_object_mut().map(|s| s.remove("weekdays"));
                } else {
                    schedule["weekdays"] = json!(timing.weekdays.iter().collect::<Vec<_>>());
                }
                Ok(schedule)
            }
        }
    }

    /// The stored schedule when it is of `kind`, so that fields the editor does not show survive an
    /// edit; an empty one otherwise.
    fn kept(&self, kind: &str) -> Value {
        if self.stored()["type"] == kind {
            self.stored().clone()
        } else {
            json!({"type": kind})
        }
    }
}

/// The parts of a webhook as the form names them.
fn parts(parts: Parts) -> [(&'static str, bool); 3] {
    [
        ("filters", parts.filters),
        ("repeated requests", parts.repeats),
        ("signature", parts.signature),
    ]
}
