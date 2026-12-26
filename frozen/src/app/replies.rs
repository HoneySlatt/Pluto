//! The replies the server owes: which composer each request and command on its way came from, so
//! that its reply acts there, whatever thread is open by then, and says where when it is not the
//! one in sight.

use std::collections::HashMap;

use pluto_core::server_link::REQUEST_ENDED;

use super::{App, KEY_REFUSED};
use crate::protocol::{Action, NO_RECEIPT};
use crate::ui::attachments::{FILE_UPLOAD, SENT_FILE};
use crate::ui::toasts::{Action as ToastAction, Kind, Toast};

#[derive(Default)]
pub(super) struct Replies {
    /// The composer (`App::composer_key`), by command id or request key.
    pub(super) asked: HashMap<String, String>,
    /// The composer of the reply being handled: what it sends on is that composer's too.
    answering: Option<String>,
}

/// What failed and why, or only why when the server may have done it all the same, and when that
/// says it all.
pub(crate) fn not_done(failure: &str, error: &str) -> String {
    if [NO_RECEIPT, KEY_REFUSED, REQUEST_ENDED].contains(&error) {
        error.to_owned()
    } else {
        format!("{failure}: {error}")
    }
}

impl App {
    /// Notes whose `action` is, as it leaves: its thread's, or the one it was written in, else the
    /// reply's it follows on, else, for a request, the open composer's. A command names its thread,
    /// or is about none.
    pub(super) fn note_asked(&mut self, action: &Action) {
        let (key, composer) = match action {
            Action::Dispatch(command) => {
                let thread = command["threadId"].as_str();
                let thread = thread.map(|id| self.side_chats.written_from(id).to_owned());
                (
                    command["commandId"].as_str(),
                    thread.or_else(|| self.replies.answering.clone()),
                )
            }
            Action::Request { key, .. } => {
                let answering = self.replies.answering.clone();
                let composer = answering.unwrap_or_else(|| self.composer_key(false));
                (Some(key.as_str()), Some(composer))
            }
            _ => return,
        };
        if let (Some(key), Some(composer)) = (key, composer) {
            self.replies.asked.insert(key.to_owned(), composer);
        }
    }

    /// Whether the server still owes the reply to `key`, a command's id or a request's key.
    pub(crate) fn awaits_reply(&self, key: &str) -> bool {
        self.replies.asked.contains_key(key)
    }

    /// Handles the reply to `key` with `act`, on behalf of the composer that asked.
    pub(super) fn answer_for(&mut self, key: &str, act: impl FnOnce(&mut Self)) {
        let composer = self.replies.asked.remove(key);
        self.on_behalf_of(composer, act);
    }

    /// What `act` sends and refuses is `composer`'s, open or not.
    pub(crate) fn on_behalf_of<R>(
        &mut self,
        composer: Option<String>,
        act: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let before = std::mem::replace(&mut self.replies.answering, composer);
        let done = act(self);
        self.replies.answering = before;
        done
    }

    /// Says that the server refused what the reply's composer asked, and whether that composer
    /// has its message back.
    pub(crate) fn refused(&mut self, message: String, given_back: bool) {
        let composer = self.replies.answering.clone();
        match composer.filter(|composer| !self.in_sight(composer)) {
            Some(composer) => {
                let toast = Toast::new(Kind::Error, message);
                self.toasts
                    .add(self.elsewhere(toast, &composer, given_back));
            }
            None if given_back => self.notify(
                Kind::Error,
                format!("{message} Your text is back in the composer."),
            ),
            None => self.notify(Kind::Error, message),
        }
    }

    /// Whether `composer` is the main view's: what is said needs no name to be understood.
    fn in_sight(&self, composer: &str) -> bool {
        self.composer_key(false) == composer
    }

    /// `toast` about another composer than the main view's: it names its thread, and opens it unless
    /// the panel shows it.
    pub(crate) fn elsewhere(&self, toast: Toast, composer: &str, given_back: bool) -> Toast {
        let thread = self.state.threads.iter().find(|t| t.id == composer);
        // A thread that left the list keeps nothing: what comes back is in a draft.
        let rehoused = self.rehoused(composer).filter(|_| given_back);
        let place = match (thread, rehoused) {
            (Some(thread), _) => format!("“{}”", thread.title),
            (None, Some((_, project))) => match self.state.project(project) {
                Some(project) => {
                    format!("a new draft of “{}”, in the Code sidebar", project.title)
                }
                None => "a new draft, in the Code sidebar".into(),
            },
            (None, None) if composer.starts_with("draft") => {
                "the new thread you were writing".into()
            }
            (None, None) => "another thread".into(),
        };
        let mut toast = toast.description(if given_back {
            format!("Your text is back in {place}.")
        } else {
            format!("In {place}.")
        });
        let hidden = thread.filter(|thread| !self.composer_on_screen(&thread.id));
        toast.action = hidden.map(|thread| {
            let open = ToastAction::OpenThread(thread.id.clone());
            ("Open thread".into(), open)
        });
        toast
    }

    /// `toast` about `composer`, which says something of its own: it names its thread too, and opens
    /// it, unless that is the main view's.
    pub(crate) fn placed(&self, toast: Toast, composer: &str) -> Toast {
        if self.in_sight(composer) {
            return toast;
        }
        let said = toast.description.clone().unwrap_or_default();
        let toast = self.elsewhere(toast, composer, false);
        let place = toast.description.clone().unwrap_or_default();
        toast.description(format!("{said} {place}"))
    }

    /// The connection dropped, and the replies to come with it: what may not have arrived goes
    /// back where it was written, and says so. What the link sends again goes on waiting for its
    /// reply (`waiting.rs`).
    pub(super) fn replies_lost(&mut self) {
        let asked = std::mem::take(&mut self.replies).asked;
        let (goes_on, asked) = asked.into_iter().partition(|(key, _)| self.goes_on(key));
        self.replies.asked = goes_on;
        let asked: HashMap<String, String> = asked;
        for key in asked.keys() {
            let file = key.strip_prefix(FILE_UPLOAD);
            let Some(file) = file.or_else(|| key.strip_prefix(SENT_FILE)) else {
                continue;
            };
            self.upload_lost(file);
        }
        self.queue.forget_resumes();
        for thread in self.rewinds_lost() {
            self.dropped(
                &thread,
                "The connection dropped while rewinding: your prompt is back in the composer. The thread may still be rewinding: check it before sending anything.",
                "The connection dropped. The thread may still be rewinding: check it before sending anything.",
            );
        }
        for composer in self.give_back_lost() {
            self.dropped(
                &composer,
                "The connection dropped while sending: your message is back in the composer. Check the thread before sending it again.",
                "The connection dropped while sending: check the thread before sending your message again.",
            );
        }
    }

    /// Tells what the connection took with it: `here` for the composer in sight, else
    /// `there`, about a thread the notice names.
    fn dropped(&mut self, composer: &str, here: &str, there: &str) {
        if self.in_sight(composer) {
            self.toasts.notice(Kind::Warning, here.into());
        } else {
            let toast = Toast::new(Kind::Warning, there);
            self.toasts.add(self.elsewhere(toast, composer, true));
        }
    }

    /// Another server: nothing the last one owes will come.
    pub(super) fn forget_replies(&mut self) {
        self.replies = Replies::default();
        self.queue.forget_resumes();
        self.forget_rewinds();
        self.forget_rehoused();
    }
}
