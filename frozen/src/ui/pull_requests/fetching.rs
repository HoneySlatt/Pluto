//! The pages of a diff on their way. The server gives them over HTTP, each to a thread of its own,
//! which reads it too: the interface's thread takes what is ready.

use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Instant;

use pluto_core::http::{self, Cancel};
use pluto_core::pull_requests::changes::{self, Of, Order, Page};
use pluto_core::pull_requests::{Failure, Reference};

use super::code::Need;
use super::view::Tab;
use crate::app::App;
use crate::diff::Effort;

/// An order that was sent.
pub(super) struct Fetch {
    serial: u64,
    answer: Receiver<Result<Page, Failure>>,
    cancel: Cancel,
}

/// The page in an answer, unless its reader goes before it is read.
pub(super) fn read_answer(
    (status, body): (u16, &[u8]),
    order: &Order,
    cancel: &Cancel,
) -> Result<Page, Failure> {
    let given_up = || cancel.cancelled();
    Page::read_within(status, body, order.room, &mut Effort::until(&given_up))
}

/// Sends an order and reads its answer. What it says of a failure names neither the credential nor
/// what the server was asked.
fn fetch(server: &str, token: &str, order: &Order, cancel: &Cancel) -> Result<Page, Failure> {
    let mut url = crate::protocol::http_origin(server).map_err(Failure::Other)?;
    url.set_path(changes::PATH);
    let payload = order.payload.to_string();
    let upload = Some(("application/json", payload.as_bytes()));
    let (status, body) =
        http::call(&url, token, upload, changes::PATIENCE, cancel).map_err(Failure::Other)?;
    read_answer((status, &body), order, cancel)
}

impl App {
    /// What the Code tab shows of a pull request, and the commit that its reader has read.
    fn changes_in_view(&self, reference: &Reference) -> Option<(Of, Option<String>)> {
        let mut views = self.prs.views.iter();
        let (_, view) = views.find(|(of, _)| of == reference)?;
        let known = self.prs.cache.known(reference)?;
        let detail = known.detail.value()?;
        if view.tab != Tab::Code || !detail.rights.diff {
            return None;
        }
        let of = Of {
            reference: reference.clone(),
            commit: view.code.commit.clone(),
        };
        Some((of, view.seen.clone()))
    }

    /// Whether the files that a pull request changes show, with which of them were read.
    pub(super) fn shows_marks(&self, reference: &Reference) -> bool {
        let detail = self.prs.cache.known(reference);
        let detail = detail.and_then(|known| known.detail.value());
        detail.is_some_and(|detail| detail.rights.viewed.is_some())
            && self.changes_in_view(reference).is_some()
    }

    /// Asks for the changes that the pull request in view shows.
    pub(super) fn read_changes(&mut self, reference: Option<&Reference>, now: Instant) {
        let shown = reference.and_then(|reference| self.changes_in_view(reference));
        let Some((of, head)) = shown else {
            self.prs.showing = None;
            return;
        };
        let came = self.prs.showing.as_ref() != Some(&of);
        let again = std::mem::take(&mut self.prs.read_again);
        let order = self
            .prs
            .changes
            .look(&of, head.as_deref(), (came, again), now);
        self.prs.showing = Some(of);
        self.fetch_changes(order);
    }

    /// Asks for what the reader wants of the changes in view. Whether anything comes of it: a page
    /// that wants more of them at each frame would otherwise be drawn without end.
    pub(super) fn need_changes(&mut self, need: &Need) -> bool {
        let Some(of) = self.prs.showing.clone().filter(|_| self.connected()) else {
            return false;
        };
        let order = match need {
            Need::Again => {
                // The next look at what shows asks for them.
                self.prs.read_again = true;
                return true;
            }
            Need::More => self.prs.changes.more(&of),
            Need::Alone(path) => self.prs.changes.alone(&of, path),
        };
        let queued = matches!(need, Need::Alone(_));
        let comes = order.is_some() || queued;
        self.fetch_changes(order);
        comes
    }

    fn fetch_changes(&mut self, order: Option<Order>) {
        let Some(order) = order else {
            return;
        };
        let serial = order.serial;
        let (sender, answer) = sync_channel(1);
        let (server, token) = (self.connect.server.clone(), self.connect.token.clone());
        let repaint = self.egui_ctx.as_ref().map(crate::repaint);
        let cancel = Cancel::default();
        let given_up = cancel.clone();
        let started = std::thread::Builder::new()
            .name("pull-request-diff".into())
            .spawn(move || {
                // Whoever asked may have gone since.
                let _ = sender.send(fetch(&server, &token, &order, &given_up));
                if let Some(repaint) = repaint {
                    repaint.now();
                }
            });
        // A thread that did not start dropped the sender, which is read as an interruption.
        drop(started);
        self.prs.fetches.push(Fetch {
            serial,
            answer,
            cancel,
        });
    }

    /// Takes the pages that came, for whichever changes they are of, gives up those that nobody
    /// waits for any more, and asks for the files whose turn has come.
    pub(super) fn take_changes(&mut self, now: Instant) {
        let changes = &mut self.prs.changes;
        self.prs.fetches.retain(|fetch| {
            if !changes.awaits(fetch.serial) {
                fetch.cancel.cancel();
                return false;
            }
            let answer = match fetch.answer.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => {
                    Err(Failure::Other("The request was interrupted.".to_owned()))
                }
            };
            changes.answer(fetch.serial, answer, now);
            false
        });
        while self.connected()
            && let Some(order) = self.prs.changes.next_alone()
        {
            self.fetch_changes(Some(order));
        }
    }

    /// Another server: what the last one was asked is given up.
    pub(super) fn forget_changes(&mut self) {
        for fetch in self.prs.fetches.drain(..) {
            fetch.cancel.cancel();
        }
        self.prs.changes.forget();
        self.prs.showing = None;
        self.prs.read_again = false;
    }
}
