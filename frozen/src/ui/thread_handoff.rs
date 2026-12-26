//! A thread that continues on another machine (T3's `ThreadHandoffDialog.tsx`,
//! `HandoffRequestCard.tsx` and `ThreadHandoffBanner.tsx`): the dialog that chooses where, for the
//! thread's menu and for its agent's request, and the notice above the composer that tells how the
//! move goes. `pluto_core::thread_handoff` reads where it stands and words the calls.
//!
//! The server owns a move once it began, so the dialog closes as it starts and the thread's own
//! state tells the rest, here and in every client.
//!
//! This client has one connection, so the thread cannot be opened there from here: the notice says
//! which machine has it, and copies its address. For the same reason a thread moved over a limited
//! link is made a normal one there, by a client of that machine, and not from here.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{Id, Pos2, Rect, Sense, Ui, Vec2};
use pluto_core::access::ACCESS_READ;
use pluto_core::agent_requests;
use pluto_core::peer_links::{self, Machines};
use pluto_core::thread_handoff::{
    self as handoff, ADOPT, CANCEL, Candidate, Handoff, OPERATE, OPTIONS, Place, Places, START,
    Stage,
};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{Thread, TurnItem};
use crate::protocol::NO_RECEIPT;
use crate::theme;
use crate::ui::composer_notices::{Notice, NoticeAction, Priority, Variant};
use crate::ui::dialog_parts::{Row, radio_rows, say};
use crate::ui::links_settings::{Acceptance, LINKS_TARGET};
use crate::ui::request_wait;
use crate::ui::settings::CONNECTIONS_PAGE;
use crate::ui::settings_parts::{BUTTON, Button, Go, Heading, Look, Said, dialog};
use crate::ui::toasts::{Kind, Toast};

const KEY: &str = "thread-move:";
/// Begins the id of the notice of a move that failed, before the thread's and the move's.
const FAILED: &str = "thread-move-failed";

#[derive(Default)]
pub(crate) struct Handoffs {
    dialog: Option<Move>,
    /// The calls on their way, by the keys of their requests.
    jobs: BTreeMap<String, Job>,
    serial: u64,
    /// The open thread as it last waited to move.
    waiting: Option<Arc<Thread>>,
    /// The thread that the user keeps here from this client.
    kept: Option<String>,
}

/// The dialog's state.
struct Move {
    thread: String,
    /// The agent's request it answers.
    request: Option<Arc<TurnItem>>,
    /// The key of the question to the linked machines. Only its answer counts.
    asked: String,
    /// None while they are asked.
    places: Option<Result<Places, String>>,
    machine: Option<String>,
    /// The project chosen, and the machine it is on.
    project: Option<(String, String)>,
}

/// A call about a thread.
struct Job {
    thread: String,
    what: What,
}

enum What {
    /// To the machine of this name.
    Start(String),
    KeepHere,
    Dismiss,
    Adopt,
    /// Looks for the address of the thread `there`, on the machine of this id and this name.
    Address {
        machine: String,
        label: String,
        there: String,
    },
}

/// What a notice offers.
#[derive(Clone)]
pub(crate) enum Act {
    KeepHere,
    /// Moves again, to the machine of this id.
    TryAgain(String),
    CopyAddress(Handoff),
    Adopt,
}

impl Handoffs {
    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Another server: nothing of the last one's stays, nor the answers to come from it.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            serial: self.serial,
            ..Self::default()
        };
    }

    fn next_key(&mut self, what: &str) -> String {
        self.serial += 1;
        format!("{KEY}{what}:{}", self.serial)
    }

    fn has(&self, thread: &str, wanted: impl Fn(&What) -> bool) -> bool {
        let mut jobs = self.jobs.values();
        jobs.any(|job| job.thread == thread && wanted(&job.what))
    }

    /// Whether a move of `thread` was asked for, and the server did not answer yet.
    pub(crate) fn is_starting(&self, thread: &str) -> bool {
        self.has(thread, |what| matches!(what, What::Start(_)))
    }
}

impl App {
    fn offers_moves(&self) -> bool {
        peer_links::offered(&self.state.config) && self.access.may(OPERATE)
    }

    /// Whether the menu of `thread` offers to move it. A chat is not: it is several threads, its
    /// versions, in a folder outside Git, which the server does not move.
    pub(crate) fn can_offer_move(&self, thread: &Thread) -> bool {
        self.offers_moves() && handoff::can_start(thread) && !self.is_chat_thread(thread)
    }

    /// Whether `thread` must end something before it moves.
    pub(crate) fn move_waits(&self, thread: &Thread) -> bool {
        handoff::is_busy(thread) || self.handoffs.is_starting(&thread.id)
    }

    /// Whether the card of an agent's request to move its thread can accept it.
    pub(crate) fn move_acceptance(&self) -> Acceptance {
        if !peer_links::offered(&self.state.config) {
            Acceptance::Impossible(
                "This server does not move threads: the request can only be declined.",
            )
        } else if !self.access.may(OPERATE) {
            Acceptance::Refused(
                "Only someone who can run agents on this machine can move it or decline.",
            )
        } else {
            Acceptance::Offered {
                label: "Choose machine\u{2026}",
                note: STARTS_THERE,
            }
        }
    }

    /// Asks where `thread` may go, over the window. `machine` is chosen first, while it can take
    /// the thread. A thread whose move starts has nothing to ask.
    pub(crate) fn open_move(
        &mut self,
        thread: &str,
        machine: Option<String>,
        request: Option<Arc<TurnItem>>,
    ) {
        if self.handoffs.is_starting(thread) {
            return;
        }
        self.handoffs.dialog = Some(Move {
            thread: thread.to_owned(),
            request,
            asked: String::new(),
            places: None,
            machine,
            project: None,
        });
        self.ask_places();
    }

    fn ask_places(&mut self) {
        let key = self.handoffs.next_key("places");
        let connected = self.connected();
        let Some(open) = &mut self.handoffs.dialog else {
            return;
        };
        open.asked = key.clone();
        open.places = (!connected).then(|| Err("Not connected to the server.".into()));
        let payload = handoff::options(&open.thread);
        if connected {
            self.send_request(key, OPTIONS, payload);
        }
    }

    /// Closes the dialog once what it is about cannot move any more: the thread moves or went, or
    /// its agent's request was answered elsewhere.
    fn drop_outdated_move(&mut self) {
        let Some(open) = &self.handoffs.dialog else {
            return;
        };
        let mut threads = self.state.threads.iter();
        let thread = threads.find(|thread| thread.id == open.thread);
        // The list of threads may be empty while the client connects again.
        let gone = match thread {
            Some(thread) => !handoff::can_start(thread),
            None => self.connected(),
        };
        let answered = open.request.as_ref().is_some_and(|item| {
            let detail = self.current_detail().filter(|d| d.id() == item.thread_id);
            detail.is_some_and(|detail| {
                let waiting = agent_requests::pending(&detail);
                !waiting.iter().any(|other| other.id == item.id)
            })
        });
        if gone || answered || !self.offers_moves() {
            self.handoffs.dialog = None;
        }
    }

    /// Every frame: says why the move that the open thread waited for is gone, which the server
    /// does not.
    pub(crate) fn watch_move(&mut self) {
        let open = self.current_thread();
        let told = open.as_ref().and_then(|thread| handoff::of(thread));
        if told
            .as_ref()
            .is_some_and(|told| told.stage == Stage::Pending)
        {
            self.handoffs.waiting = open;
            return;
        }
        let Some(waited) = self.handoffs.waiting.take() else {
            return;
        };
        let kept = self.handoffs.kept.take();
        let Some(thread) = open.filter(|open| open.id == waited.id && told.is_none()) else {
            return;
        };
        if kept.as_ref() == Some(&thread.id) {
            return;
        }
        let detail = self.current_detail().filter(|d| d.id() == thread.id);
        let by_message = detail.is_some_and(|d| handoff::is_called_off_by_message(&waited, &d));
        let machine = handoff::of(&waited).map(|told| told.label);
        let machine = machine.unwrap_or_default();
        let about = if by_message {
            format!("A message sent or queued here called off its move to {machine}.")
        } else {
            format!(
                "Its move to {machine} was called off, by a message sent or queued here or from \
                 another client."
            )
        };
        let toast = Toast::new(Kind::Info, "This thread stays here").description(about);
        self.toasts.add(toast);
    }

    /// What is open over the window. Drawn before the rest, so that the keys it takes are gone
    /// for what stands behind.
    pub(crate) fn handoff_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        self.drop_outdated_move();
        let Some(mut open) = self.handoffs.dialog.take() else {
            return;
        };
        let request = open.request.clone();
        let request = request.as_deref();
        let places = open.places.clone();
        let places = places.as_ref();
        let list = places.and_then(|places| places.as_ref().ok());
        let chosen = list.and_then(|list| list.chosen(open.machine.as_deref(), request));
        let ready = chosen.is_some_and(|place| {
            !place.choose_project || open.project_on(place, request).is_some()
        });
        let mut threads = self.state.threads.iter();
        let thread = threads.find(|thread| thread.id == open.thread);
        let here = thread.and_then(|thread| self.state.project(&thread.project_id));
        let here = here.map_or("this one", |project| &project.title).to_owned();
        let label = match chosen {
            Some(place) => format!("Move to {}", place.label),
            None => "Move thread".into(),
        };
        let heading = Heading {
            title: "Continue on another machine",
            about: "The thread moves with its conversation and its code, including commits you \
                    have not pushed and uncommitted changes. This copy becomes read-only.",
            closes: true,
        };
        // The click that opened it for an agent's request may be the first of two.
        let read = request.is_none_or(|item| {
            let shown = (&item.id, places.is_some());
            request_wait::takes_presses(ui.ctx(), "move-request-dialog", shown)
        });
        let go = Go {
            label: &label,
            enabled: read && ready && self.connected(),
            danger: false,
        };
        let mut asked = None;
        let said = dialog(ui, screen, 512.0, &heading, &go, |ui| {
            say(ui, STARTS_THERE, theme::warning_foreground());
            say(ui, STAYS_HERE, theme::muted_foreground());
            match places {
                None => {
                    let muted = theme::muted_foreground();
                    say(ui, "Asking linked machines\u{2026}", muted);
                    None
                }
                Some(Err(error)) => {
                    say(ui, error, theme::error_foreground());
                    asked = button(ui, "Try again", self.connected()).then_some(Ask::Again);
                    None
                }
                Some(Ok(places)) if places.list.is_empty() && places.unread == 0 => {
                    let muted = theme::muted_foreground();
                    say(ui, "This machine has no linked machines.", muted);
                    let clicked = button(ui, "Link one in Settings", true);
                    asked = clicked.then_some(Ask::Settings);
                    None
                }
                Some(Ok(places)) => {
                    let first = open.places_rows(ui, places, chosen, request);
                    if let Some(place) = chosen {
                        open.project_rows(ui, place, request, &here);
                    }
                    first
                }
            }
        });
        match (said, chosen, asked) {
            (Some(Said::Go), Some(place), _) => {
                let project = open.project_on(place, request);
                let payload = handoff::start(&open.thread, &place.id, project, request);
                let what = What::Start(place.label.clone());
                self.send_job("start", START, open.thread, what, payload);
            }
            (Some(_), ..) => {}
            (None, _, Some(Ask::Settings)) => {
                self.open_settings_result(CONNECTIONS_PAGE, LINKS_TARGET.into());
            }
            (None, _, asked) => {
                self.handoffs.dialog = Some(open);
                if asked.is_some() {
                    self.ask_places();
                }
            }
        }
    }

    fn send_job(
        &mut self,
        name: &str,
        method: &'static str,
        thread: String,
        what: What,
        payload: Value,
    ) {
        let key = self.handoffs.next_key(name);
        self.handoffs.jobs.insert(key.clone(), Job { thread, what });
        self.send_request(key, method, payload);
    }

    /// The connection dropped: no answer will come.
    pub(crate) fn moves_connection_lost(&mut self) {
        if let Some(open) = &mut self.handoffs.dialog
            && open.places.is_none()
        {
            open.places = Some(Err("The connection was lost.".into()));
        }
        for job in std::mem::take(&mut self.handoffs.jobs).into_values() {
            self.move_unsaid(&job, "The connection was lost before the server answered.");
        }
    }

    /// The answers to the requests made here.
    pub(crate) fn move_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        if let Some(open) = &mut self.handoffs.dialog
            && open.asked == key
        {
            let places = result.clone().and_then(|answer| Places::read(&answer));
            open.places = Some(places.map_err(|error| {
                if error == NO_RECEIPT {
                    "The server did not answer in time.".into()
                } else {
                    error
                }
            }));
            return true;
        }
        let Some(job) = self.handoffs.jobs.remove(key) else {
            return true;
        };
        match (result, &job.what) {
            (
                Ok(answer),
                What::Address {
                    machine,
                    label,
                    there,
                },
            ) => self.copy_address(answer, machine, label, there),
            // The thread's own state tells the rest.
            (Ok(_), _) => {}
            (Err(error), _) if error == NO_RECEIPT => {
                self.move_unsaid(&job, "The server did not answer in time.");
            }
            (Err(error), what) => {
                if matches!(what, What::KeepHere) {
                    self.handoffs.kept = None;
                }
                let title = match what {
                    What::Start(label) => format!("Could not move the thread to {label}"),
                    What::KeepHere => "Could not cancel the move".into(),
                    What::Adopt => "Could not make it a normal thread".into(),
                    What::Address { .. } => "Could not copy the thread's address".into(),
                    // The notice is gone here, which is what was asked.
                    What::Dismiss => return true,
                };
                let toast = Toast::new(Kind::Error, title).description(error);
                self.toasts.add(toast);
            }
        }
        true
    }

    /// Nobody knows whether `job` was done: says so, unless the thread already tells it.
    fn move_unsaid(&mut self, job: &Job, why: &str) {
        let mut threads = self.state.threads.iter();
        let thread = threads.find(|thread| thread.id == job.thread);
        let stage = thread.and_then(|t| handoff::of(t)).map(|told| told.stage);
        let title = match &job.what {
            What::Start(_) if matches!(stage, Some(Stage::Departing | Stage::Departed(_))) => {
                return;
            }
            What::Start(label) => format!("The move to {label} may have started"),
            What::KeepHere => "The move may have been cancelled".into(),
            What::Adopt => "It may be a normal thread now".into(),
            What::Address { .. } => "Could not copy the thread's address".into(),
            What::Dismiss => return,
        };
        let about = format!("{why} The thread says where it continues.");
        self.toasts
            .add(Toast::new(Kind::Warning, title).description(about));
    }

    /// Puts the address of the thread `there` on the clipboard, from the list of linked machines.
    fn copy_address(&mut self, answer: &Value, machine: &str, label: &str, there: &str) {
        let machines = Machines::read(answer).unwrap_or_default();
        let found = machines.find(machine);
        let address = found.and_then(|machine| machine.thread_address(there));
        let toast = match (address, &self.egui_ctx) {
            (Some(address), Some(ctx)) => {
                ctx.copy_text(address.clone());
                Toast::new(Kind::Success, "Thread address copied").description(address)
            }
            _ => Toast::new(Kind::Warning, format!("No address is known for {label}"))
                .description("It is not linked to this machine any more. Open the thread there."),
        };
        self.toasts.add(toast);
    }

    /// Why nothing can be sent in the open thread, which left for another machine.
    pub(crate) fn move_send_block(&self) -> Option<&'static str> {
        handoff::closes_composer(self.current_thread()?.as_ref())
    }

    /// The same for the thread `id`, open or not.
    fn departure(&self, id: &str) -> Option<&'static str> {
        if self.selected.as_deref() == Some(id) {
            return self.move_send_block();
        }
        let mut threads = self.state.threads.iter();
        handoff::closes_composer(threads.find(|thread| thread.id == id)?)
    }

    /// Whether a message may go to `thread`, and says why when it left for another machine.
    /// `start_turn` asks it for every message, before what the message waits on leaves.
    pub(crate) fn may_send_to(&mut self, thread: &str) -> bool {
        let Some(reason) = self.departure(thread) else {
            return true;
        };
        self.notify(Kind::Warning, reason);
        false
    }

    /// Why `command` cannot leave: it is for the agent of a thread that left. `send` asks it for
    /// every command.
    pub(crate) fn departure_refusal(&self, command: &Value) -> Option<&'static str> {
        let thread = command["threadId"].as_str()?;
        let refused = handoff::is_for_agent(command);
        refused.then(|| self.departure(thread)).flatten()
    }

    /// What the notice above the composer says of the thread's move.
    pub(crate) fn move_notice(&self, thread: &Thread) -> Option<Notice> {
        let id = |what: &str| format!("{what}:{}", thread.id);
        let operates = self.access.may(OPERATE);
        let told = handoff::of(thread);
        let failed = |told: &Handoff| matches!(told.stage, Stage::Failed(_));
        // A move that failed is asked for again.
        if self.handoffs.is_starting(&thread.id) && told.as_ref().is_none_or(failed) {
            let title = "Asking the other machine\u{2026}".into();
            let (default, first) = (Variant::Default, Priority::Activity);
            return Some(Notice::new(id("thread-move"), default, first, ICON, title));
        }
        let Some(told) = told else {
            let origin = handoff::awaits_adoption(thread)?;
            let title = "This thread was moved here over a limited link".into();
            let (warning, urgent) = (Variant::Warning, Priority::Urgent);
            let mut notice = Notice::new(id("thread-adopt"), warning, urgent, ICON, title);
            notice.description = Some(format!(
                "Its agent can change only what {origin} started here and cannot use this \
                 machine's links, until you make it a normal thread."
            ));
            notice.tooltip = notice.description.clone();
            if operates {
                let label = "Make it a normal thread".into();
                notice.actions = vec![(label, NoticeAction::Move(Act::Adopt))];
            }
            return Some(notice);
        };
        let label = &told.label;
        let (title, description) = match &told.stage {
            Stage::Pending => (
                format!("Moving to {label} when this turn ends"),
                Some("Sending a message keeps it here instead.".into()),
            ),
            Stage::Departing => (format!("Moving to {label}\u{2026}"), None),
            Stage::Departed(_) => (
                format!("This thread continues on {label}"),
                Some("This copy is read-only.".into()),
            ),
            Stage::Failed(why) => (format!("Could not move to {label}"), why.clone()),
            Stage::Unknown(state) => (
                format!("This thread's move to {label} is in a state Pluto does not know"),
                Some(state.clone()),
            ),
        };
        let action = match &told.stage {
            Stage::Pending => operates.then(|| {
                let going = self
                    .handoffs
                    .has(&thread.id, |what| matches!(what, What::KeepHere));
                let label = if going {
                    "Keeping it\u{2026}"
                } else {
                    "Keep it here"
                };
                (label, Act::KeepHere)
            }),
            Stage::Departed(Some(_)) if self.access.may(ACCESS_READ) => {
                let going = self
                    .handoffs
                    .has(&thread.id, |what| matches!(what, What::Address { .. }));
                let label = if going {
                    "Copying\u{2026}"
                } else {
                    "Copy address"
                };
                Some((label, Act::CopyAddress(told.clone())))
            }
            Stage::Failed(_) if self.can_offer_move(thread) => {
                Some(("Try again", Act::TryAgain(told.machine.clone())))
            }
            _ => None,
        };
        let failed = failed(&told);
        let mut notice = if failed {
            let id = format!("{FAILED}:{}:{}", thread.id, told.id);
            let (warning, urgent) = (Variant::Warning, Priority::Urgent);
            Notice::new(id, warning, urgent, "triangle-alert", title)
        } else {
            let (default, first) = (Variant::Default, Priority::Activity);
            Notice::new(id("thread-move"), default, first, ICON, title)
        };
        // A narrow composer has no room for the second, which may be why the move failed.
        notice.tooltip = description.clone();
        notice.description = description;
        notice.dismissable = failed;
        let action = action.map(|(label, act)| (label.to_owned(), NoticeAction::Move(act)));
        notice.actions = action.into_iter().collect();
        Some(notice)
    }

    /// Does what a notice of `thread` offers, once.
    pub(crate) fn move_act(&mut self, thread: &Thread, act: Act) {
        let id = thread.id.clone();
        let (name, method, what, payload) = match act {
            Act::TryAgain(machine) => {
                self.open_move(&id, Some(machine), None);
                return;
            }
            Act::KeepHere => ("keep", CANCEL, What::KeepHere, handoff::keep_here(&id)),
            Act::Adopt => ("adopt", ADOPT, What::Adopt, handoff::adopt(&id)),
            Act::CopyAddress(told) => {
                let Stage::Departed(Some(there)) = told.stage else {
                    return;
                };
                let what = What::Address {
                    machine: told.machine,
                    label: told.label,
                    there,
                };
                ("address", peer_links::LIST, what, json!({}))
            }
        };
        let same = |other: &What| std::mem::discriminant(other) == std::mem::discriminant(&what);
        if !self.handoffs.has(&id, same) {
            if matches!(what, What::KeepHere) {
                self.handoffs.kept = Some(id.clone());
            }
            self.send_job(name, method, id, what, payload);
        }
    }

    /// The notice `id` was put away. A move that failed is then forgotten by the server too, and
    /// by the other clients.
    pub(crate) fn move_notice_dismissed(&mut self, id: &str) {
        let Some(thread) = self.current_thread() else {
            return;
        };
        let Some(told) = handoff::of(&thread) else {
            return;
        };
        if id == format!("{FAILED}:{}:{}", thread.id, told.id) && self.access.may(OPERATE) {
            let payload = handoff::dismiss(&thread.id, &told.id);
            self.send_job("dismiss", CANCEL, thread.id.clone(), What::Dismiss, payload);
        }
    }
}

const ICON: &str = "monitor";
/// Said before anything moves.
const STARTS_THERE: &str = "The other machine starts working on it at once, on its own accounts.";
const STAYS_HERE: &str = "Files that Git ignores, such as .env, stay behind.";

/// What was asked for inside the dialog.
#[derive(Clone, Copy)]
enum Ask {
    Again,
    Settings,
}

impl Move {
    /// The project chosen on `place`, or the one the agent named there. None leaves it to the
    /// server, which then takes the one it found.
    fn project_on<'a>(&'a self, place: &Place, request: Option<&'a TurnItem>) -> Option<&'a str> {
        let picked = self.project.as_ref();
        let picked = picked.filter(|(machine, id)| {
            let candidates = place.candidates(request);
            let mut offered = candidates.iter();
            *machine == place.id && offered.any(|candidate| candidate.id() == id)
        });
        let picked = picked.map(|(_, id)| id.as_str());
        picked.or_else(|| place.suggested_project(request))
    }

    /// The machines, each with why it cannot take the thread.
    fn places_rows(
        &mut self,
        ui: &mut Ui,
        places: &Places,
        chosen: Option<&Place>,
        request: Option<&TurnItem>,
    ) -> Option<Id> {
        ui.add_space(16.0);
        let rows: Vec<_> = places
            .list
            .iter()
            .map(|place| Row {
                icon: Some("server"),
                title: &place.label,
                about: place.obstacle(request).unwrap_or_default(),
                warning: None,
                on: chosen.is_some_and(|chosen| chosen.id == place.id),
                enabled: place.takes(request),
            })
            .collect();
        let drawn = radio_rows(ui, "Machine to continue on", &rows);
        if let Some(index) = drawn.chosen {
            self.machine = Some(places.list[index].id.clone());
        }
        if places.unread > 0 {
            let words = "Some machines are in a form that this version of Pluto cannot read.";
            say(ui, words, theme::warning_foreground());
        }
        drawn.first
    }

    /// The project that the thread goes on in on `place`, or those to choose it from. `here` is
    /// the name of its project on this machine.
    fn project_rows(&mut self, ui: &mut Ui, place: &Place, request: Option<&TurnItem>, here: &str) {
        let candidates = place.candidates(request);
        let words = match candidates[..] {
            [] if place.without_project => {
                "It continues there without a project, as here.".to_owned()
            }
            [] => format!("{} did not say in which project it continues.", place.label),
            [Candidate::Found(_)] => {
                format!("It continues there in the project that has the same repository as {here}.")
            }
            _ => String::new(),
        };
        if !words.is_empty() {
            say(ui, &words, theme::muted_foreground());
            return;
        }
        ui.add_space(16.0);
        let picked = self.project_on(place, request);
        let found = format!("The project that has the same repository as {here}");
        let rows: Vec<_> = candidates
            .iter()
            .map(|candidate| {
                let (title, about) = match candidate {
                    Candidate::Listed(project) => (&*project.title, &*project.folder),
                    Candidate::Named(id) => (*id, "Named by the agent. Only its id is known here."),
                    Candidate::Found(_) => (&*found, ""),
                };
                Row {
                    icon: Some("folder"),
                    title,
                    about,
                    warning: None,
                    on: picked == Some(candidate.id()),
                    enabled: true,
                }
            })
            .collect();
        let name = format!("Project on {}", place.label);
        if let Some(index) = radio_rows(ui, &name, &rows).chosen {
            self.project = Some((place.id.clone(), candidates[index].id().to_owned()));
        }
    }
}

/// A small button on a line of its own.
fn button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let button = Button::new(label, Look::Outline).enabled(enabled);
    let size = Vec2::new(ui.available_width(), 10.0 + BUTTON);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = Pos2::new(rect.left(), rect.top() + 10.0);
    button.show(ui, at, ui.id().with(label)).clicked()
}
