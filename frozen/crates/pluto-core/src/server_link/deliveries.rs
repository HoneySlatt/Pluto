//! What starts or feeds a turn, kept from its first try to its receipt, so that it is done once
//! whatever becomes of the connection: a message, a launch, the images they carry, an answer, a
//! change of what waits in the queue.
//!
//! The server keeps the receipt of each `commandId` and does a command once, however many times it
//! comes (`orchestration-v2/Orchestrator.ts`, `ThreadLaunchService.ts`); it stores a message's
//! images under the same ids each time. So what has no receipt goes again exactly as it was made,
//! and comes back to the client only when the server refused it.
//!
//! A message goes in steps when something must be done before it: its images are stored, its thread
//! is made, approvals are declined. The client sends each once it has the answer to the last. They
//! keep the place of the message in its thread, so that nothing written later passes it.
//!
//! In memory only, and at most [`MOST`] at a time.

use crate::model::State;
use crate::protocol::{Action, Connection, Event, NO_RECEIPT, Route, STOPPED};

/// Far more than a person writes between two receipts. Past it a command does not leave, and its
/// client says so ([`TOO_MANY`]).
pub(super) const MOST: usize = 32;
/// How many times one connection is given the same command. A server that answers none of them has a
/// trouble that one more would not solve: the next connection starts over.
const TRIES: u8 = 3;

/// Why an answer that waited is given up: its thread asks nothing any more.
pub const REQUEST_ENDED: &str = "The request ended before the server confirmed your answer, which it may have taken: check the conversation.";
/// Why a command did not leave, [`MOST`] of them being without their receipt.
pub const TOO_MANY: &str = "Too many messages wait for the server already. Nothing was sent.";
/// Why what waited for a server is given up when another one answers at its address.
pub const ANOTHER_SERVER: &str =
    "Another server answers at this address now: nothing was sent to it.";

/// How far something that the link keeps has gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sending {
    /// Its first try is on its way.
    OnItsWay,
    /// The connection was cut, the receipt is late, or an earlier message of its thread waits: it
    /// goes by itself.
    Waits,
}

struct Delivery {
    /// Where its answer comes, which no two of them share.
    route: Route,
    action: Action,
    /// The order in which messages were made; the steps of one share it.
    place: u64,
    /// Its client sends the rest of the message once it has the answer.
    step: bool,
    /// How many times the present connection was given it.
    tries: u8,
    /// The server may be at work on it: another try would be too early.
    under_way: bool,
    /// A try of it had no answer: the server may have done it.
    unanswered: bool,
    /// It had to wait, or an earlier step of its message had: that is what its writer is shown.
    waited: bool,
}

impl Delivery {
    /// Its place for the rest of its message, when it is a step of one.
    fn answered(&self) -> Option<Answered> {
        let thread = thread_of(&self.action).filter(|_| self.step)?;
        Some(Answered {
            thread: thread.to_owned(),
            place: self.place,
            waited: self.waited,
        })
    }

    /// Whether what its thread sends next must stay behind until the server took it. While it
    /// waits, that would pass it. A message on its first try is given its time: what the owner
    /// sends meanwhile does not hang on the upload of an image.
    fn holds_the_next(&self) -> bool {
        self.waited && (!self.under_way || self.step || !taken_in_order(&self.action))
    }
}

/// A step that has its answer.
struct Answered {
    thread: String,
    place: u64,
    waited: bool,
}

#[derive(Default)]
pub(super) struct Deliveries {
    /// By their places.
    kept: Vec<Delivery>,
    /// The next place.
    places: u64,
    /// Since the last [`Self::give_by`]: what their threads send until the next one is the rest of
    /// their messages.
    answered: Vec<Answered>,
    /// Taken back on the present connection: what the server says of them is for nobody.
    taken_back: Vec<Route>,
    /// Never to be sent, and not told yet.
    given_up: Vec<Event>,
    /// The present connection told the whole list of threads.
    listed: bool,
}

/// Whether `action` starts or feeds a turn. A change of access or mode is of these: a message goes
/// after it, and must not run without. `queue.resume` is not: done twice, it starts two messages.
pub(crate) fn feeds_a_turn(action: &Action) -> bool {
    match action {
        Action::Dispatch(command) => {
            matches!(
                command["type"].as_str(),
                Some("message.dispatch" | "queued-message.promote-to-steer" | "queued-run.edit")
            ) || changes_a_mode(action)
                || request_answered(action).is_some()
        }
        Action::Request { method, .. } => matches!(
            *method,
            "orchestration.launchThread" | "assets.persistChatAttachments"
        ),
        _ => false,
    }
}

/// Whether the link may keep `action`: it is one of those, or it makes the thread of a message,
/// which its client then passes to [`super::ServerLink::send_kept`].
pub(crate) fn may_be_kept(action: &Action) -> bool {
    feeds_a_turn(action)
        || matches!(action, Action::Dispatch(command)
            if matches!(command["type"].as_str(), Some("thread.create" | "thread.fork")))
}

/// Whether the server takes `action` in its turn among those of its thread, and does it once though
/// it is asked twice at the same time. So it is for a command, done under its thread's lock where
/// its receipt is looked for first (`Orchestrator.ts`); not for what comes before the lock: the
/// files of a command are copied (`ThreadMessageIntake.ts`), the folder of a new thread is made
/// (`ThreadLaunchService.ts`), images are stored (`ws.ts`).
fn taken_in_order(action: &Action) -> bool {
    let Action::Dispatch(command) = action else {
        return false;
    };
    let none = |files: &serde_json::Value| match files {
        serde_json::Value::Array(files) => files.is_empty(),
        serde_json::Value::Object(files) => files.is_empty(),
        _ => true,
    };
    none(&command["attachments"]) && none(&command["attachmentsByQuestionId"])
}

/// Whether `action` changes the access or the mode of a thread, for the message that follows it.
fn changes_a_mode(action: &Action) -> bool {
    let Action::Dispatch(command) = action else {
        return false;
    };
    matches!(
        command["type"].as_str(),
        Some("thread.runtime-mode.set" | "thread.interaction-mode.set")
    )
}

/// The agent's request that `action` answers.
fn request_answered(action: &Action) -> Option<&str> {
    let Action::Dispatch(command) = action else {
        return None;
    };
    let answers = matches!(
        command["type"].as_str(),
        Some("runtime-request.respond" | "thread.user-input.dismiss")
    );
    answers.then(|| command["requestId"].as_str().unwrap_or_default())
}

fn thread_of(action: &Action) -> Option<&str> {
    match action {
        // The new thread, where its message goes.
        Action::Dispatch(command) if command["type"] == "thread.fork" => {
            command["targetThreadId"].as_str()
        }
        Action::Dispatch(command) => command["threadId"].as_str(),
        Action::Request { payload, .. } => payload["threadId"].as_str(),
        _ => None,
    }
}

fn route_of(action: &Action) -> Option<Route> {
    match action {
        Action::Dispatch(command) => Some(Route::Command(command["commandId"].as_str()?.into())),
        Action::Request { key, .. } => Some(Route::Rpc(key.clone())),
        _ => None,
    }
}

/// Whether the list shows that `thread` waits for an answer. It names one request alone, the newest
/// approval (`ProjectionStore.ts`): another may wait behind that one, and only the server knows.
fn asks(state: &State, thread: &str) -> bool {
    let mut threads = state.threads.iter();
    let thread = threads.find(|listed| listed.id == thread);
    thread.is_some_and(|thread| thread.pending_runtime_request.is_some())
}

impl Deliveries {
    /// Keeps `action`, that [`may_be_kept`], until its receipt; false when too many wait already.
    /// A `step` is what its client sends the rest of a message after; a request always is.
    pub fn keep(&mut self, action: Action, step: bool) -> bool {
        let Some(route) = route_of(&action) else {
            return false;
        };
        // The same command, that its client asks again: it is kept once, in its place.
        let same = self.kept.iter().position(|kept| kept.route == route);
        let same = same.map(|at| self.kept.remove(at));
        if self.kept.len() >= MOST {
            return false;
        }
        // Its client handles the answers in their order, and sends one thing for each.
        let mut answered = self.answered.iter();
        let before = answered.position(|before| Some(&*before.thread) == thread_of(&action));
        let before = before.map(|at| self.answered.remove(at));
        let before = before.map(|before| (before.place, before.waited));
        let same = same.map(|same| (same.place, same.waited));
        let (place, waited) = same.or(before).unwrap_or_else(|| {
            self.places += 1;
            (self.places, false)
        });
        let at = self.kept.partition_point(|kept| kept.place <= place);
        let step = step || matches!(action, Action::Request { .. });
        self.kept.insert(
            at,
            Delivery {
                route,
                action,
                place,
                step,
                tries: 0,
                under_way: false,
                unanswered: false,
                waited,
            },
        );
        true
    }

    /// Gives `connection` what waits for a try, in order: nothing but the owner's answer to the agent
    /// passes an earlier message of its thread that waits. An answer whose first try was lost waits for the list, which says whether
    /// its thread still asks.
    pub fn give(&mut self, connection: &Connection) {
        let mut behind: Vec<Option<&str>> = Vec::new();
        for delivery in &mut self.kept {
            let thread = thread_of(&delivery.action);
            // The rest of a message that waited is on its way here.
            let unfinished = self.answered.iter().any(|before| {
                before.waited && before.place < delivery.place && Some(&*before.thread) == thread
            });
            // The agent stands still until it has the owner's answer: that goes whatever waits.
            let answer = !delivery.step && request_answered(&delivery.action).is_some();
            if thread.is_some() && !answer && (unfinished || behind.contains(&thread)) {
                delivery.waited = true;
                continue;
            }
            let for_the_list =
                delivery.unanswered && !self.listed && request_answered(&delivery.action).is_some();
            if !delivery.under_way && !for_the_list && delivery.tries < TRIES {
                delivery.tries += 1;
                delivery.under_way = true;
                connection.send(delivery.action.clone());
            }
            if delivery.holds_the_next() {
                behind.push(thread_of(&delivery.action));
            }
        }
    }

    /// The same once `state` holds what the connection said: an answer is not sent again to a
    /// thread that asks nothing any more. What is given up comes back as failures of its routes.
    pub fn give_by(&mut self, connection: &Connection, state: &State) -> Vec<Event> {
        self.answered.clear();
        let mut given_up = std::mem::take(&mut self.given_up);
        if self.listed {
            let ended = self.kept.extract_if(.., |kept| {
                let answers = request_answered(&kept.action).is_some();
                let thread = thread_of(&kept.action).unwrap_or_default();
                answers && kept.unanswered && !kept.under_way && !asks(state, thread)
            });
            for kept in ended {
                // Its message may do without it, and goes on once its client is told.
                self.answered.extend(kept.answered());
                given_up.push(Event::Failed(kept.route, REQUEST_ENDED.into()));
            }
        }
        self.give(connection);
        given_up
    }

    /// Reads an event of the present connection, and returns it unless it is the link's alone.
    pub fn heard(&mut self, event: Event) -> Option<Event> {
        let (route, why) = match &event {
            Event::Data(Route::Shell, item) => {
                self.listed |= State::lists_all(item);
                return Some(event);
            }
            Event::Data(route, _) => (route, None),
            Event::Failed(route, why) => (route, Some(why.as_str())),
            Event::Disconnected(_) | Event::Slow(_) => return Some(event),
        };
        if self.taken_back.contains(route) {
            return None;
        }
        let Some(at) = self.kept.iter().position(|kept| kept.route == *route) else {
            // Stopped or late, it may be done or not: that is what its client is told.
            return Some(match event {
                Event::Failed(route, why) if why == STOPPED => {
                    Event::Failed(route, NO_RECEIPT.into())
                }
                event => event,
            });
        };
        if let Some(NO_RECEIPT | STOPPED) = why {
            let kept = &mut self.kept[at];
            kept.waited = true;
            kept.unanswered = true;
            // Late, it may still be under way, for as long as this connection.
            kept.under_way = why == Some(NO_RECEIPT) && !taken_in_order(&kept.action);
            return None;
        }
        let kept = self.kept.remove(at);
        if why.is_none() {
            self.answered.extend(kept.answered());
        }
        Some(event)
    }

    /// The connection is gone: no answer will come from it.
    pub fn cut(&mut self) {
        self.listed = false;
        self.taken_back.clear();
        self.answered.clear();
        for kept in &mut self.kept {
            kept.unanswered |= kept.tries > 0;
            kept.tries = 0;
            kept.under_way = false;
            kept.waited = true;
        }
    }

    /// Another server answers where the last one did.
    pub fn moved(&mut self) {
        let kept = self.kept.drain(..);
        let lost = kept.map(|kept| Event::Failed(kept.route, ANOTHER_SERVER.into()));
        self.given_up.extend(lost);
    }

    pub fn sending(&self, route: &Route) -> Option<Sending> {
        let kept = self.kept.iter().find(|kept| kept.route == *route)?;
        Some(if kept.waited {
            Sending::Waits
        } else {
            Sending::OnItsWay
        })
    }

    pub fn waiting(&self) -> impl Iterator<Item = &Route> {
        let waiting = self.kept.iter().filter(|kept| kept.waited);
        waiting.map(|kept| &kept.route)
    }

    /// Stops sending what answers to `route`, with the change of access or mode that its thread
    /// made for it. Whether the link still kept it.
    pub fn take_back(&mut self, route: &Route) -> bool {
        let Some(at) = self.kept.iter().position(|kept| kept.route == *route) else {
            return false;
        };
        let thread = thread_of(&self.kept[at].action).map(str::to_owned);
        let before = &self.kept[..at];
        // Those made for an earlier message of the thread stay with it, and so does the step that
        // such a message has reached.
        let others = |kept: &Delivery| {
            thread_of(&kept.action) == thread.as_deref()
                && (kept.step || !changes_a_mode(&kept.action))
        };
        let from = before.iter().rposition(others).map_or(0, |other| other + 1);
        let mut index = 0..;
        let taken = self.kept.extract_if(.., |kept| {
            let made_for_it = thread_of(&kept.action) == thread.as_deref();
            let index = index.next().unwrap_or_default();
            index == at || (from..at).contains(&index) && made_for_it
        });
        self.taken_back.extend(taken.map(|kept| kept.route));
        true
    }
}
