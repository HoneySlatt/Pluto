//! What the application sends to a tracker for the reader, and what it does with the answers: the
//! writes of `pluto_core::issues::writes`, and the words that are not sent yet. A new issue is in
//! `filing`.
//!
//! What came of a write is said on its page, which keeps it, and besides in a toast when it is done
//! or when its page does not show.

use std::time::Instant;

use eframe::egui;
use pluto_core::issues::Reference;
use pluto_core::issues::cache::Read;
use pluto_core::issues::list::Scope;
use pluto_core::issues::writes::{Answered, Ending, Settled, Write};
use serde_json::Value;

use super::opened::Opened;
use super::{IssuesState, words};
use crate::app::{App, save_ui_state};
use crate::ui::forge::{Drafts, Words};
use crate::ui::toasts::{Kind, Toast};

/// What starts the names of the pages that words are kept for, before the place of each.
const WORDS_OF: &str = "issue ";
/// The place of a new issue, which has none yet.
const NEW: &str = "new";
pub(super) const OFFLINE: &str = "Not connected. Try again once the server is back.";

impl IssuesState {
    /// The words that are not sent, to be saved.
    pub(crate) fn unsent(&self) -> Value {
        self.drafts.to_json()
    }

    /// Some words were typed since they were last saved.
    pub(crate) fn unsaved(&self) -> bool {
        self.drafts.unsaved(Instant::now()).is_some()
    }
}

impl App {
    /// What the words left on an issue are kept by, on this server.
    pub(super) fn words_of_issue(&self, reference: &Reference) -> String {
        // The one of a git host is known by that host's name; another tracker may give none.
        let host = reference.host.as_deref().unwrap_or(&reference.tracker);
        let place = format!("{host}/{}#{}", reference.scope, reference.key).to_lowercase();
        self.draft_scope(&format!("{WORDS_OF}{place}"))
    }

    /// The same for the new issue: this server has one draft of it.
    pub(super) fn words_of_new_issue(&self) -> String {
        self.draft_scope(&format!("{WORDS_OF}{NEW}"))
    }

    /// Puts back the words of a page, and tells whose went to make room for them.
    pub(super) fn keep_issue_words(&mut self, page: &str, words: Words) {
        let Some(gone) = self.issues.drafts.put(page, words, Instant::now()) else {
            return;
        };
        let place = match gone.split_once(WORDS_OF) {
            Some((_, NEW)) => "a new issue",
            Some((_, place)) => place,
            None => &gone,
        };
        self.toasts.add(Drafts::gone(place));
    }

    /// Saves the words that were typed, once the typing pauses.
    pub(super) fn save_issue_words(&mut self, ctx: &egui::Context, now: Instant) {
        if self.issues.drafts.due(ctx, now) {
            save_ui_state(self);
        }
    }

    /// Sends a write once, when what is known of the issue still allows it.
    pub(super) fn write_to_issue(&mut self, reference: &Reference, write: Write) {
        let connected = self.connected();
        let allowed = self.prs.may_write();
        let IssuesState { cache, writes, .. } = &mut self.issues;
        let known = cache.candidates_of(&Scope::of(reference));
        let known = known.and_then(Read::value).map(|known| &**known);
        let detail = cache.known(reference);
        let detail = detail.and_then(|known| known.detail.value());
        let request = match detail.filter(|_| allowed) {
            _ if !connected => Err(OFFLINE.to_owned()),
            Some(detail) => writes.start(detail, known, write),
            None => Err("It has changed since: this can no longer be done.".to_owned()),
        };
        match request {
            Ok(request) => {
                let page = self.words_of_issue(reference);
                self.issues.sending.push((reference.clone(), page));
                self.ask_of_issues(Some(request));
            }
            Err(why) => self.not_sent(&why),
        }
    }

    /// Sends the labels and the people that were picked, be the page of their issue closed since.
    pub(super) fn send_picks(&mut self) {
        let picked = self.issues.views.iter();
        let picked = picked.filter(|(_, view)| !view.picks.is_empty());
        let picked: Vec<Reference> = picked.map(|(of, _)| of.clone()).collect();
        for reference in &picked {
            self.read_after_issue_writes(reference);
            self.send_pick(reference);
        }
    }

    /// Sends the first of those picked on an issue. It goes with all that the issue has: its
    /// tracker is asked for that once more first, so that nothing of somebody else's is undone.
    fn send_pick(&mut self, reference: &Reference) {
        let now = Instant::now();
        let IssuesState {
            cache,
            writes,
            views,
            ..
        } = &mut self.issues;
        // Its page closed long ago, perhaps.
        cache.open(reference, None, now);
        let view = views.iter_mut().find(|(of, _)| of == reference);
        let Some(((_, view), known)) = view.zip(cache.known(reference)) else {
            return;
        };
        // What came of the last write is read by the reader before, when it was not done: the next
        // one takes its place.
        let going = writes.waits(reference) && writes.unread(reference).is_none();
        if going || writes.told(reference).is_some() {
            view.asked = None;
            return;
        }
        match view.asked {
            Some(since) if known.is_fresh(since) => {
                view.asked = None;
                let (_, write) = view.picks.remove(0);
                self.write_to_issue(reference, write);
            }
            Some(_) if known.detail.waiting() => {}
            Some(_) if known.is_unreadable() => {
                // Its page says so, and offers to try again. Once closed, it would send them when
                // the reader has forgotten them.
                let shown = self.issue_in_view();
                if shown.is_none_or(|(opened, _)| opened.reference != *reference) {
                    self.give_up_picks(reference);
                }
            }
            _ => {
                let request = cache.refresh_issue(reference, now);
                // One on its way left before: another is asked once it is answered.
                view.asked = request.is_some().then_some(now);
                self.ask_of_issues(request);
            }
        }
    }

    fn give_up_picks(&mut self, reference: &Reference) {
        let mut views = self.issues.views.iter_mut();
        let Some((_, view)) = views.find(|(of, _)| of == reference) else {
            return;
        };
        view.asked = None;
        let picks: Vec<&str> = view.picks.drain(..).map(|(of, _)| of.word()).collect();
        let place = self.issue_place(reference);
        self.not_sent(&format!(
            "{place} could not be read again: the {} you picked are given up.",
            picks.join(" and ")
        ));
    }

    /// An issue as a toast names it: `ada/engine #12`.
    fn issue_place(&self, reference: &Reference) -> String {
        let label = self.issue_label(&Opened {
            reference: reference.clone(),
            url: String::new(),
        });
        format!("{} {label}", reference.scope)
    }

    pub(super) fn not_sent(&mut self, why: &str) {
        let toast = Toast::new(Kind::Warning, "Nothing was sent");
        self.toasts.add(toast.description(why));
    }

    /// The answer to a write; `false` when it is not one.
    pub(super) fn issue_write_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        match self.issues.writes.answer(key, result, Instant::now()) {
            None => return false,
            Some(Answered::Settled(settled)) => self.issue_write_settled(&settled, true),
            Some(Answered::Filed(filed)) => self.issue_filed(*filed, true),
            Some(Answered::Nobody) => {}
        }
        true
    }

    /// A write is over, however it ended. `stays` is whether its page is still there to say it.
    pub(super) fn issue_write_settled(&mut self, settled: &Settled, stays: bool) {
        let reference = &settled.reference;
        let done = settled.ending == Ending::Done;
        let mut sending = self.issues.sending.iter();
        let place = sending.position(|(of, _)| of.same_place(reference));
        let page = place.map(|place| self.issues.sending.swap_remove(place).1);
        if let Some(page) = page.filter(|_| done) {
            let mut left = self.issues.drafts.take(&page);
            words::sent(&mut left, &settled.write);
            self.keep_issue_words(&page, left);
        }
        // Refused, it may be that something changed on the tracker meanwhile.
        let refused = matches!(settled.ending, Ending::Refused(_));
        let listed = settled.write.is_listed() && !refused;
        let doubt = settled.ending.is_unknown();
        let now = Instant::now();
        if done && let Write::Comment(body) = &settled.write {
            self.issues.cache.posted(reference, body, self.now);
        }
        self.issues.cache.written(reference, doubt, listed, now);

        let shown = self.issue_in_view();
        let shown =
            stays && shown.is_some_and(|(opened, _)| opened.reference.same_place(reference));
        if shown && (!done || settled.write.shows_by_itself()) {
            return;
        }
        let place = self.issue_place(reference);
        self.tell_of_issue(&settled.ending, settled.told(), &place);
    }

    /// Tells what came of a write in a toast.
    pub(super) fn tell_of_issue(
        &mut self,
        ending: &Ending,
        (title, why): (String, Option<String>),
        place: &str,
    ) {
        let kind = match ending {
            Ending::Done => Kind::Success,
            Ending::Refused(_) => Kind::Error,
            Ending::Unknown(_) => Kind::Warning,
        };
        let about = match why {
            Some(why) => format!("{place}. {why}"),
            None => format!("{place}."),
        };
        self.toasts.add(Toast::new(kind, title).description(about));
    }

    /// The next write may leave once what the last one did was read.
    pub(super) fn read_after_issue_writes(&mut self, reference: &Reference) {
        let IssuesState { cache, writes, .. } = &mut self.issues;
        if let Some(unread) = writes.unread(reference)
            && let Some(known) = cache.known(reference)
            && known.has_read(&unread)
        {
            writes.read(reference);
        }
    }
}
