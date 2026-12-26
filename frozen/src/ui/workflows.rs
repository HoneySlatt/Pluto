//! Workflows (T3's `components/workflows`): what waits for an answer, every run, one run told step
//! by step, and the files that define them.
//!
//! The server keeps the list live while the page shows it, and no longer; a run is read whole when
//! it shows, and again when the list says that it changed. `page` draws the list, `decision` a
//! question, `run` a run, `definitions` the files, `keys` takes the keyboard and `settings` holds
//! the switch. `pluto_core::workflows` reads what the server says and orders it.
//!
//! An answer, like a resumed run, makes the server start agents: each takes two gestures, and
//! [`App::may_start_agents`] stops all of them in an automated run.
//!
//! An answer, the choice armed for it and its reason belong to one asking of one question
//! (`QuestionKey`), and nothing is sent from a list read before the connection came back. The
//! server also says that it took an answer given to a question that was closed already, so the
//! question's run is read again before the page says that it was answered.
//!
//! The reasons and the files being written are saved with the composers' drafts (`ui/drafts.rs`).
//!
//! Not ported: the choice among several servers, a run's own address, and T3's panels for issues
//! and pull requests, which open on the web instead.

mod decision;
mod definitions;
mod keys;
mod page;
mod parts;
mod run;
mod settings;
#[cfg(test)]
mod tests;
mod text;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use eframe::egui;
use pluto_core::workflows::{
    Call, Detail, ENABLED, Filter, Focus, GET, Listing, Node, Outcome, Question, QuestionKey, Row,
    RowKey, SUBSCRIBE, StepKind, StepStatus, Tree,
};
use serde_json::{Value, json};

use crate::app::{App, Page, Screen};
use crate::protocol::{Action, NO_RECEIPT, UNKNOWN_REQUEST};
use crate::ui::toasts::{self, Kind, Toast};
use crate::ui::{context_menu, request_wait};

const PREFIX: &str = "workflows:";
const LIVE: &str = "workflows:live";
const LOST: &str =
    "The connection dropped before the server answered, which may have done it all the same";

/// The page's state. The drafts are kept for the server they were written for; all the rest is
/// about the server that the client is on.
#[derive(Default)]
pub(crate) struct Workflows {
    /// Its address.
    server: String,
    /// This connection's session, which tells the user's own answers from others'.
    session: Option<String>,
    open: bool,
    live: Live,
    /// What waits for an answer alone, instead of every run.
    needs_you: bool,
    filter: Filter,
    /// The row that was picked, as it was last seen: one closed elsewhere stays where it was.
    picked: Option<Row>,
    /// How many times the user picked a row. An answer that lands moves on only if they did not.
    picks: u64,
    /// What shows in place of the picked row's own detail.
    detour: Option<Detour>,
    /// The list and the detail take turns in a narrow window: the detail's.
    reading: bool,
    /// The choice to send, once confirmed.
    armed: Option<(QuestionKey, String)>,
    /// The question that the page showed when it was last drawn, answers and reason with it.
    facing: Option<QuestionKey>,
    /// It was there long enough to take an answer.
    was_read: bool,
    decisions: HashMap<QuestionKey, Decision>,
    /// The answer whose run is being read to know what came of it, and the request's number.
    checking: Option<(u64, QuestionKey)>,
    run: Option<Reading>,
    /// The step that the user picked in a run.
    step: Option<(String, Focus)>,
    /// The agent's step whose reply shows whole.
    whole: Option<String>,
    /// The files, in place of the runs.
    files: definitions::Definitions,
    calls: BTreeMap<u64, Sent>,
    /// How many requests were sent, for each to have a number of its own.
    sent: u64,
    dialog: Option<Dialog>,
    menu: Option<(page::Picker, context_menu::State)>,
    keyboard: keys::Keyboard,
    /// By server.
    drafts: HashMap<String, Drafts>,
    /// Bumped by every change of the drafts to save.
    pub(crate) revision: u64,
}

/// What the server sends while the page is open.
#[derive(Default)]
struct Live {
    following: bool,
    /// The list came, on the connection that stands: until then, what is held may be old.
    loaded: bool,
    failure: Option<String>,
    /// As the server lists it.
    told: Listing,
    /// With the run that is read on its own, when the server leaves it out.
    listing: Listing,
    tree: Tree,
}

#[derive(Clone, Debug, PartialEq)]
enum Detour {
    Run(String),
    /// As it was when it was opened: one closed elsewhere stays to say so.
    Question(Arc<Question>),
}

/// One run, read whole.
struct Reading {
    id: String,
    /// The number of the request on its way.
    asked: Option<u64>,
    /// What the list said of the run when it was last asked for.
    fresh: Option<(u64, String)>,
    detail: Option<Detail>,
    failure: Option<String>,
}

/// What became of an answer given here.
struct Decision {
    /// The question as it was then: it keeps its place in the list.
    row: Row,
    standing: Standing,
    /// What the list said of the run when it was last read to know what came of the answer.
    read: Option<(u64, String)>,
}

/// Each with the choice that was given.
#[derive(Clone, Debug, PartialEq)]
enum Standing {
    Sending(String),
    /// The server took it, which it also says of one that comes too late. The run tells.
    Sent(String),
    /// The run goes on with it.
    Answered(String),
    /// Something else closed the question first, which `why` says.
    TooLate {
        choice: String,
        why: String,
    },
    Refused {
        why: String,
        /// The choice, when the server may have taken it all the same.
        unsure: Option<String>,
    },
}

struct Sent {
    call: Call,
    /// `Workflows::picks` as it left.
    picks: u64,
}

/// What asks for a confirmation.
#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    Resume(String),
    Cancel(String),
    /// The file of this name.
    Delete(String),
    /// What was written in the file of this name and not saved.
    Discard(String),
}

/// What was written and not sent. It outlives the page, the connection, the server's changes and the
/// client itself.
#[derive(Default)]
struct Drafts {
    reasons: HashMap<QuestionKey, Reason>,
    /// By the file's name.
    edits: HashMap<String, definitions::Edit>,
}

/// What goes with an answer.
struct Reason {
    /// The question's title, to say whose reason it was once the question is closed.
    title: String,
    text: String,
}

impl Drafts {
    /// An entry that cannot be read is left out.
    fn read(saved: &Value) -> Self {
        let edits = saved["edits"].as_object().into_iter().flatten();
        let edits =
            edits.filter_map(|(name, edit)| Some((name.clone(), definitions::Edit::read(edit)?)));
        let reasons = saved["reasons"].as_array().into_iter().flatten();
        let reasons = reasons.filter_map(|reason| {
            let word = |name: &str| reason[name].as_str().map(str::to_owned);
            let key = QuestionKey {
                run: word("run")?,
                name: word("name")?,
                asked_at: word("askedAt")?,
            };
            let (title, text) = (word("title")?, word("text")?);
            Some((key, Reason { title, text }))
        });
        Self {
            edits: edits.collect(),
            reasons: reasons.collect(),
        }
    }

    /// None when there is nothing to save.
    fn saved(&self) -> Option<Value> {
        let edits = self.edits.iter();
        let edits = edits.filter_map(|(name, edit)| Some((name.clone(), edit.saved_text()?)));
        let edits: serde_json::Map<String, Value> = edits.collect();
        let reasons = self.reasons.iter().map(|(key, reason)| {
            json!({"run": key.run, "name": key.name, "askedAt": key.asked_at,
                "title": reason.title, "text": reason.text})
        });
        let reasons: Vec<Value> = reasons.collect();
        let empty = edits.is_empty() && reasons.is_empty();
        (!empty).then(|| json!({"edits": edits, "reasons": reasons}))
    }
}

/// What the detail shows.
struct Shown {
    /// The run in view, or the question's.
    run: String,
    ask: Option<Arc<Question>>,
    /// The run shows in place of its question.
    over: bool,
}

/// Whether the server has workflows, and runs them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Offer {
    /// It is older than they are.
    Missing,
    Off,
    On,
}

impl Workflows {
    /// What the server answered about this connection's session.
    pub(crate) fn set_session(&mut self, answer: &Result<Value, String>) {
        let session = answer.as_ref().ok();
        self.session = session.and_then(|told| told["sessionId"].as_str().map(str::to_owned));
    }

    /// Another server: nothing of the last one's stays, nor the answers to come from it. What was
    /// written for it waits until the client is back.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            drafts: std::mem::take(&mut self.drafts),
            revision: self.revision,
            sent: self.sent,
            ..Self::default()
        };
    }

    /// With what the last run saved in the drafts' file.
    pub(crate) fn read(saved: &Value) -> Self {
        let servers = saved["workflows"].as_object().into_iter().flatten();
        let drafts = servers.map(|(server, saved)| (server.clone(), Drafts::read(saved)));
        Self {
            drafts: drafts.collect(),
            ..Self::default()
        }
    }

    /// What was written and not sent, by server, for the next run.
    pub(crate) fn saved(&self) -> Value {
        let drafts = self.drafts.iter();
        let saved = drafts.filter_map(|(server, drafts)| Some((server.clone(), drafts.saved()?)));
        Value::Object(saved.collect())
    }

    fn number(&mut self) -> u64 {
        self.sent += 1;
        self.sent
    }

    fn drafts(&self) -> Option<&Drafts> {
        self.drafts.get(&self.server)
    }

    /// The drafts, to change what the next run finds again.
    fn change(&mut self) -> &mut Drafts {
        self.revision += 1;
        self.drafts_mut()
    }

    /// The drafts, to change nothing that is saved.
    fn drafts_mut(&mut self) -> &mut Drafts {
        self.drafts.entry(self.server.clone()).or_default()
    }

    fn reason(&self, key: &QuestionKey) -> &str {
        let reason = self.drafts().and_then(|drafts| drafts.reasons.get(key));
        reason.map_or("", |reason| &reason.text)
    }

    fn take_reason(&mut self, key: &QuestionKey) -> Option<Reason> {
        self.drafts()?.reasons.get(key)?;
        self.change().reasons.remove(key)
    }

    fn standing(&self, key: &QuestionKey) -> Option<&Standing> {
        Some(&self.decisions.get(key)?.standing)
    }

    /// The question waits, and no answer given here may have closed it.
    fn is_open(&self, key: &QuestionKey) -> bool {
        let may_be_closed = matches!(
            self.standing(key),
            Some(Standing::Sent(_) | Standing::Answered(_) | Standing::TooLate { .. })
        );
        self.live.listing.asks(key) && !may_be_closed
    }

    /// An answer given here is on its way to the question, or came to it.
    fn given(&self, key: &QuestionKey) -> bool {
        matches!(
            self.standing(key),
            Some(Standing::Sending(_) | Standing::Sent(_) | Standing::Answered(_))
        )
    }

    fn asks(&self, row: &Row) -> bool {
        row.asks().is_some_and(|key| self.is_open(&key))
    }

    /// The question waits no more. One that a long list left out may still wait.
    fn is_gone(&self, key: &QuestionKey) -> bool {
        let listing = &self.live.listing;
        self.live.loaded && !listing.asks(key) && listing.unlisted.questions == 0
    }

    /// The same, and nothing given here tells why.
    fn closed(&self, key: &QuestionKey) -> bool {
        self.is_gone(key) && !self.decisions.contains_key(key)
    }

    /// The picked row, when the list of what waits does not have its question, or not yet.
    fn unlisted_pick(&self) -> Option<&Row> {
        let picked = self.picked.as_ref()?;
        let RowKey::Question(key) = &picked.key else {
            return None;
        };
        let known = self.live.listing.asks(key) || self.decisions.contains_key(key);
        (!known).then_some(picked)
    }

    /// The picked row, with the question that it was picked with as the list has it now: no other
    /// takes its place under the eyes and the keys of the user. Once they answered it the run
    /// shows, unless another question waits there.
    fn held(&self) -> Option<Row> {
        let mut row = self.picked.clone()?;
        let Some(key) = row.asks() else {
            return Some(row);
        };
        let work = self.live.tree.root_of(&row.run_id);
        if let Some(listed) = self.live.listing.question(&key) {
            row.ask = Some(listed.clone());
        } else if self.given(&key) && work.is_some_and(|work| work.question().is_none()) {
            row.ask = None;
        }
        Some(row)
    }

    fn rows(&self) -> Vec<Row> {
        if self.needs_you {
            let decisions = self.decisions.values();
            let kept = decisions.filter(|one| !matches!(one.standing, Standing::Refused { .. }));
            let kept = kept.map(|one| &one.row).chain(self.unlisted_pick());
            let kept: Vec<Row> = kept.cloned().collect();
            return self.filter.questions(&self.live.listing, &kept);
        }
        self.filter.runs(&self.live.tree, self.held().as_ref())
    }

    /// Whether the list's keys stop at `row`: in what waits, they pass over what is answered.
    fn stops_at(&self, row: &Row) -> bool {
        !self.needs_you || self.asks(row)
    }

    /// The row whose detail shows. The pick follows from one list to the other: the same question,
    /// else the same piece of work, else the first row.
    fn selected(&self, rows: &[Row]) -> Option<Row> {
        let picked = self.picked.as_ref().and_then(|picked| {
            let root = self.live.tree.root_of(&picked.run_id);
            let root = root.map(|node| node.run.id.as_str());
            let stands_for = |row: &&Row| {
                (picked.ask.is_some() && row.asks() == picked.asks())
                    || row.run_id == picked.run_id
                    || Some(row.run_id.as_str()) == root
            };
            let same = rows.iter().find(|row| row.key == picked.key);
            same.or_else(|| rows.iter().find(stands_for))
        });
        let first = || rows.iter().find(|row| self.stops_at(row));
        picked.or_else(first).cloned()
    }

    /// Tells whether the question on screen takes an answer in this frame.
    fn settle_question(&mut self, ctx: &egui::Context, shown: Option<&Shown>) {
        self.was_read = shown
            .and_then(|shown| shown.ask.as_ref())
            .is_some_and(|ask| {
                let what = (ask.key(), &ask.title, &ask.body, &ask.choices);
                request_wait::takes_presses(ctx, "workflow-question", what)
            });
    }

    fn shown(&self, selected: Option<&Row>) -> Option<Shown> {
        match &self.detour {
            Some(Detour::Run(id)) => {
                let ask = selected.and_then(|row| {
                    let ask = row.ask.as_ref()?;
                    (row.run_id == *id || ask.run == *id).then(|| ask.clone())
                });
                Some(Shown {
                    run: id.clone(),
                    ask,
                    over: true,
                })
            }
            Some(Detour::Question(ask)) => {
                let listed = self.live.listing.question(&ask.key());
                Some(Shown {
                    run: ask.run.clone(),
                    ask: Some(listed.unwrap_or(ask).clone()),
                    over: false,
                })
            }
            None => {
                let row = selected?;
                Some(Shown {
                    run: row.ask.as_ref().map_or(&row.run_id, |ask| &ask.run).clone(),
                    ask: row.ask.clone(),
                    over: false,
                })
            }
        }
    }

    /// The user picks a row.
    fn pick(&mut self, row: Row) {
        self.picked = Some(row);
        if !self.needs_you {
            self.release();
        }
        self.picks += 1;
        self.detour = None;
        self.armed = None;
        self.reading = true;
        self.keyboard.reveal = true;
    }

    /// The user turns from the question of the picked row to its run: once it is closed, the
    /// question keeps its place no more.
    fn release(&mut self) {
        let Some(picked) = &mut self.picked else {
            return;
        };
        let closed = picked
            .asks()
            .is_some_and(|key| self.live.loaded && !self.live.listing.asks(&key));
        if closed {
            picked.key = RowKey::Run(picked.run_id.clone());
            picked.ask = None;
        }
    }

    fn open_run(&mut self, id: &str) {
        if !self.needs_you {
            self.release();
        }
        let picked = self.picked.as_ref();
        let own = picked.is_some_and(|row| row.key == RowKey::Run(id.to_owned()));
        let asks_nothing = |node: &Node| node.question().is_none();
        // Without a question, the row shows its run by itself.
        let there = own && self.node(id).is_some_and(asks_nothing);
        self.detour = (!there).then(|| Detour::Run(id.to_owned()));
        self.reading = true;
    }

    /// Shows a question met in a run, where it can be answered.
    fn go_to_question(&mut self, ask: &Arc<Question>) {
        if self.needs_you {
            self.pick(Row::of_question(&self.live.listing, ask));
        } else {
            self.detour = Some(Detour::Question(ask.clone()));
            self.armed = None;
        }
    }

    /// The list or the run that is read on its own changed.
    fn settle(&mut self) {
        let detail = self.run.as_ref().and_then(|run| run.detail.as_ref());
        self.live.listing = match detail {
            Some(detail) => self.live.told.with(detail),
            None => self.live.told.clone(),
        };
        let listing = &self.live.listing;
        self.live.tree = Tree::new(&listing.runs, &listing.questions);
        self.decisions.retain(|key, decision| {
            let Standing::Refused { unsure, .. } = &mut decision.standing else {
                return true;
            };
            if listing.asks(key) {
                return true;
            }
            // The answer that nothing acknowledged may be what closed the question.
            let Some(choice) = unsure.take() else {
                return false;
            };
            decision.standing = Standing::Sent(choice);
            true
        });
        let armed = self.armed.as_ref();
        if armed.is_some_and(|(key, _)| !self.live.listing.asks(key)) {
            self.armed = None;
        }
        // The user is done with it. One that somebody else closed stays to say so.
        if let Some(Detour::Question(ask)) = &self.detour
            && !self.live.listing.asks(&ask.key())
            && self.given(&ask.key())
        {
            self.detour = None;
        }
        let run = |id: &str| self.live.listing.run(id);
        let over = match &self.dialog {
            Some(Dialog::Resume(id)) => {
                run(id).is_none_or(|run| run.status != pluto_core::workflows::Status::Paused)
            }
            Some(Dialog::Cancel(id)) => run(id).is_none_or(|run| run.ended()),
            Some(Dialog::Delete(_) | Dialog::Discard(_)) | None => false,
        };
        if over {
            self.dialog = None;
        }
    }

    fn take_frame(&mut self, result: &Result<Value, String>) {
        // One that was on its way as the page closed.
        if !self.live.following {
            return;
        }
        match result {
            Ok(frame) => {
                self.live.told.read(frame);
                self.live.loaded = true;
                self.settle();
            }
            Err(error) => {
                self.live = Live {
                    failure: Some(error.clone()),
                    ..Live::default()
                };
            }
        }
    }

    fn take_run(&mut self, number: u64, result: &Result<Value, String>) {
        let Some(run) = &mut self.run else {
            return;
        };
        if run.asked != Some(number) {
            return;
        }
        run.asked = None;
        let detail = result.as_ref().map(Detail::read);
        run.failure = match detail {
            Ok(Some(detail)) if detail.run.id == run.id => {
                run.detail = Some(detail);
                None
            }
            Ok(_) => Some("The server's answer is in a form that Pluto cannot read.".into()),
            Err(error) => Some(error.clone()),
        };
        self.settle();
    }

    /// The server said how it took an answer, or never will.
    fn decided(&mut self, key: &QuestionKey, picks: u64, standing: Standing) {
        let Some(decision) = self.decisions.get_mut(key) else {
            return;
        };
        let refused = matches!(standing, Standing::Refused { .. });
        decision.standing = standing;
        if refused {
            // Its question may be closed already.
            return self.settle();
        }
        // What waits is worked through, so it moves on; a run stays, since it goes on.
        if self.needs_you && self.picks == picks {
            let rows = self.rows();
            let from = RowKey::Question(key.clone());
            let next = Row::next(&rows, &from, |row| self.asks(row));
            let next = rows.iter().find(|row| Some(&row.key) == next.as_ref());
            // None once nothing waits, which the detail then says.
            self.picked = next.cloned();
            self.detour = None;
            self.keyboard.reveal = true;
        }
    }

    /// The run `detail` tells what came of the answer sent to one of its questions, if it knows.
    fn learn(&mut self, key: &QuestionKey, detail: &Detail) {
        let Some(Standing::Sent(choice)) = self.standing(key).cloned() else {
            return;
        };
        let mut steps = detail.steps.iter();
        let step = steps.find(|step| step.kind == StepKind::Ask && step.name == key.name);
        let step = step.filter(|step| step.status == StepStatus::Completed);
        let own = self.session.as_deref();
        let why = match step.map(|step| Outcome::read(&step.result)) {
            Some(Outcome::Answered {
                choice: taken,
                session,
                ..
            }) if taken == choice
                && (session.is_none() || own.is_none() || session.as_deref() == own) =>
            {
                None
            }
            Some(outcome) => Some(outcome.line(own)),
            None if detail.run.ended() => Some("the run ended first".into()),
            // The run did not come to it yet.
            None => return,
        };
        let standing = match why {
            None => {
                self.take_reason(key);
                Standing::Answered(choice)
            }
            Some(why) => Standing::TooLate { choice, why },
        };
        if let Some(decision) = self.decisions.get_mut(key) {
            decision.standing = standing;
        }
    }

    fn node(&self, id: &str) -> Option<&Node> {
        self.live.tree.find(id)
    }

    fn is_calling(&self, wanted: impl Fn(&Call) -> bool) -> bool {
        self.calls.values().any(|sent| wanted(&sent.call))
    }
}

/// Whether the server may have done what failed.
fn is_unsure(error: &str) -> bool {
    error == LOST || error == NO_RECEIPT
}

impl App {
    pub(crate) fn open_workflows(&mut self) {
        self.page = Some(Page::Workflows);
        self.open_menu = None;
    }

    /// Whether the client offers the page: the server runs workflows.
    pub(crate) fn has_workflows(&self) -> bool {
        self.workflow_offer() == Offer::On
    }

    fn workflow_offer(&self) -> Offer {
        match self.state.config["settings"].get(ENABLED) {
            None => Offer::Missing,
            Some(on) if on == true => Offer::On,
            Some(_) => Offer::Off,
        }
    }

    /// Every frame: follows the runs while the page shows them.
    pub(crate) fn watch_workflows(&mut self) {
        let open = self.screen == Screen::Main
            && self.settings_page.is_none()
            && self.page == Some(Page::Workflows);
        let connected = self.connected();
        if connected && self.workflows.server != self.connect.server.trim() {
            self.workflows.server = self.connect.server.trim().to_owned();
        }
        // Settings stand over the page and lead back to it; another page takes its place.
        let left = self.page != Some(Page::Workflows);
        let state = &mut self.workflows;
        if open && !state.open {
            state.live.failure = None;
        }
        if !open && state.open {
            state.dialog = None;
            state.menu = None;
            state.armed = None;
            state.facing = None;
            state.files.let_go();
        }
        if left && state.files.place != definitions::Place::Runs {
            state.go_to(definitions::Place::Runs);
        }
        state.open = open;
        let wanted =
            open && self.workflow_offer() == Offer::On && self.workflows.live.failure.is_none();
        let following = self.workflows.live.following;
        if following && !wanted {
            // The list goes with the page: it would be old when the page opens again.
            let live = std::mem::take(&mut self.workflows.live);
            self.workflows.live.failure = live.failure;
            self.workflows.run = None;
            self.workflows.files.let_go();
            self.send(Action::StopStream(LIVE.into()));
        } else if wanted && !following && connected {
            self.workflows.live.following = true;
            // Once open, a connection that comes back opens it again by itself.
            self.send(Action::Stream {
                key: LIVE.into(),
                method: SUBSCRIBE,
                payload: json!({"changes": true}),
            });
        }
        self.check_answers();
        self.give_reasons_back();
    }

    /// Reads the run of an answer that the server took, until the run says what came of it.
    fn check_answers(&mut self) {
        let state = &self.workflows;
        if !state.live.loaded || state.checking.is_some() {
            return;
        }
        let untold = state.decisions.iter().find_map(|(key, decision)| {
            let fresh = state.live.told.freshness(&key.run);
            let sent = matches!(decision.standing, Standing::Sent(_));
            (sent && decision.read.as_ref() != Some(&fresh)).then(|| (key.clone(), fresh))
        });
        let Some((key, fresh)) = untold else {
            return;
        };
        if let Some(decision) = self.workflows.decisions.get_mut(&key) {
            decision.read = Some(fresh);
        }
        let number = self.workflows.number();
        let payload = json!({"runId": key.run});
        self.workflows.checking = Some((number, key));
        self.send_request(format!("{PREFIX}check:{number}"), GET, payload);
    }

    fn take_check(&mut self, number: u64, result: &Result<Value, String>) {
        let checking = &mut self.workflows.checking;
        let Some((_, key)) = checking.take_if(|(asked, _)| *asked == number) else {
            return;
        };
        if let Some(detail) = result.as_ref().ok().and_then(Detail::read) {
            self.workflows.learn(&key, &detail);
        }
        let late = matches!(
            self.workflows.standing(&key),
            Some(Standing::TooLate { .. })
        );
        if late && self.workflows.facing.as_ref() != Some(&key) {
            self.tell_closed(&key);
        }
    }

    /// What was typed for a question that is closed goes with no other: once the user left it, it
    /// is said, for them to keep.
    fn give_reasons_back(&mut self) {
        let state = &self.workflows;
        let drafts = state.drafts().into_iter();
        let reasons = drafts.flat_map(|drafts| drafts.reasons.keys());
        let left = |key: &&QuestionKey| !state.given(key) && state.facing.as_ref() != Some(*key);
        let gone = reasons.filter(left).filter(|key| state.is_gone(key));
        for key in gone.cloned().collect::<Vec<_>>() {
            self.tell_closed(&key);
        }
    }

    /// Says that a question which is no longer on the screen is closed, and what the user had
    /// written for it.
    fn tell_closed(&mut self, key: &QuestionKey) {
        let reason = self.workflows.take_reason(key);
        let decision = self.workflows.decisions.get(key);
        let asked = decision.and_then(|decision| decision.row.ask.as_ref());
        let named = reason.as_ref().map(|reason| &reason.title);
        let named = named.or(asked.map(|ask| &ask.title));
        let named = named.map_or("", String::as_str);
        let mut about = Vec::new();
        let title = match decision.map(|decision| &decision.standing) {
            Some(Standing::TooLate { choice, why }) => {
                about.push(format!("{choice} was not taken: {why}."));
                format!("Your answer to \u{201c}{named}\u{201d} came too late")
            }
            _ => format!("\u{201c}{named}\u{201d} was closed before you answered"),
        };
        let mut toast = Toast::new(Kind::Info, title);
        if let Some(Reason { text, .. }) = reason {
            about.push(format!("You had written: {}", text.trim()));
            toast.action = Some(("Copy".into(), toasts::Action::Copy(text)));
        }
        toast.timeout = None;
        self.toasts.add(toast.description(about.join("\n")));
    }

    /// Reads the run `id` whole, unless what is held is what the list speaks of.
    fn read_workflow_run(&mut self, id: &str) {
        if !self.connected() || !self.workflows.live.loaded {
            return;
        }
        let fresh = self.workflows.live.told.freshness(id);
        if self.workflows.run.as_ref().is_none_or(|run| run.id != id) {
            self.workflows.run = Some(Reading {
                id: id.to_owned(),
                asked: None,
                fresh: None,
                detail: None,
                failure: None,
            });
            self.workflows.settle();
        }
        let number = self.workflows.sent + 1;
        let Some(run) = &mut self.workflows.run else {
            return;
        };
        if run.asked.is_some() || run.fresh.as_ref() == Some(&fresh) {
            return;
        }
        run.asked = Some(number);
        run.fresh = Some(fresh);
        self.workflows.sent = number;
        self.send_request(format!("{PREFIX}run:{number}"), GET, json!({"runId": id}));
    }

    /// Whether what the user asks for, which makes the server start agents, may go. An automated
    /// run never starts one.
    fn may_start_agents(&mut self) -> bool {
        if self.blocks_turn_starts() {
            self.notify(Kind::Warning, "Turn starts are blocked in this run");
        }
        !self.blocks_turn_starts()
    }

    /// Asks the server for a change; false when it may not go.
    fn call_workflows(&mut self, call: Call) -> bool {
        if !self.access.may(call.scope()) || (call.starts_agents() && !self.may_start_agents()) {
            return false;
        }
        let number = self.workflows.number();
        let (method, payload) = (call.method(), call.payload());
        let picks = self.workflows.picks;
        self.workflows.calls.insert(number, Sent { call, picks });
        self.send_request(format!("{PREFIX}call:{number}"), method, payload);
        true
    }

    /// Sends the answer that is armed.
    fn send_answer(&mut self, ask: &Arc<Question>) {
        let key = ask.key();
        let armed = self.workflows.armed.clone();
        let Some((_, choice)) = armed.filter(|(armed, _)| *armed == key) else {
            return;
        };
        if !(self.can_answer(&key) && self.workflows.was_read) {
            return;
        }
        let reason = self.workflows.reason(&key).trim().to_owned();
        let picked = ask.choices.iter().find(|one| one.value == choice);
        if picked.is_none_or(|one| one.needs_reason && reason.is_empty()) {
            self.workflows.keyboard.to_reason = true;
            return;
        }
        let call = Call::Answer {
            question: key.clone(),
            choice: choice.clone(),
            reason,
        };
        if !self.call_workflows(call) {
            return;
        }
        self.workflows.armed = None;
        let decision = Decision {
            row: Row::of_question(&self.workflows.live.listing, ask),
            standing: Standing::Sending(choice),
            read: None,
        };
        self.workflows.decisions.insert(key, decision);
    }

    /// The answers to all that this module asks.
    pub(crate) fn workflows_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        let Some(rest) = key.strip_prefix(PREFIX) else {
            return false;
        };
        let (what, number) = rest.split_once(':').unwrap_or((rest, ""));
        let number: u64 = number.parse().unwrap_or_default();
        match what {
            "live" => self.workflows.take_frame(result),
            "run" => self.workflows.take_run(number, result),
            "check" => self.take_check(number, result),
            "files" => self.workflows.take_files(number, result),
            "call" => self.workflow_call_result(number, result),
            _ => {}
        }
        true
    }

    fn workflow_call_result(&mut self, number: u64, result: &Result<Value, String>) {
        let Some(Sent { call, picks }) = self.workflows.calls.remove(&number) else {
            return;
        };
        let title = match call {
            Call::Answer {
                question, choice, ..
            } => {
                let standing = match result {
                    Ok(_) => Standing::Sent(choice),
                    Err(error) if is_unsure(error) => Standing::Refused {
                        why: format!("{error}."),
                        unsure: Some(choice),
                    },
                    Err(error) => Standing::Refused {
                        why: format!("Not answered: {error}. Nothing changed; try again."),
                        unsure: None,
                    },
                };
                return self.workflows.decided(&question, picks, standing);
            }
            Call::SaveFile { name, .. } => return self.workflow_file_saved(&name, result),
            Call::DeleteFile { name } => return self.workflow_file_deleted(&name, result),
            Call::Resume { .. } => "Could not resume the run",
            Call::Cancel { .. } => "Could not cancel the run",
        };
        if let Err(error) = result {
            self.toasts
                .add(Toast::new(Kind::Error, title).description(error.clone()));
        }
    }

    /// The connection dropped: nothing tells whether what was on its way arrived, until the list
    /// comes again.
    pub(crate) fn workflows_lost(&mut self) {
        let calls: Vec<u64> = self.workflows.calls.keys().copied().collect();
        for number in calls {
            self.workflow_call_result(number, &Err(LOST.into()));
        }
        if let Some((_, key)) = self.workflows.checking.take()
            && let Some(decision) = self.workflows.decisions.get_mut(&key)
        {
            decision.read = None;
        }
        self.workflows.live.loaded = false;
        self.workflows.run = None;
        self.workflows.files.connection_lost();
        self.workflows.dialog = None;
        self.workflows.menu = None;
    }

    /// Why the live list ended, in words for the user.
    fn workflow_failure(&self) -> Option<&str> {
        let failure = self.workflows.live.failure.as_deref()?;
        Some(if failure == UNKNOWN_REQUEST {
            "This version of the server cannot list them."
        } else {
            failure
        })
    }
}
