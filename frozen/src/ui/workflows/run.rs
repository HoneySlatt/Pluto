//! One run (`WorkflowRunFeed.tsx`): where it stands, its steps so far, and what happened at the
//! one that is picked.
//!
//! Resuming a run starts its agents again, and stopping one cannot be undone: both ask first.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, CornerRadius, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo,
    WidgetType,
};
use pluto_core::timeline::{format_duration, parse_time};
use pluto_core::workflows::{
    AgentSummary, Beat, Call, Detail, Entry, Feed, Focus, Node, Outcome, Row, Run, Status, Step,
    StepKind, StepStatus, Tone, result_lines, step_time,
};

use super::parts::{
    ACTION, Column, Linked, ago, button_before, empty, key_cap, lines, linked, tone_colour,
    workflow_mark,
};
use super::{Dialog, Shown, text};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{Button, Look, hairline, show_focus};
use crate::ui::widgets;

const PAD: f32 = 20.0;
/// From this width, what happened stands beside the steps instead of under them.
const BESIDE: f32 = 672.0;
/// The column of the steps' marks.
const MARKS: f32 = 30.0;
const LINE: f32 = 32.0;

/// How a step is marked on the rail.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Working,
    /// A person's turn.
    Input,
    Quiet,
    Done,
    Failed,
    Ended,
}

/// A small mark before a step's name.
enum Lead {
    /// The agent's provider.
    Driver(String),
    Workflow(String),
}

/// One line of the steps so far.
struct Line {
    mark: Mark,
    /// It ran beside others, under the line that counts them.
    beside: bool,
    lead: Option<Lead>,
    name: String,
    /// What came of it, and whether that is a failure.
    aside: Option<(String, bool)>,
    /// What it does now.
    verb: Option<(String, Tone)>,
    time: String,
    /// What a click shows; none for the line that counts the steps under it.
    focus: Option<Focus>,
}

/// Where a line is drawn, and what it leads to there.
struct Stand {
    place: Rect,
    /// The user picked it.
    picked: bool,
    /// What happened at it shows.
    current: bool,
    /// It shows beside the steps, rather than under them.
    beside: bool,
}

impl Line {
    fn new(mark: Mark, name: String, focus: Focus) -> Self {
        Self {
            mark,
            beside: false,
            lead: None,
            name,
            aside: None,
            verb: None,
            time: String::new(),
            focus: Some(focus),
        }
    }
}

fn is_wait(beat: &Beat) -> bool {
    beat.child.is_none()
        && matches!(
            beat.step.kind,
            StepKind::Sleep | StepKind::Wait | StepKind::Queue
        )
}

fn queued(step: &Step) -> String {
    match step.ahead {
        None | Some(0) => "queued, next in line".into(),
        Some(ahead) => format!("queued, {ahead} ahead"),
    }
}

/// How long until `iso`; none once it passed, or when it cannot be read.
fn until(iso: Option<&str>, now: i64) -> Option<i64> {
    let left = parse_time(iso?)?.timestamp_millis() - now;
    (left > 0).then(|| ((left + 500) / 1_000).max(1) * 1_000)
}

fn wakes(step: &Step, now: i64) -> String {
    match until(step.detail.as_deref(), now) {
        Some(left) => format!("wakes in {}", format_duration(left)),
        None => "about to wake".into(),
    }
}

fn end_word(status: &Status) -> &str {
    match status {
        Status::Completed => "Finished",
        Status::Stopped => "Stopped",
        Status::Skipped => "Skipped",
        Status::Cancelled => "Cancelled",
        Status::Unknown(word) => word,
        Status::Running | Status::Waiting | Status::Paused => "Ended",
    }
}

fn told_line(result: &serde_json::Value) -> Option<String> {
    let (name, value) = result_lines(result).into_iter().next()?;
    let value = value.lines().next().unwrap_or_default().to_owned();
    Some(name.map_or(value.clone(), |name| format!("{name}: {value}")))
}

/// Everything about the run in view, as this frame draws it.
struct View {
    node: Node,
    detail: Option<Detail>,
    feed: Feed,
    /// The run's own end once it ended, else now.
    now: i64,
}

impl View {
    fn child(&self, run: &Run) -> Option<&Node> {
        self.node
            .children
            .iter()
            .find(|child| child.run.id == run.id)
    }

    fn asks(&self, step: &Step) -> bool {
        let questions = self.node.questions.iter();
        step.is_running() && questions.into_iter().any(|ask| ask.name == step.name)
    }
}

impl App {
    /// What the agent of a step does, as its thread says, and whether that waits for the user.
    fn agent_state(&self, step: &Step) -> (&'static str, bool) {
        let thread = step.thread.as_ref().filter(|one| self.thread_is_here(one));
        let threads = &self.state.threads;
        let thread = thread.and_then(|thread| threads.iter().find(|one| one.id == thread.id));
        let Some(thread) = thread else {
            return ("working", false);
        };
        if thread.waits_for_input() {
            return ("Asks you", true);
        }
        if thread.has_pending_approvals || thread.pending_subagent_request.is_some() {
            return ("waits for your approval", true);
        }
        let status = thread
            .runtime
            .as_ref()
            .map(|runtime| runtime.status.as_str());
        match status {
            Some("preparing" | "starting") => ("starting", false),
            _ => ("working", false),
        }
    }

    /// Whether `call` on a run may go: not twice, nor for what the list said before the connection
    /// came back.
    fn can_change_run(&self, call: &Call) -> bool {
        let state = &self.workflows;
        let busy = state.is_calling(|sent| sent == call);
        !busy && state.live.loaded && self.access.may(call.scope())
    }

    /// The model of a step's agent, and the provider that runs it.
    fn agent_model(&self, step: &Step) -> (Option<String>, Option<String>) {
        let thread = step.thread.as_ref();
        let threads = &self.state.threads;
        let thread = thread.and_then(|thread| threads.iter().find(|one| one.id == thread.id));
        let Some(thread) = thread else {
            return (None, None);
        };
        let selection = &thread.model_selection;
        let model = Some(self.model_label(selection).0).filter(|model| !model.is_empty());
        (model, self.provider_driver(&selection.instance_id))
    }

    /// The run `shown` names, from its title down.
    pub(super) fn run_view(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        row: Option<&Row>,
        shown: &Shown,
        narrow: bool,
    ) {
        let read = self
            .workflows
            .run
            .as_ref()
            .filter(|run| run.id == shown.run);
        let failure = read.and_then(|run| run.failure.clone());
        let detail = read.and_then(|run| run.detail.clone());
        let Some(node) = self.workflows.node(&shown.run).cloned() else {
            return self.missing_run(ui, area, failure);
        };
        let run = &node.run;
        let ended = run.ended_at.as_deref().and_then(parse_time);
        let now = match ended {
            Some(ended) => ended.timestamp_millis(),
            None => self.now.timestamp_millis(),
        };
        let feed = detail.as_ref().map(|detail| {
            // The list may hold runs that this one invoked since.
            let children = node.children.iter().map(|child| child.run.clone());
            let children: Vec<Arc<Run>> = children.chain(detail.children.iter().cloned()).collect();
            Feed::new(run, &detail.steps, &children)
        });
        let view = View {
            node: node.clone(),
            detail,
            feed: feed.unwrap_or_default(),
            now,
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt("run"));
        child.set_clip_rect(area.intersect(ui.clip_rect()));
        ScrollArea::vertical()
            .id_salt(("workflow-run", &shown.run))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                self.scroll_by_keys(ui);
                let origin = ui.max_rect().min;
                let width = area.width() - 2.0 * PAD;
                let mut column = Column::new(area.left() + PAD, origin.y + 16.0, width);
                self.run_header(ui, &mut column, row, shown, &view, narrow);
                self.run_body(ui, &mut column, shown, &view, failure.as_deref());
                let size = Vec2::new(area.width() - 1.0, column.y + 40.0 - origin.y);
                ui.allocate_rect(Rect::from_min_size(origin, size), Sense::hover());
            });
        // A step that works counts its seconds; the rest is told to the half minute, as elsewhere.
        let counts = |iso: Option<&str>| until(iso, now).is_some_and(|left| left < 60_000);
        let ticks = view.feed.beats().any(|beat| {
            beat.works() || (beat.step.is_running() && counts(beat.step.detail.as_deref()))
        });
        if !view.node.run.ended() && (ticks || counts(view.node.run.resumes_at.as_deref())) {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    fn missing_run(&mut self, ui: &Ui, area: Rect, failure: Option<String>) {
        let Some(failure) = failure else {
            let place = Rect::from_min_size(area.min + Vec2::splat(16.0), Vec2::new(200.0, 16.0));
            let muted = theme::muted_foreground();
            let small = font(12.0, Weight::Regular);
            widgets::text_in(ui, place, "Loading the run\u{2026}", small, muted);
            return;
        };
        if empty(
            ui,
            area,
            "This run is not here",
            &failure,
            &["Back to the runs"],
        )
        .is_some()
        {
            self.workflows.detour = None;
            self.workflows.picked = None;
            self.workflows.reading = false;
        }
    }

    fn run_header(
        &mut self,
        ui: &Ui,
        column: &mut Column,
        row: Option<&Row>,
        shown: &Shown,
        view: &View,
        narrow: bool,
    ) {
        let run = &view.node.run;
        let muted = theme::muted_foreground();
        if shown.over || narrow {
            let label = match (&shown.ask, shown.over) {
                (Some(_), true) => "Back to decision",
                (None, true) => "Back",
                (_, false) => "Back to the list",
            };
            let back = Button::new(label, Look::Plain).icon("arrow-left");
            let line = column.row(ACTION);
            let id = ui.id().with("workflow-back");
            let at = line.min - Vec2::new(8.0, 0.0);
            if back.show(ui, at, id).clicked() {
                if shown.over {
                    self.workflows.detour = None;
                } else {
                    self.workflows.reading = false;
                }
            }
            if !narrow {
                key_cap(ui, at.x + back.width(ui) + 4.0, line.center().y, "Esc");
            }
            column.y += 6.0;
        }
        if let Some(ask) = shown.ask.as_ref().filter(|_| shown.over) {
            let kind = ask.kind.as_deref().unwrap_or_default();
            let kind = self.workflows.live.listing.kind_label(kind);
            let mut told = vec![kind.to_owned()];
            if ask.title.trim() != run.title.trim() {
                told.push(ask.title.clone());
            }
            told.push(format!("asked {}", ago(&ask.asked_at, self.now)));
            column.small(ui, "run-question", &told.join(" \u{b7} "));
            column.y += 6.0;
        }
        if let Some(parent) = &run.parent {
            let title = self
                .workflows
                .node(parent)
                .map(|node| node.run.title.clone());
            let label = match title {
                Some(title) => format!("Part of {title}"),
                None => "Part of another run".into(),
            };
            let line = column.row(20.0);
            if text_link(ui, line, "run-parent", &label) {
                let parent = parent.clone();
                self.workflows.open_run(&parent);
            }
        }

        let (word, tone) = view.node.state();
        let small = font(12.0, Weight::Medium);
        let told = widgets::text_width(ui, word, small.clone()) + 18.0;
        let top = column.y;
        let mut right = column.right();
        if !run.ended() {
            let cancel = Call::Cancel {
                run: run.id.clone(),
            };
            let able = self.can_change_run(&cancel);
            let stop = Button::new("Stop", Look::Danger)
                .named("Cancel run")
                .icon("square")
                .enabled(able);
            let id = ui.id().with("run-stop");
            let (response, end) = button_before(ui, right, top, id, &stop);
            if response.clicked() {
                self.workflows.dialog = Some(Dialog::Cancel(run.id.clone()));
            }
            right = end - 4.0;
        }
        let state = Rect::from_min_size(Pos2::new(right - told, top), Vec2::new(told, ACTION));
        let colour = tone_colour(tone);
        match tone {
            Tone::Working => {
                let dot = Pos2::new(state.left() + 6.0, state.center().y);
                ui.painter().circle_filled(dot, 3.0, colour);
            }
            Tone::Done => {
                let mark = Rect::from_min_size(state.min, Vec2::new(14.0, ACTION));
                theme::paint_icon(ui, "check", mark, 12.0, colour);
            }
            _ => {}
        }
        let words = Rect::from_min_max(Pos2::new(state.left() + 17.0, top), state.max);
        widgets::text_in(ui, words, word, small, colour);
        let bold = font(16.0, Weight::SemiBold);
        let mut title = Column::new(column.left, top, state.left() - 8.0 - column.left);
        let id = ("run-title", &run.id);
        title.text(ui, id, &run.title, bold, theme::foreground());
        column.y = title.y + 4.0;

        let started = parse_time(&run.started_at).map(|at| at.timestamp_millis());
        let ran = started.map(|started| format_duration((view.now - started).max(0)));
        let mut about = vec![
            run.workflow.clone(),
            format!("started {}", ago(&run.started_at, self.now)),
        ];
        match ran {
            _ if run.status == Status::Paused => {}
            Some(ran) if run.ended() => about.push(format!("took {ran}")),
            Some(ran) => about.push(format!("{ran} so far")),
            None => {}
        }
        if run.retired {
            about.push("its version is no longer registered".into());
        }
        if self.workflows.run.as_ref().is_some_and(|run| {
            let detail = run.detail.as_ref();
            detail.is_some_and(|detail| detail.unread)
        }) {
            about.push("some of it is in a form that Pluto cannot read".into());
        }
        workflow_mark(ui, column.at(), &run.workflow);
        let about = lines(
            ui,
            &about.join(" \u{b7} "),
            font(12.0, Weight::Regular),
            muted,
            column.width - 22.0,
            4,
        );
        let height = about.size().y;
        ui.painter()
            .galley(column.at() + Vec2::new(22.0, 0.0), about, muted);
        column.y += height;
        let links = self.workflow_links(row, shown);
        if !links.is_empty() {
            column.y += 8.0;
            if let Some(target) = linked(ui, column, "run-links", &links, true) {
                self.open_workflow_link(target);
            }
        }
    }

    fn run_body(
        &mut self,
        ui: &mut Ui,
        column: &mut Column,
        shown: &Shown,
        view: &View,
        failure: Option<&str>,
    ) {
        let run = &view.node.run;
        // The question under the run is answered there.
        let below = shown.ask.as_ref().map(|ask| ask.key());
        let others = view.node.questions.iter();
        let others = others.filter(|ask| Some(ask.key()) != below || !shown.over);
        for ask in others {
            column.y += 16.0;
            self.question_link(ui, column, ask);
        }
        if let Some(failure) = failure {
            column.y += 16.0;
            let colour = theme::error_foreground();
            let small = font(12.0, Weight::Regular);
            column.text(ui, "run-failure", failure, small, colour);
        }
        if view.detail.is_none() {
            if failure.is_none() {
                column.y += 16.0;
                column.small(ui, "run-loading", "Loading steps\u{2026}");
            }
            if run.status == Status::Paused {
                column.y += 16.0;
                self.pause_card(ui, column, view, None);
            }
            return;
        }
        let asked = &view.node.questions[..];
        let picked = self.workflows.step.as_ref();
        let picked = picked.filter(|(of, focus)| *of == run.id && view.feed.has(focus, run, asked));
        let picked = picked.map(|(_, focus)| focus.clone());
        let focus = picked.clone().or_else(|| view.feed.focus(run, asked));
        column.y += 16.0;
        let beside = column.width >= BESIDE;
        let steps = if beside {
            (column.width * 0.4).max(380.0).min(column.width - 280.0)
        } else {
            column.width
        };
        let mut left = Column::new(column.left, column.y, steps);
        self.steps(ui, &mut left, view, picked.as_ref(), focus.as_ref(), beside);
        let mut right = if beside {
            let edge = left.right() + 16.0;
            Column::new(edge + 24.0, column.y, column.right() - edge - 24.0)
        } else {
            left.y += 12.0;
            hairline(ui, column.left, column.right(), left.y);
            Column::new(column.left, left.y + 16.0, column.width)
        };
        let top = right.y;
        match &focus {
            Some(focus) => self.what_happened(ui, &mut right, view, focus),
            None => right.small(ui, "nothing-yet", "Nothing yet."),
        }
        if beside {
            let edge = left.right() + 16.0;
            let line = Rect::from_min_max(
                Pos2::new(edge, top),
                Pos2::new(edge + 1.0, right.y.max(left.y)),
            );
            ui.painter().rect_filled(line, 0.0, theme::border());
        }
        column.y = right.y.max(left.y);
    }

    /// A question open in the run, and the way to where it is answered.
    fn question_link(
        &mut self,
        ui: &Ui,
        column: &mut Column,
        ask: &Arc<pluto_core::workflows::Question>,
    ) {
        let line = column.row(40.0);
        let stroke = Stroke::new(1.0, theme::alpha(theme::warning(), 0.4));
        let radius = CornerRadius::same(8);
        let fill = theme::alpha(theme::warning(), 0.06);
        ui.painter()
            .rect(line, radius, fill, stroke, egui::StrokeKind::Inside);
        let go = Button::new("Go to decision", Look::Primary);
        let id = ui.id().with(("go-to-decision", ask.key()));
        let top = line.center().y - ACTION / 2.0;
        let (response, end) = button_before(ui, line.right() - 8.0, top, id, &go);
        if response.clicked() {
            self.workflows.go_to_question(ask);
        }
        let medium = font(12.0, Weight::Medium);
        let place = Rect::from_min_max(line.min + Vec2::new(12.0, 0.0), line.max);
        let words = widgets::text_in(ui, place, "Needs you", medium, theme::warning_foreground());
        let place = Rect::from_min_max(
            Pos2::new(place.left() + words + 10.0, line.top()),
            Pos2::new(end - 4.0, line.bottom()),
        );
        let regular = font(14.0, Weight::Regular);
        widgets::text_in(ui, place, &ask.title, regular, theme::foreground());
    }

    /// The steps so far, each a line to pick.
    fn steps(
        &mut self,
        ui: &Ui,
        column: &mut Column,
        view: &View,
        picked: Option<&Focus>,
        current: Option<&Focus>,
        beside: bool,
    ) {
        let lines = self.step_lines(view);
        if lines.is_empty() {
            return;
        }
        let height = |line: &Line| if line.beside { 28.0 } else { LINE };
        let rail = column.left + 10.0;
        let first = column.y + height(&lines[0]) / 2.0;
        let until_last = lines[..lines.len() - 1].iter().map(height).sum::<f32>();
        let last = column.y + until_last + height(&lines[lines.len() - 1]) / 2.0;
        let edge = Stroke::new(2.0, theme::border());
        ui.painter().vline(rail, first..=last, edge);
        if !view.node.run.ended() {
            // More is to come.
            let ends = [Pos2::new(rail, last), Pos2::new(rail, last + 34.0)];
            let dashes = egui::Shape::dashed_line(&ends, edge, 3.0, 3.0);
            ui.painter().extend(dashes);
        }
        let mut clicked = None;
        for (index, line) in lines.iter().enumerate() {
            let place = column.row(height(line));
            let id = ui.id().with(("step", index, &line.name));
            let is = |focus: Option<&Focus>| line.focus.is_some() && focus == line.focus.as_ref();
            let stand = Stand {
                place,
                picked: is(picked),
                current: is(current),
                beside,
            };
            if self.step_line(ui, id, line, &stand) {
                clicked = line.focus.clone();
            }
        }
        if !view.node.run.ended() {
            column.y += 20.0;
        }
        let Some(focus) = clicked else {
            return;
        };
        let name = match &focus {
            Focus::Step(name) | Focus::Question(name) => Some(name),
            _ => None,
        };
        let asked = view
            .node
            .questions
            .iter()
            .find(|ask| Some(&ask.name) == name);
        match asked {
            // It is answered in one place.
            Some(ask) => self.workflows.go_to_question(ask),
            None => self.workflows.step = Some((view.node.run.id.clone(), focus)),
        }
    }

    fn step_lines(&self, view: &View) -> Vec<Line> {
        let run = &view.node.run;
        let mut lines = Vec::new();
        for entry in &view.feed.entries {
            match entry {
                Entry::Quick(steps) => {
                    let names: Vec<&str> = steps.iter().map(|step| step.name.as_str()).collect();
                    let name = match names.len() {
                        0..=2 => names.join(" \u{b7} "),
                        more => format!("{} and {} more", names[..2].join(" \u{b7} "), more - 2),
                    };
                    lines.push(Line {
                        time: step_time(entry.elapsed(view.now)),
                        ..Line::new(Mark::Done, name, Focus::Quick(names[0].to_owned()))
                    });
                }
                Entry::Beat(beat) => lines.push(self.beat_line(view, beat)),
                Entry::Together(beats) => {
                    let running = beats.iter().filter(|beat| beat.step.is_running()).count();
                    let mark = if beats.iter().any(|beat| view.asks(&beat.step)) {
                        Mark::Input
                    } else if beats.iter().any(Beat::works) {
                        Mark::Working
                    } else if running > 0 {
                        Mark::Quiet
                    } else if beats
                        .iter()
                        .any(|beat| beat.step.status == StepStatus::Failed)
                    {
                        Mark::Failed
                    } else {
                        Mark::Done
                    };
                    let works = beats.iter().any(Beat::works);
                    lines.push(Line {
                        focus: None,
                        verb: works.then(|| (format!("{running} running"), Tone::Working)),
                        time: step_time(entry.elapsed(view.now)),
                        ..Line::new(mark, format!("{} in parallel", beats.len()), Focus::End)
                    });
                    lines.extend(beats.iter().map(|beat| Line {
                        beside: true,
                        ..self.beat_line(view, beat)
                    }));
                }
            }
        }
        for ask in view.feed.untold(&view.node.questions) {
            lines.push(Line {
                verb: Some(("Asks you".into(), Tone::Input)),
                ..Line::new(
                    Mark::Input,
                    ask.name.clone(),
                    Focus::Question(ask.name.clone()),
                )
            });
        }
        if run.status == Status::Paused && view.feed.paused_at(run).is_none() {
            lines.push(Line::new(Mark::Failed, "Paused".into(), Focus::Pause));
        }
        // A run that finished needs no line for it: the header says so.
        if run.ended() && run.status != Status::Completed {
            lines.push(Line {
                aside: run.detail.clone().map(|detail| (detail, false)),
                ..Line::new(Mark::Ended, end_word(&run.status).to_owned(), Focus::End)
            });
        }
        lines
    }

    fn beat_line(&self, view: &View, beat: &Beat) -> Line {
        let step = &beat.step;
        let running = step.is_running();
        let agent = step.kind == StepKind::Agent;
        let child = beat.child.as_ref();
        let child_now = child.and_then(|child| Some(view.child(child)?.now()));
        let (live, agent_asks) = if agent && running {
            self.agent_state(step)
        } else {
            ("working", false)
        };
        // Answered, the question goes a moment before its step says that it is done.
        let needs_you = running && (agent_asks || step.kind == StepKind::Ask);
        let mark = match &step.status {
            StepStatus::Failed => Mark::Failed,
            _ if needs_you => Mark::Input,
            StepStatus::Running if is_wait(beat) => Mark::Quiet,
            StepStatus::Running => Mark::Working,
            StepStatus::Completed => Mark::Done,
            StepStatus::Unknown(_) => Mark::Quiet,
        };
        let verb = match (&step.kind, child) {
            _ if !running => None,
            (_, Some(_)) => Some(child_now.clone().unwrap_or_else(|| "running".into())),
            (StepKind::Agent, _) => Some(live.to_owned()),
            (StepKind::Ask, _) => view.asks(step).then(|| "Asks you".to_owned()),
            (StepKind::Sleep, _) => Some(wakes(step, view.now)),
            (StepKind::Wait, _) => Some("waiting".into()),
            (StepKind::Queue, _) => Some(queued(step)),
            (StepKind::Step | StepKind::Unknown(_), _) => Some("running".into()),
        };
        let tone = if needs_you {
            Tone::Input
        } else if is_wait(beat) {
            Tone::Quiet
        } else {
            Tone::Working
        };
        let said = agent.then(|| AgentSummary::of(step).said).flatten();
        let aside = match (&step.status, &step.kind, child) {
            (StepStatus::Failed, ..) => {
                let why = step.detail.as_deref().unwrap_or("failed");
                Some((text::one_line(why), true))
            }
            (StepStatus::Unknown(word), ..) => Some((word.clone(), false)),
            (StepStatus::Running, ..) => None,
            (_, _, Some(_)) => child_now.map(|now| (now, false)),
            (_, StepKind::Agent, _) => {
                let said = said.as_deref().map(text::one_line);
                said.or_else(|| self.agent_model(step).0)
                    .map(|line| (line, false))
            }
            (_, StepKind::Ask, _) => {
                let line = Outcome::read(&step.result).line(self.workflows.session.as_deref());
                Some((line, false))
            }
            (_, StepKind::Sleep | StepKind::Wait | StepKind::Queue, _) => None,
            _ => told_line(&step.result).map(|line| (line, false)),
        };
        let aside = aside.or_else(|| {
            let model = (agent && running).then(|| self.agent_model(step).0);
            model.flatten().map(|model| (model, false))
        });
        let lead = match child {
            Some(child) => Some(Lead::Workflow(child.workflow.clone())),
            None if agent => self.agent_model(step).1.map(Lead::Driver),
            None => None,
        };
        let name = child.map_or(&step.name, |child| &child.title).clone();
        Line {
            lead,
            aside,
            verb: verb.map(|verb| (verb, tone)),
            time: step_time(beat.elapsed(view.now)),
            ..Line::new(mark, name, Focus::Step(step.name.clone()))
        }
    }

    /// Returns whether it was clicked.
    fn step_line(&self, ui: &Ui, id: egui::Id, line: &Line, stand: &Stand) -> bool {
        let Stand {
            place,
            picked,
            current,
            beside,
        } = *stand;
        let sense = if line.focus.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(place, id, sense);
        if line.focus.is_some() {
            response
                .widget_info(|| WidgetInfo::selected(WidgetType::Button, true, picked, &line.name));
        }
        let middle = place.center().y;
        let rail = place.left() + 10.0;
        let mut left = place.left() + MARKS;
        if line.beside {
            let edge = Stroke::new(2.0, theme::border());
            ui.painter().hline(rail..=left + 2.0, middle, edge);
            left += 14.0;
        }
        let lit = Rect::from_min_max(
            Pos2::new(left - 6.0, place.top() + 1.0),
            Pos2::new(place.right(), place.bottom() - 1.0),
        );
        let hovered = line.focus.is_some() && response.hovered();
        if picked || hovered {
            let fill = theme::overlay(if picked { 0.08 } else { 0.04 });
            ui.painter().rect_filled(lit, CornerRadius::same(8), fill);
        }
        let center = Pos2::new(if line.beside { left - 6.0 } else { rail }, middle);
        paint_mark(ui, center, line.mark, line.beside);

        let muted = theme::muted_foreground();
        let small = font(12.0, Weight::Regular);
        let mut right = place.right() - 6.0;
        if beside {
            if picked || current {
                let arrow = Rect::from_min_size(
                    Pos2::new(right - 12.0, place.top()),
                    Vec2::new(12.0, place.height()),
                );
                theme::paint_icon(ui, "chevron-right", arrow, 12.0, muted);
            }
            right -= 16.0;
        }
        let time = widgets::tabular_width(ui, &line.time, small.clone());
        let at = Pos2::new(right - time, middle - 8.0);
        widgets::tabular_text(ui, at, &line.time, small.clone(), muted, 16.0);
        right -= time.max(36.0) + 10.0;
        let room = right - left;
        if let Some((verb, tone)) = &line.verb {
            let width = widgets::text_width(ui, verb, small.clone()).min(room * 0.5);
            let place = Rect::from_min_max(
                Pos2::new(right - width - 1.0, place.top()),
                Pos2::new(right, place.bottom()),
            );
            widgets::text_in(ui, place, verb, small.clone(), tone_colour(*tone));
            right -= width + 10.0;
        }
        if let Some(lead) = &line.lead {
            let at = Pos2::new(left + 2.0, middle - 8.0);
            match lead {
                Lead::Workflow(workflow) => workflow_mark(ui, at, workflow),
                Lead::Driver(driver) => {
                    self.paint_provider_mark(ui, driver, at - Vec2::splat(2.0), 1.0);
                }
            }
            left += 22.0;
        }
        let live = matches!(line.mark, Mark::Working | Mark::Input) || picked || current;
        let (weight, colour) = if live {
            (Weight::Medium, theme::foreground())
        } else {
            (Weight::Regular, theme::alpha(theme::foreground(), 0.75))
        };
        let most = if line.aside.is_some() { 0.6 } else { 1.0 };
        let name = Rect::from_min_max(
            Pos2::new(left, place.top()),
            Pos2::new(left + (right - left) * most, place.bottom()),
        );
        let words = widgets::text_in(ui, name, &line.name, font(14.0, weight), colour);
        if let Some((aside, failed)) = &line.aside {
            let colour = if *failed {
                theme::error_foreground()
            } else {
                muted
            };
            let place = Rect::from_min_max(
                Pos2::new(left + words + 8.0, place.top()),
                Pos2::new(right, place.bottom()),
            );
            if place.width() > 12.0 {
                widgets::text_in(ui, place, aside, small, colour);
            }
        }
        show_focus(ui, &response, lit, 8);
        response.clicked()
    }

    fn what_happened(&mut self, ui: &mut Ui, column: &mut Column, view: &View, focus: &Focus) {
        let run = &view.node.run;
        match focus {
            Focus::Step(name) => {
                let Some(beat) = view.feed.beat(name) else {
                    return;
                };
                if view.feed.paused_at(run) == Some(beat) {
                    self.pause_card(ui, column, view, Some(beat));
                    column.y += 20.0;
                }
                self.beat_card(ui, column, view, beat);
                let references = view.detail.iter().flat_map(|detail| &detail.references);
                let references: Vec<_> = references.collect();
                // With one, the header says it already.
                if references.len() > 1 {
                    let touched = references.into_iter();
                    let touched = touched.filter(|one| one.steps.contains(name));
                    let touched: Vec<Linked> = touched.map(Linked::of).collect();
                    if !touched.is_empty() {
                        column.y += 16.0;
                    }
                    if let Some(target) = linked(ui, column, "step-links", &touched, false) {
                        self.open_workflow_link(target);
                    }
                }
            }
            Focus::Quick(first) => {
                for (index, step) in view
                    .feed
                    .quick(first)
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                {
                    if index > 0 {
                        column.y += 12.0;
                    }
                    let bold = font(14.0, Weight::SemiBold);
                    let id = ("quick", &step.name);
                    column.text(ui, id, &step.name, bold, theme::foreground());
                    let lines = result_lines(&step.result);
                    if !lines.is_empty() {
                        column.y += 4.0;
                        column.facts(ui, ("quick-result", &step.name), &lines);
                    }
                }
            }
            Focus::Question(_) => {}
            Focus::Pause => self.pause_card(ui, column, view, None),
            Focus::End => {
                let word = end_word(&run.status);
                let done = run.status == Status::Completed;
                let ended = run.ended_at.as_deref().unwrap_or(&run.updated_at);
                let icon = done.then_some(("check", theme::EMERALD_500));
                card_head(ui, column, icon, word, &ago(ended, self.now), 0.0);
                if let Some(detail) = run.detail.as_ref().filter(|_| !done) {
                    column.y += 12.0;
                    let regular = font(14.0, Weight::Regular);
                    column.text(ui, "end-detail", detail, regular, theme::foreground());
                }
                // A list may cut a large result; the run read whole has all of it.
                let whole = view.detail.as_ref().map_or(run, |detail| &detail.run);
                let lines = result_lines(&whole.result);
                if !lines.is_empty() {
                    column.y += 12.0;
                    column.facts(ui, "end-result", &lines);
                }
            }
        }
    }

    fn beat_card(&mut self, ui: &mut Ui, column: &mut Column, view: &View, beat: &Beat) {
        let step = &beat.step;
        let length = format_duration(beat.elapsed(view.now));
        let running = step.is_running();
        let tries = if step.attempts > 1 {
            format!(" \u{b7} {}", text::nth_try(step.attempts))
        } else {
            String::new()
        };
        if let Some(child) = &beat.child {
            return self.child_card(ui, column, view, child, &length);
        }
        let muted = theme::muted_foreground();
        let waits = Some(("clock", muted));
        let failed = step.status == StepStatus::Failed;
        let (icon, told) = match &step.kind {
            StepKind::Agent => return self.step_agent_card(ui, column, view, beat),
            _ if failed => (None, format!("failed \u{b7} {length}{tries}")),
            StepKind::Ask if running => (None, "waits for an answer".into()),
            StepKind::Ask => {
                let outcome = Outcome::read(&step.result);
                let told = match &outcome {
                    Outcome::Answered { .. } => length,
                    Outcome::Withdrawn { .. } => format!("withdrawn \u{b7} {length}"),
                    Outcome::Nobody => format!("nobody answered \u{b7} {length}"),
                };
                card_head(ui, column, None, &step.name, &told, 0.0);
                return self.outcome(ui, column, &step.name, &outcome);
            }
            StepKind::Sleep if running => (waits, wakes(step, view.now)),
            StepKind::Sleep => (None, format!("slept \u{b7} {length}")),
            StepKind::Wait if running => (waits, format!("{length} so far")),
            StepKind::Wait => (None, format!("waited \u{b7} {length}")),
            StepKind::Queue if running => (waits, format!("{} \u{b7} {length}", queued(step))),
            StepKind::Queue => (None, format!("queued \u{b7} {length}")),
            StepKind::Step | StepKind::Unknown(_) if running => {
                (None, format!("running for {length}{tries}"))
            }
            StepKind::Step => (None, format!("{length}{tries}")),
            StepKind::Unknown(kind) => (None, format!("{kind} \u{b7} {length}{tries}")),
        };
        card_head(ui, column, icon, &step.name, &told, 0.0);
        if let Some(detail) = step.detail.as_ref().filter(|_| failed) {
            column.y += 12.0;
            self.failure(ui, column, &step.name, detail);
        }
        let lines = result_lines(&step.result);
        if !lines.is_empty() {
            column.y += 12.0;
            column.facts(ui, ("result", &step.name), &lines);
        }
    }

    fn failure(&self, ui: &Ui, column: &mut Column, step: &str, detail: &str) {
        let colour = theme::error_foreground();
        let sign = Rect::from_min_size(column.at(), Vec2::new(14.0, 20.0));
        theme::paint_icon(ui, "circle-alert", sign, 14.0, colour);
        let mut words = Column::new(column.left + 20.0, column.y, column.width - 20.0);
        let regular = font(14.0, Weight::Regular);
        words.text(ui, ("failure", step), detail, regular, colour);
        column.y = words.y;
    }

    fn outcome(&self, ui: &Ui, column: &mut Column, step: &str, outcome: &Outcome) {
        let line = match outcome {
            Outcome::Nobody => return,
            Outcome::Withdrawn { by, .. } => format!("Withdrawn by {by}"),
            Outcome::Answered { .. } => outcome.line(self.workflows.session.as_deref()),
        };
        let line = match outcome.reason() {
            Some(reason) => format!("{line}: {reason}"),
            None => format!("{line}."),
        };
        column.y += 12.0;
        let regular = font(14.0, Weight::Regular);
        column.text(ui, ("outcome", step), &line, regular, theme::foreground());
        if let Outcome::Answered { at: Some(at), .. } = outcome {
            column.y += 4.0;
            let told = format!("answered {}", ago(at, self.now));
            column.small(ui, ("answered", step), &told);
        }
    }

    fn child_card(
        &mut self,
        ui: &Ui,
        column: &mut Column,
        view: &View,
        child: &Arc<Run>,
        length: &str,
    ) {
        let node = view.child(child);
        let told = node.map_or_else(|| length.to_owned(), Node::now);
        let open = Button::new("Open run", Look::Outline);
        let id = ui.id().with(("open-child", &child.id));
        let (response, end) = button_before(ui, column.right(), column.y, id, &open);
        let taken = column.right() - end;
        workflow_mark(ui, column.at() + Vec2::new(0.0, 4.0), &child.workflow);
        let mut head = Column::new(column.left + 24.0, column.y, column.width - 24.0);
        let state = node.map(|node| node.state().0.to_owned());
        let mut about = vec![child.workflow.clone()];
        about.extend(state);
        about.push(told);
        let about = about.join(" \u{b7} ");
        card_head(ui, &mut head, None, &child.title, &about, taken);
        column.y = head.y;
        if response.clicked() {
            self.workflows.open_run(&child.id);
        }
    }

    fn step_agent_card(&mut self, ui: &mut Ui, column: &mut Column, view: &View, beat: &Beat) {
        let step = &beat.step;
        let running = step.is_running();
        let (model, driver) = self.agent_model(step);
        let mut told: Vec<String> = model.into_iter().collect();
        if running {
            told.push(self.agent_state(step).0.into());
        }
        told.push(format_duration(beat.elapsed(view.now)));
        if step.attempts > 1 {
            told.push(text::nth_try(step.attempts));
        }
        let mut taken = 0.0;
        match &step.thread {
            Some(thread) if self.thread_is_here(thread) => {
                let label = if running { "Watch live" } else { "Transcript" };
                let open = Button::new(label, Look::Plain).icon("arrow-up-right");
                let id = ui.id().with(("open-thread", &step.name));
                let (response, end) = button_before(ui, column.right(), column.y, id, &open);
                taken = column.right() - end;
                if response.clicked() {
                    self.select_thread(Some(thread.id.clone()));
                }
            }
            Some(thread) => {
                let environment = thread.environment.as_deref().unwrap_or_default();
                told.push(format!("thread on {environment}"));
            }
            None => {}
        }
        let mut head = Column::new(column.left + 24.0, column.y, column.width - 24.0);
        match driver {
            Some(driver) => {
                let at = column.at() + Vec2::new(-2.0, 2.0);
                self.paint_provider_mark(ui, &driver, at, 1.0);
            }
            None => {
                let mark = Rect::from_min_size(column.at(), Vec2::new(16.0, 24.0));
                theme::paint_icon(ui, "bot", mark, 16.0, theme::muted_foreground());
            }
        }
        card_head(
            ui,
            &mut head,
            None,
            &step.name,
            &told.join(" \u{b7} "),
            taken,
        );
        column.y = head.y;
        if step.status == StepStatus::Failed
            && let Some(detail) = &step.detail
        {
            column.y += 12.0;
            self.failure(ui, column, &step.name, detail);
        }
        let summary = AgentSummary::of(step);
        if let Some(said) = &summary.said {
            column.y += 12.0;
            column.line(ui);
            column.y += 12.0;
            let start = text::said_start(said);
            let whole = self.workflows.whole.as_ref() == Some(&step.name);
            let shown = start.as_ref().filter(|_| !whole).unwrap_or(said);
            self.workflow_markdown(ui, column, ("said", &step.name, whole), shown);
            if start.is_some() {
                column.y += 4.0;
                let line = column.row(20.0);
                let label = if whole { "Show less" } else { "Show more" };
                if text_link(ui, line, "show-more", label) {
                    self.workflows.whole = (!whole).then(|| step.name.clone());
                }
            }
        }
        if !summary.facts.is_empty() {
            column.y += 12.0;
            let facts = summary.facts.into_iter();
            let facts: Vec<_> = facts.map(|(name, value)| (Some(name), value)).collect();
            column.facts(ui, ("facts", &step.name), &facts);
        }
    }

    /// Why the run is paused, and what makes it go on.
    fn pause_card(&mut self, ui: &Ui, column: &mut Column, view: &View, at: Option<&Beat>) {
        let run = &view.node.run;
        let resume = Call::Resume {
            run: run.id.clone(),
        };
        let able = !run.retired && self.can_change_run(&resume);
        let button = Button::new("Resume", Look::Primary).enabled(able);
        let id = ui.id().with("run-resume");
        let (response, end) = button_before(ui, column.right(), column.y, id, &button);
        if response.clicked() {
            self.workflows.dialog = Some(Dialog::Resume(run.id.clone()));
        }
        let next = if run.retired {
            "cannot go on until its workflow version is registered again".into()
        } else if let Some(left) = until(run.resumes_at.as_deref(), view.now) {
            format!("tries again by itself in {}", format_duration(left))
        } else if run.resumes_at.is_some() {
            "about to try again by itself".into()
        } else {
            "waits for you to resume it".into()
        };
        let tries = at.map_or(run.pauses, |beat| beat.step.attempts);
        let mut told = Vec::new();
        if tries > 0 {
            told.push(text::nth_try(tries));
        }
        told.push(ago(&run.updated_at, self.now));
        told.push(next);
        let title = match at {
            Some(beat) => format!("Paused at {}", beat.step.name),
            None => "Paused".into(),
        };
        let icon = Some(("circle-alert", theme::error_foreground()));
        let taken = column.right() - end;
        card_head(ui, column, icon, &title, &told.join(" \u{b7} "), taken);
        // The step's own card tells its failure.
        if at.is_none()
            && let Some(why) = &run.detail
        {
            column.y += 12.0;
            let regular = font(14.0, Weight::Regular);
            column.text(ui, "pause-detail", why, regular, theme::foreground());
        }
        let steps = view.detail.iter().flat_map(|detail| &detail.steps);
        if steps
            .into_iter()
            .any(|step| step.status == StepStatus::Completed)
        {
            column.y += 8.0;
            let kept = "Only the failed step runs again; what finished before it is kept.";
            column.small(ui, "pause-kept", kept);
        }
    }
}

/// A card's title, with `taken` of its line left to its controls, and the small print under it.
fn card_head(
    ui: &Ui,
    column: &mut Column,
    icon: Option<(&str, egui::Color32)>,
    title: &str,
    about: &str,
    taken: f32,
) {
    let mut left = column.left;
    if let Some((icon, colour)) = icon {
        let mark = Rect::from_min_size(column.at(), Vec2::new(16.0, 24.0));
        theme::paint_icon(ui, icon, mark, 15.0, colour);
        left += 22.0;
    }
    let place = Rect::from_min_max(
        Pos2::new(left, column.y),
        Pos2::new(column.right() - taken - 4.0, column.y + 24.0),
    );
    let bold = font(16.0, Weight::SemiBold);
    widgets::text_in(ui, place, title, bold, theme::foreground());
    column.y += 26.0;
    column.small(ui, ("card-about", title), about);
}

/// Underlined words to click.
fn text_link(ui: &Ui, line: Rect, id: &str, label: &str) -> bool {
    let small = font(12.0, Weight::Regular);
    let width = widgets::text_width(ui, label, small.clone()).min(line.width());
    let place = Rect::from_min_size(line.min, Vec2::new(width + 1.0, line.height()));
    let response = ui.interact(place, ui.id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, label));
    let colour = if response.hovered() {
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    widgets::text_in(ui, place, label, small, colour);
    let under = place.center().y + 8.0;
    ui.painter()
        .hline(place.x_range(), under, Stroke::new(1.0, colour));
    show_focus(ui, &response, place, 4);
    response.clicked()
}

/// A step's place on the rail: a ring, filled while it is under way, ticked once it is done.
fn paint_mark(ui: &Ui, center: Pos2, mark: Mark, small: bool) {
    let muted = theme::muted_foreground();
    let colour = match mark {
        Mark::Working => theme::BLUE_500,
        Mark::Input => theme::warning(),
        Mark::Failed => theme::error(),
        Mark::Quiet | Mark::Done | Mark::Ended => theme::alpha(muted, 0.6),
    };
    let painter = ui.painter();
    if small {
        painter.circle_filled(center, 6.0, theme::background());
        match mark {
            Mark::Quiet | Mark::Ended => {
                painter.circle_stroke(center, 4.0, Stroke::new(2.0, colour));
            }
            _ => {
                painter.circle_filled(center, 5.0, colour);
            }
        }
        return;
    }
    let ring = Stroke::new(1.6, colour);
    painter.circle(center, 8.2, theme::background(), ring);
    let stroke = Stroke::new(1.8, if mark == Mark::Failed { colour } else { muted });
    let at = |x: f32, y: f32| center + Vec2::new(x, y);
    match mark {
        Mark::Working | Mark::Input | Mark::Quiet => {
            painter.circle_filled(center, 3.4, colour);
        }
        Mark::Done => {
            let tick = vec![at(-3.7, 0.3), at(-1.2, 2.7), at(3.7, -2.3)];
            painter.add(egui::Shape::line(tick, stroke));
        }
        Mark::Failed => {
            painter.line_segment([at(0.0, -3.8), at(0.0, 0.8)], stroke);
            painter.circle_filled(at(0.0, 3.6), 1.1, colour);
        }
        Mark::Ended => {
            painter.line_segment([at(-3.4, 0.0), at(3.4, 0.0)], stroke);
        }
    }
}
