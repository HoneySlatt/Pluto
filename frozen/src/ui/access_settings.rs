//! Settings → Connections, who may use the server (T3's `ConnectionsSettings.tsx` with
//! `view="access"`, `AuthorizedClientsSettings.tsx`): the pairing links, the paired clients, and
//! their ends.
//!
//! The server keeps the lists live while the page is open, and no longer. The changes are calls of
//! its HTTP API, one at a time, each on a thread of its own. `page` draws the lists and `dialogs`
//! what opens over them; `pluto_core::access` reads the lists and makes the calls.
//!
//! A link's code is a credential. It is here from the answer that creates the link until the page
//! closes, the link ends or the server changes, masked until it is asked for, and nowhere else. So
//! is the QR code that a phone scans, which holds it, drawn only once it is asked for.
//!
//! Not ported: T3's cloud (T3 Connect, its relay, tunnels and devices), the sign-in of other apps
//! through MCP, and the server's own network settings.

mod dialogs;
mod page;
#[cfg(test)]
pub(super) mod tests;

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use chrono::{DateTime, Utc};
use pluto_core::access::{
    self, ACCESS_READ, ACCESS_WRITE, Answer, Call, Created, Failure, Grants, Listing, counted,
};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::app::{App, Screen};
use crate::protocol::Action;
use crate::ui::qr_code::Symbol;
use crate::ui::settings::CONNECTIONS_PAGE;
use crate::ui::toasts::{Kind, Toast};
use dialogs::Dialog;

const STREAM: &str = "access:live";

/// The page's state, and what this connection may do.
#[derive(Default)]
pub(crate) struct AccessSettings {
    session: Session,
    open: bool,
    /// The server sends the lists' changes.
    following: bool,
    /// None until the server sent them, or this client created a link.
    listing: Option<Listing>,
    failure: Option<String>,
    /// The codes of the links created since the page opened, by the links' ids.
    codes: BTreeMap<String, Code>,
    /// The change on its way.
    job: Option<Job>,
    dialog: Option<Dialog>,
}

/// What the server said of this connection's permissions.
#[derive(Default)]
enum Session {
    #[default]
    Unsaid,
    /// It could not say.
    Failed,
    Known(Grants),
}

struct Code {
    text: Zeroizing<String>,
    shown: bool,
    /// What was copied last, and when.
    copied: Option<(Copied, f64)>,
    /// The link for a phone to scan, from the press that asks for it to the one that hides it.
    scan: Option<Scan>,
}

/// A link as a QR code.
struct Scan {
    /// Where the phone that scans it connects.
    address: String,
    /// None when the link is too long for a code that a phone reads.
    symbol: Option<Symbol>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Copied {
    Link,
    Code,
}

/// A call to the server. Its answer goes nowhere once this is dropped.
struct Job {
    call: Call,
    answer: Receiver<Result<Answer, Failure>>,
    /// The page it came from is still open, with its dialog when it came from one.
    attended: bool,
}

impl AccessSettings {
    /// What the server answered about this connection's session.
    pub(crate) fn set_session(&mut self, answer: &Result<Value, String>) {
        self.session = match answer {
            Ok(session) => Session::Known(Grants::of(session)),
            Err(_) => Session::Failed,
        };
    }

    /// Until the server said what the connection may do, everything is offered: it refuses the
    /// rest itself.
    pub(crate) fn may(&self, scope: &str) -> bool {
        match &self.session {
            Session::Known(grants) => grants.allow(scope),
            Session::Unsaid | Session::Failed => true,
        }
    }

    /// Why nobody can be let in or out now, whatever the change.
    fn stopped(&self, connected: bool) -> Option<&'static str> {
        if !connected {
            Some("Not connected to the server.")
        } else if !self.may(ACCESS_WRITE) {
            Some("This connection does not have the access:write scope.")
        } else {
            None
        }
    }

    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// The page closes, with the codes and all it listed. A change on its way goes on, and a toast
    /// says how it ended.
    fn close(&mut self) {
        let job = self.job.take();
        *self = Self {
            session: std::mem::take(&mut self.session),
            job: job.map(|job| Job {
                attended: false,
                ..job
            }),
            ..Self::default()
        };
    }

    /// Another server: nothing of the last one's stays, nor the answer to come from it.
    pub(crate) fn forget_server(&mut self) {
        *self = Self::default();
    }

    /// Forgets the codes of the links that ended.
    fn forget_ended(&mut self, now: DateTime<Utc>) {
        let listing = self.listing.as_ref();
        let usable = |id: &str| listing.is_some_and(|listing| listing.has(id, now));
        self.codes.retain(|id, _| usable(id));
    }

    /// The server is about to send the lists whole, from what it knows by then.
    fn renew(&mut self) {
        if let Some(listing) = &mut self.listing {
            listing.renew();
        }
    }
}

impl App {
    /// Every frame: follows who has access while the page shows it, and takes the answers.
    pub(crate) fn watch_access(&mut self) {
        let open = self.screen == Screen::Main && self.settings_page == Some(CONNECTIONS_PAGE);
        if !open && self.access.open {
            if self.access.following {
                self.send(Action::StopStream(STREAM.into()));
            }
            self.access.close();
        }
        self.access.open = open;
        self.take_access_answer();
        if !open {
            return;
        }
        let wanted = self.access.may(ACCESS_READ) && self.access.failure.is_none();
        if self.access.following && !wanted {
            self.access.following = false;
            self.access.listing = None;
            self.send(Action::StopStream(STREAM.into()));
        }
        self.access.forget_ended(self.now);
        // Once open, a connection that comes back opens it again by itself.
        if !self.connected() {
            self.access.renew();
        } else if !self.access.following && wanted {
            self.access.following = true;
            self.access.renew();
            self.send(Action::Stream {
                key: STREAM.into(),
                method: "subscribeAuthAccess",
                payload: json!({}),
            });
        }
    }

    /// The stream's events, and its end.
    pub(crate) fn access_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if key != STREAM {
            return false;
        }
        // One that was on its way as the page closed.
        if !self.access.following {
            return true;
        }
        match result {
            Ok(event) => {
                self.access.listing.get_or_insert_default().apply(event);
                self.access.forget_ended(self.now);
            }
            Err(error) => {
                self.access.following = false;
                self.access.failure = Some(error.clone());
            }
        }
        true
    }

    /// Makes `call`, away from the interface's thread. One at a time: what cannot be done now is
    /// said, never dropped.
    fn change_access(&mut self, call: Call) {
        let busy = self.access.job.is_some();
        let busy = busy.then_some("Another change is on its way.");
        if let Some(why) = self.access.stopped(self.connected()).or(busy) {
            self.access_failed(&call, true, Failure::Refused(why.into()));
            return;
        }
        let (sender, answer) = sync_channel(1);
        let (server, token) = (self.connect.server.clone(), self.connect.token.clone());
        let repaint = self.egui_ctx.as_ref().map(crate::repaint);
        let asked = call.clone();
        let started = std::thread::Builder::new()
            .name("t3-access".into())
            .spawn(move || {
                // The page may no longer wait for it.
                let _ = sender.send(access::send(&server, &token, &asked));
                if let Some(repaint) = repaint {
                    repaint.now();
                }
            });
        // A thread that did not start dropped the sender: the answer is that it was interrupted.
        drop(started);
        self.access.job = Some(Job {
            call,
            answer,
            attended: true,
        });
    }

    fn take_access_answer(&mut self) {
        let Some(job) = &self.access.job else {
            return;
        };
        let answer = match job.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(Failure::Unsaid("The request was interrupted.".into()))
            }
        };
        let Some(Job { call, attended, .. }) = self.access.job.take() else {
            return;
        };
        match answer {
            Ok(Answer::Created(created)) => {
                if attended {
                    self.access.dialog = None;
                }
                self.access_created(created);
            }
            Ok(Answer::Revoked) => {}
            Ok(Answer::Gone) => {
                let (title, about) = match call {
                    Call::RevokeLink { .. } => (
                        "Link already used or gone",
                        "A device may have paired with it: the list of authorized clients shows it.",
                    ),
                    _ => ("Client already gone", "It had no access any more."),
                };
                self.toasts
                    .add(Toast::new(Kind::Info, title).description(about));
            }
            Ok(Answer::RevokedOthers(count)) => {
                let title = match count {
                    1 => "Revoked 1 other client".into(),
                    _ => {
                        let count = usize::try_from(count).unwrap_or(usize::MAX);
                        format!("Revoked {}", counted(count, "client"))
                    }
                };
                self.toasts
                    .add(Toast::new(Kind::Success, title).description(
                        "Other paired clients will need a new pairing link before reconnecting.",
                    ));
            }
            Err(failure) => self.access_failed(&call, attended, failure),
        }
    }

    /// Lists a new link with its code, or says that the page closed too soon to show it.
    fn access_created(&mut self, created: Created) {
        if !self.access.open {
            let about = "The page closed before its code could be shown. Create another link to \
                         share one.";
            self.toasts
                .add(Toast::new(Kind::Info, "Pairing link created").description(about));
            return;
        }
        let code = Code {
            text: created.code,
            shown: false,
            copied: None,
            scan: None,
        };
        self.access.codes.insert(created.link.id.clone(), code);
        self.access
            .listing
            .get_or_insert_default()
            .add(created.link);
    }

    /// Says why `call` was not made, or that it may have been. The dialog it came from says so
    /// itself while it is `attended`, with all that was chosen there.
    fn access_failed(&mut self, call: &Call, attended: bool, failure: Failure) {
        let (refused, unsaid) = match call {
            Call::CreateLink { .. } => (
                "Could not create pairing URL",
                "The pairing link may have been created",
            ),
            Call::RevokeLink { .. } => (
                "Could not revoke pairing link",
                "The pairing link may have been revoked",
            ),
            Call::RevokeClient { .. } => (
                "Could not revoke client access",
                "The client may have been revoked",
            ),
            Call::RevokeOthers => (
                "Could not revoke other clients",
                "The other clients may have been revoked",
            ),
        };
        let (kind, title, why) = match failure {
            Failure::Refused(why) => (Kind::Error, refused, why),
            Failure::Unsaid(why) => (Kind::Warning, unsaid, why),
        };
        match (call, &mut self.access.dialog) {
            (Call::CreateLink { .. }, Some(Dialog::Create(create))) if attended => {
                create.failure = Some(match kind {
                    Kind::Warning => format!("{title}. {why}"),
                    _ => why,
                });
            }
            _ => {
                self.toasts.add(Toast::new(kind, title).description(why));
            }
        }
    }
}
