//! The messages whose connection was cut before their receipt, or whose receipt is late, and those
//! that stay behind them. The link sends them again by itself, under the ids they were made with
//! (`pluto_core::server_link`). Here is what the client keeps for them meanwhile, what shows above
//! their composer, and how they are taken back.
//!
//! In memory only: the next run finds their words in their composers ([`App::waiting_drafts`]).

use std::sync::Arc;

use super::App;
use crate::protocol::{NO_RECEIPT, Route};
use crate::ui::drafts::ComposerDraft;
use crate::ui::toasts::{Kind, Toast};
use pluto_core::server_link::Sending;

/// Where the answer comes to what is held under `key`: a message, an edit, or the step of one.
fn route_of(key: &str) -> Route {
    let command = ["command:", "edit:", "after:"];
    match command.iter().find_map(|kind| key.strip_prefix(kind)) {
        Some(id) => Route::Command(id.to_owned()),
        None => Route::Rpc(key.to_owned()),
    }
}

impl App {
    /// The same for the message `send_key`, wherever it is in its steps.
    fn route_of_send(&self, send_key: &str) -> Route {
        let mut steps = self.turn_sends.iter();
        let step = steps.find(|(_, send)| send.send_key() == send_key);
        route_of(step.map_or(send_key, |(step, _)| step))
    }

    /// Whether the link keeps the message `send_key` until its receipt.
    pub(crate) fn message_goes_on(&self, send_key: &str) -> bool {
        self.link.sending(&self.route_of_send(send_key)).is_some()
    }

    /// Whether the message `send_key` had to wait, and goes by itself.
    pub(crate) fn message_waits(&self, send_key: &str) -> bool {
        self.link.sending(&self.route_of_send(send_key)) == Some(Sending::Waits)
    }

    /// Whether it keeps what the reply to `key`, a command's id or a request's key, is for.
    pub(crate) fn goes_on(&self, key: &str) -> bool {
        let routes = [Route::Command(key.to_owned()), Route::Rpc(key.to_owned())];
        routes
            .iter()
            .any(|route| self.link.sending(route).is_some())
    }

    /// The messages written in the open composer that wait for the server, oldest first, by their
    /// `TurnSend::send_key`. A new thread's is also that thread's.
    pub(crate) fn waiting_here(&self, draft: bool) -> Vec<String> {
        let mut waiting = self.link.waiting().peekable();
        if waiting.peek().is_none() {
            return Vec::new();
        }
        let composer = self.composer_key(draft);
        let launch = format!("launch:{composer}");
        let here: Vec<(&str, Route)> = self
            .drafts
            .sent()
            .filter(|(key, from)| *from == composer || *key == launch)
            .map(|(key, _)| (key, self.route_of_send(key)))
            .collect();
        let of = |route: &Route| here.iter().find(|(_, own)| own == route);
        let found = waiting.filter_map(of);
        found.map(|(key, _)| (*key).to_owned()).collect()
    }

    /// The composer of each message that waits, and what it gives back if the client stops now.
    pub(crate) fn waiting_drafts(&self) -> Vec<(String, ComposerDraft)> {
        let routes: Vec<&Route> = self.link.waiting().collect();
        let first_of_side_chat = self.side_chats.first_message_key();
        let mut waiting: Vec<_> = self
            .drafts
            .sent()
            .filter(|(key, _)| first_of_side_chat.as_deref() != Some(key))
            .filter_map(|(key, composer)| {
                let route = self.route_of_send(key);
                let at = routes.iter().position(|waits| **waits == route)?;
                Some((at, composer, self.drafts.held(key)?))
            })
            .collect();
        waiting.sort_by_key(|(at, ..)| *at);
        // Sent to several models, a message is written once.
        let mut written: Vec<&Arc<ComposerDraft>> = Vec::new();
        waiting.retain(|(.., held)| {
            let first = !written.iter().any(|other| Arc::ptr_eq(other, held));
            written.push(held);
            first
        });
        let waiting = waiting.into_iter();
        waiting
            .map(|(_, composer, held)| (composer.to_owned(), (**held).clone()))
            .collect()
    }

    /// The message `send_key` goes no more, if the link still kept it. Whether it did.
    pub(crate) fn stop_sending(&mut self, send_key: &str) -> bool {
        let route = self.route_of_send(send_key);
        if !self.link.take_back(&route) {
            return false;
        }
        if let Route::Command(id) | Route::Rpc(id) = &route {
            self.answer_for(id, |_| ());
            // The approval that it was declining can be answered again.
            self.finish_reply(id, Some(NO_RECEIPT));
        }
        self.turn_sends
            .retain(|_, send| send.send_key() != send_key);
        true
    }

    /// Says where a message that goes no more is.
    pub(crate) fn taken_back(&mut self, place: &str) {
        let toast = Toast::new(Kind::Info, format!("Back in {place}"));
        self.toasts.add(toast.description(
            "It may have reached the server already: check the conversation before you send it again.",
        ));
    }

    /// Takes back every message of the open composer that waits: none goes any more, and what they
    /// held is written there again. One sent to several models goes to none of those left, though
    /// some do not wait yet.
    pub(crate) fn take_back_waiting(&mut self, draft: bool) {
        let mut taken = false;
        let mut keys = Vec::new();
        for waiting in self.waiting_here(draft) {
            if !keys.contains(&waiting) {
                keys.extend(self.drafts.sharing(&waiting));
            }
        }
        for key in keys {
            if !self.stop_sending(&key) {
                continue;
            }
            taken = true;
            match key.strip_prefix("launch:") {
                Some(thread) => {
                    self.background_launches.remove(thread);
                    self.worktree_layout.answered(thread);
                    self.unsend(&key, thread);
                }
                None => {
                    self.give_back(&key);
                }
            }
        }
        if taken {
            self.taken_back("the composer");
        }
    }
}
