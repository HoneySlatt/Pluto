//! Settings → Connections, the machines linked to the server's own, where its agents may start and
//! drive threads (T3's `LinkedEnvironmentsSettings.tsx`), and the acceptance of an agent's request
//! for such a link (`LinkRequestCard.tsx`).
//!
//! To list them the server asks each machine whether it answers. So the list is asked for when
//! somebody is about to read it, and never on a timer: as the page or a request's dialog opens,
//! after a change, and as the window comes back. `page` draws the list and `form` the dialog that
//! links a machine; `pluto_core::peer_links` reads what the server says and words the calls.
//!
//! A pairing code is a credential. It is in the dialog's field until the link is made, the machine
//! it was typed for changes or the dialog closes, and nowhere else.
//!
//! Not ported, as they take connections of the client's own to several machines: linking several
//! at once, linking back, and pairing codes that the client makes there by itself.

mod form;
mod page;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use pluto_core::access::{ACCESS_READ, ACCESS_WRITE, Failure};
use pluto_core::agent_requests;
use pluto_core::peer_links::{self, Machines, Named, Outcome};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::app::{App, Screen};
use crate::model::TurnItem;
use crate::protocol::NO_RECEIPT;
use crate::ui::settings::CONNECTIONS_PAGE;
use crate::ui::toasts::{Kind, Toast};
use form::Form;
pub(crate) use page::LINKS_TARGET;

/// Begins the keys of the requests made here.
const KEY: &str = "peer-links:";

#[derive(Default)]
pub(crate) struct PeerLinks {
    /// The page shows the list.
    open: bool,
    /// The window had the keyboard as of the last frame.
    window_focused: bool,
    listing: Listing,
    machines: Option<Machines>,
    /// Why the list could not be read.
    failure: Option<String>,
    dialog: Option<Dialog>,
    /// The changes on their way, by the keys of their requests.
    jobs: BTreeMap<String, Job>,
    /// The requests whose answer the server took, until it says how the link went.
    accepted: Vec<Arc<TurnItem>>,
    /// Tells this page's requests from those of one opened before.
    serial: u64,
}

#[derive(Default, PartialEq)]
enum Listing {
    #[default]
    Wanted,
    /// By the key of its request. Only its answer counts.
    Asked(String),
    /// It came, or could not.
    Here,
}

enum Dialog {
    Link(Box<Form>),
    /// Asks before a machine is forgotten.
    Forget(Named),
}

struct Job {
    what: What,
    /// The machine, by its name or its address.
    label: String,
    /// What a refusal must not repeat.
    code: Zeroizing<String>,
}

enum What {
    Link,
    Accept(Arc<TurnItem>),
    /// By the machine's id.
    Unlink(String),
}

impl PeerLinks {
    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Another server: nothing of the last one's stays, nor the answers to come from it.
    pub(crate) fn forget_server(&mut self) {
        // The next one's requests do not take their keys again.
        *self = Self {
            serial: self.serial,
            ..Self::default()
        };
    }

    fn form(&mut self) -> Option<&mut Form> {
        match &mut self.dialog {
            Some(Dialog::Link(form)) => Some(form),
            _ => None,
        }
    }

    fn next_key(&mut self, what: &str) -> String {
        self.serial += 1;
        format!("{KEY}{what}:{}", self.serial)
    }

    fn is_forgetting(&self, machine: &str) -> bool {
        let mut jobs = self.jobs.values();
        jobs.any(|job| matches!(&job.what, What::Unlink(id) if id == machine))
    }
}

/// Whether an agent's request can be accepted here, and what its card says of it.
pub(crate) enum Acceptance {
    /// Not in a dialog: the card itself says and does what there is.
    InCard,
    /// The server refuses it to everyone, for this reason.
    Impossible(&'static str),
    /// This connection may not answer at all.
    Refused(&'static str),
    Offered {
        label: &'static str,
        /// What the answer sets off.
        note: &'static str,
    },
}

impl App {
    /// Why nothing can be linked or forgotten now.
    fn links_stopped(&self) -> Option<&'static str> {
        if !self.connected() {
            Some("Not connected to the server.")
        } else if !self.access.may(ACCESS_WRITE) {
            Some("This connection does not have the access:write scope.")
        } else {
            None
        }
    }

    /// Every frame: asks for the list while somebody reads it, and follows the requests answered.
    pub(crate) fn watch_links(&mut self) {
        let offered = peer_links::offered(&self.state.config);
        let on_page = self.screen == Screen::Main && self.settings_page == Some(CONNECTIONS_PAGE);
        let open = on_page && offered;
        let answered = self.links.form().and_then(|form| form.request());
        let answered = answered.is_some_and(|item| !offered || !self.request_waits(&item));
        let links = &mut self.links;
        let of_page = match &links.dialog {
            Some(Dialog::Link(form)) => form.request().is_none(),
            Some(Dialog::Forget(_)) => true,
            None => false,
        };
        let busy = links.form().is_some_and(|form| form.job.is_some());
        if of_page && !open || answered && !busy {
            links.dialog = None;
        }
        links.open = open;
        let back = self.focused && !links.window_focused;
        links.window_focused = self.focused;
        if back && links.listing == Listing::Here {
            links.listing = Listing::Wanted;
        }
        self.tell_accepted();

        let links = &mut self.links;
        if !links.open && links.form().is_none() {
            links.listing = Listing::Wanted;
            links.machines = None;
            links.failure = None;
        } else if links.listing == Listing::Wanted
            && self.connected()
            && self.access.may(ACCESS_READ)
        {
            let key = self.links.next_key("list");
            self.links.listing = Listing::Asked(key.clone());
            self.send_request(key, peer_links::LIST, json!({}));
        }
    }

    /// Whether the request `item` still waits for an answer, as far as the client knows.
    fn request_waits(&self, item: &TurnItem) -> bool {
        match self.current_detail() {
            Some(detail) => {
                let waiting = agent_requests::pending(&detail);
                detail.id() == item.thread_id && waiting.iter().any(|other| other.id == item.id)
            }
            // The thread is being read again.
            None => self.selected.as_deref() == Some(&item.thread_id),
        }
    }

    /// The server takes an answer even when the other machine then refuses the link: it says so
    /// in the thread, where the request was.
    fn tell_accepted(&mut self) {
        if self.links.accepted.is_empty() {
            return;
        }
        let detail = self.current_detail();
        let mut told = Vec::new();
        self.links.accepted.retain(|asked| {
            // In another thread, it is read when its thread is.
            let detail = detail.as_ref().filter(|d| d.id() == asked.thread_id);
            let Some(detail) = detail else {
                return false;
            };
            let Some(item) = detail.turn_items.iter().find(|item| item.id == asked.id) else {
                return false;
            };
            let outcome = peer_links::outcome(item);
            let ended = outcome.is_some();
            told.extend(outcome);
            !ended
                && agent_requests::pending(detail)
                    .iter()
                    .any(|i| i.id == asked.id)
        });
        for outcome in told {
            self.toasts.add(match outcome {
                Outcome::Linked(name) => Toast::new(Kind::Success, format!("Linked {name}")),
                Outcome::Failed(why) => {
                    let why = why.unwrap_or_else(|| "The other machine refused.".into());
                    Toast::new(Kind::Error, "Could not link the machine").description(why)
                }
            });
        }
    }

    /// Whether the card of `item`, a request for a link, can accept it.
    pub(crate) fn link_acceptance(&self, item: &TurnItem) -> Acceptance {
        if !peer_links::offered(&self.state.config) {
            Acceptance::Impossible(
                "This server does not link machines: the request can only be declined.",
            )
        } else if !self.access.may(ACCESS_WRITE) {
            Acceptance::Refused("Only a session that manages access here can answer this.")
        } else {
            Acceptance::Offered {
                label: if agent_requests::filled(item, "url").is_some() {
                    "Review link\u{2026}"
                } else {
                    "Choose machine\u{2026}"
                },
                note: "Your answer wakes the agent, which goes on with its work.",
            }
        }
    }

    /// Whether the user accepted the request `item`, and its thread does not say so yet.
    pub(crate) fn link_accepted(&self, item: &TurnItem) -> bool {
        let is_it = |other: &TurnItem| other.id == item.id && other.thread_id == item.thread_id;
        let mut jobs = self.links.jobs.values();
        jobs.any(|job| matches!(&job.what, What::Accept(other) if is_it(other)))
            || self.links.accepted.iter().any(|other| is_it(other))
    }

    /// Opens the dialog that accepts the request `item`.
    pub(crate) fn review_link_request(&mut self, item: &Arc<TurnItem>) {
        self.links.dialog = Some(Dialog::Link(Box::new(Form::request_of(item.clone()))));
    }

    /// The connection dropped: no answer will come, and the list may change meanwhile.
    pub(crate) fn links_connection_lost(&mut self) {
        self.links.listing = Listing::Wanted;
        for (key, job) in std::mem::take(&mut self.links.jobs) {
            let why = "The connection was lost before the server answered.";
            self.link_failed(&key, &job, Failure::Unsaid(why.into()));
        }
    }

    /// The answers to the requests made here.
    pub(crate) fn links_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        if matches!(&self.links.listing, Listing::Asked(asked) if asked == key) {
            self.links.listing = Listing::Here;
            let listed = result.clone().and_then(|answer| Machines::read(&answer));
            self.links.failure = listed.as_ref().err().cloned();
            self.links.machines = listed.ok();
        } else if let Some(job) = self.links.jobs.remove(key) {
            // The list on its way, if there is one, may have been read before the change.
            self.links.listing = Listing::Wanted;
            match result {
                Ok(answer) => self.link_done(key, job, answer),
                Err(error) => {
                    let failure = if error == NO_RECEIPT {
                        Failure::Unsaid("The server did not answer in time.".into())
                    } else {
                        Failure::Refused(peer_links::failure(error, &job.code))
                    };
                    self.link_failed(key, &job, failure);
                }
            }
        }
        true
    }

    fn link_done(&mut self, key: &str, job: Job, answer: &Value) {
        if self.links.form().is_some_and(|form| form.job_is(key)) {
            self.links.dialog = None;
        }
        match job.what {
            What::Link => {
                let label = answer["label"].as_str().unwrap_or(&job.label);
                let toast = Toast::new(Kind::Success, format!("Linked {label}"));
                self.toasts.add(toast);
            }
            What::Accept(item) => self.links.accepted.push(item),
            What::Unlink(_) => {
                if peer_links::left_open_there(answer) {
                    let label = &job.label;
                    let about = format!(
                        "Revoke \"T3 Code \u{b7} \u{2026}\" under Authorized clients in {label}'s \
                         settings to end the session there too."
                    );
                    let title = format!("{label} did not answer");
                    self.toasts
                        .add(Toast::new(Kind::Warning, title).description(about));
                }
            }
        }
    }

    /// Says why a change was not made, or that it may have been. The dialog it came from says so
    /// itself while it is open, with all that was typed there.
    fn link_failed(&mut self, key: &str, job: &Job, failure: Failure) {
        let (refused, unsaid) = match job.what {
            What::Link => (
                format!("Could not link {}", job.label),
                format!("{} may have been linked", job.label),
            ),
            What::Accept(_) => (
                "Could not answer the link request".into(),
                "Your answer may have reached the agent".into(),
            ),
            What::Unlink(_) => (
                format!("Could not forget {}", job.label),
                format!("{} may have been forgotten", job.label),
            ),
        };
        let (kind, title, why) = match failure {
            Failure::Refused(why) => (Kind::Error, refused, why),
            Failure::Unsaid(why) => (Kind::Warning, unsaid, why),
        };
        if let Some(form) = self.links.form().filter(|form| form.job_is(key)) {
            form.job = None;
            form.failure = Some(match kind {
                Kind::Warning => format!("{title}. {why}"),
                _ => why,
            });
        } else {
            self.toasts.add(Toast::new(kind, title).description(why));
        }
    }

    fn forget_link(&mut self, machine: Named) {
        let key = self.links.next_key("unlink");
        let job = Job {
            what: What::Unlink(machine.id.clone()),
            label: machine.label,
            code: Zeroizing::default(),
        };
        self.links.jobs.insert(key.clone(), job);
        self.send_request(key, peer_links::UNLINK, peer_links::unlink(&machine.id));
    }
}
