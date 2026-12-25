//! What the application sends to a forge for the reader, and what it does with the answers: the
//! writes of `pluto_core::pull_requests::writes`, what is read again after each, and the words that
//! are not sent yet.
//!
//! What came of a write is said on its page, which keeps it, and besides in a toast when it is done
//! or when its page does not show.

use std::time::{Duration, Instant};

use eframe::egui::{self, Ui};
use pluto_core::access::Grants;
use pluto_core::forge::Terms;
use pluto_core::pull_requests::Reference;
use pluto_core::pull_requests::rights::{Method, pins_commits};
use pluto_core::pull_requests::writes::{Answered, Ending, Settled, Write, changed_by};
use serde_json::Value;

use super::PullRequestsState;
use super::asking::{Asking, Question};
use super::view::Pick;
use super::{actions, words};
use crate::app::{App, save_ui_state};
use crate::ui::forge::{Drafts, Words};
use crate::ui::toasts::{Kind, Toast};

/// The permission that every write asks for (`rpcAuthorization.ts`).
const SCOPE: &str = "source-control:write";
/// What starts the names of the pages that words are kept for, before the place of each.
const WORDS_OF: &str = "pull-request ";

impl PullRequestsState {
    /// From what the last run saved.
    pub(crate) fn read(saved: &Value) -> Self {
        Self {
            drafts: Drafts::read(&saved["pullRequestWords"]),
            method: saved["pullRequestMergeMethod"].as_str().map(Method::of),
            ..Self::default()
        }
    }

    /// The words that are not sent, to be saved.
    pub(crate) fn unsent(&self) -> Value {
        self.drafts.to_json()
    }

    /// How the last merge was made, to be saved.
    pub(crate) fn merge_method(&self) -> Option<&str> {
        self.method.as_ref().map(Method::word)
    }

    /// Some words were typed since they were last saved.
    pub(crate) fn unsaved(&self) -> bool {
        self.drafts.unsaved(Instant::now()).is_some()
    }

    /// What this connection may do. One that could not be asked may still write: the server refuses
    /// what it does not allow.
    pub(crate) fn set_session(&mut self, answer: &Result<Value, String>) {
        self.grants = answer.as_ref().ok().map(Grants::of);
    }

    pub(super) fn may_write(&self) -> bool {
        let grants = self.grants.as_ref();
        grants.is_none_or(|grants| grants.allow(SCOPE))
    }
}

impl App {
    /// What the words left on a pull request are kept by, on this server.
    pub(super) fn words_of(&self, reference: &Reference) -> String {
        let host = reference.host.as_deref().unwrap_or_default();
        let repository = reference.repository.to_lowercase();
        let number = reference.number;
        self.draft_scope(&format!("{WORDS_OF}{host}/{repository}#{number}"))
    }

    /// Puts back the words of a page (`words_of`), and tells whose went to make room for them.
    pub(super) fn keep_words(&mut self, page: &str, words: Words) {
        let Some(gone) = self.prs.drafts.put(page, words, Instant::now()) else {
            return;
        };
        let place = gone.split_once(WORDS_OF).map_or(&*gone, |(_, place)| place);
        let why = format!(
            "Pluto keeps those of {} pages. These were left on {place}.",
            Drafts::PAGES
        );
        let toast = Toast::new(
            Kind::Warning,
            "The oldest words that were not sent are gone",
        );
        self.toasts.add(toast.description(why));
    }

    /// The method that the project's settings ask for.
    pub(super) fn wished_method(&self, project: &str) -> Option<Method> {
        let settings = &self.state.config["settings"];
        let own = &settings["projectSettingsOverrides"][project]["pullRequestMergeMethod"];
        let word = own.as_str().or(settings["pullRequestMergeMethod"].as_str());
        word.map(Method::of)
    }

    /// Puts a question about the pull request that shows.
    pub(super) fn ask_first(&mut self, ui: &Ui, reference: &Reference, question: Question) {
        let now = Instant::now();
        if question.is_for_what_was_read() {
            // The page may be a minute old, and no forge tells when a branch or its target moves.
            // The button does not wait for it: what is read meanwhile can only hold it back.
            let request = self.prs.cache.refresh(reference, now);
            self.ask_of_pull_requests(request);
        }
        self.prs.asking = Some(Asking {
            reference: reference.clone(),
            question,
            since: now,
            back: ui.memory(|memory| memory.focused()),
        });
    }

    pub(super) fn ask_to_merge(&mut self, ui: &Ui, reference: &Reference, sha: String, auto: bool) {
        let known = self.prs.cache.known(reference);
        let Some(detail) = known.and_then(|known| known.detail.value()).cloned() else {
            return;
        };
        let stack = known.and_then(|known| known.stack.value()).cloned();
        let own = self.wished_method(&reference.project);
        let wished = [own.as_ref(), self.prs.method.as_ref()];
        if let Some(method) = actions::method(&detail, wished) {
            let base = detail.base.clone();
            let question = Question::Merge {
                sha,
                base,
                method,
                auto,
                stack,
            };
            self.ask_first(ui, reference, question);
        }
    }

    pub(super) fn ask_to_restack(&mut self, ui: &Ui, reference: &Reference) {
        let known = self.prs.cache.known(reference);
        if let Some(Some(stack)) = known.and_then(|known| known.stack.value()) {
            let stack = stack.clone();
            self.ask_first(ui, reference, Question::Restack { stack });
        }
    }

    pub(super) fn ask_to_rebase(&mut self, ui: &Ui, reference: &Reference) {
        let known = self.prs.cache.known(reference);
        if let Some(detail) = known.and_then(|known| known.detail.value()) {
            let (sha, base) = (detail.sha.clone(), detail.base.clone());
            self.ask_first(ui, reference, Question::Rebase { sha, base });
        }
    }

    /// Sends a write once, when what is known of the pull request and of the server still allows it.
    pub(super) fn write_to_forge(&mut self, reference: &Reference, write: Write) {
        let known = self.prs.cache.known(reference);
        let detail = known.and_then(|known| known.detail.value());
        let may = detail.is_some_and(|detail| detail.may(&write))
            && self.prs.may_write()
            && (!write.is_tied() || pins_commits(&self.state.config));
        let request = match may && self.connected() {
            true => self.prs.writes.start(reference, write),
            false => None,
        };
        match request {
            Some(request) => {
                let page = self.words_of(reference);
                self.prs.sending.push((reference.clone(), page));
                self.ask_of_pull_requests(Some(request));
            }
            None => {
                let toast = Toast::new(Kind::Warning, "Nothing was sent");
                let why = match self.connected() {
                    false => "Not connected. Try again once the server is back.",
                    true if !may => "It has changed since: this can no longer be done.",
                    true => "Another change is on its way. Try again once it is done.",
                };
                self.toasts.add(toast.description(why));
            }
        }
    }

    /// Sends which files were read, once the presses pause, or at once when their page is closed.
    pub(super) fn send_marks(
        &mut self,
        ctx: &egui::Context,
        shown: Option<&Reference>,
        now: Instant,
    ) {
        for (reference, left) in self.prs.cache.pressed(shown, now) {
            if !left.is_zero() {
                ctx.request_repaint_after(left);
                continue;
            }
            let marks = self.prs.cache.marks_to_send(&reference);
            // Another write on its way holds them back until its answer, which comes with a frame.
            if let Some(request) = self.prs.writes.start(&reference, Write::Viewed(marks)) {
                self.prs.cache.marks_sent(&reference);
                self.ask_of_pull_requests(Some(request));
            }
        }
    }

    /// What can be picked, asked of the forge.
    pub(super) fn look_for(&mut self, reference: &Reference, pick: Pick, query: &str) {
        let now = Instant::now();
        let cache = &mut self.prs.cache;
        let request = match pick {
            Pick::Reviewers => cache.ask_people(reference, query, now),
            Pick::Labels => cache.ask_labels(reference, now),
        };
        self.ask_of_pull_requests(request);
    }

    /// The answer to a write; `false` when it is not one.
    pub(super) fn write_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        match self.prs.writes.answer(key, result, Instant::now()) {
            None => return false,
            Some(Answered::Next(request)) => self.ask_of_pull_requests(Some(request)),
            Some(Answered::Settled(settled)) => self.write_settled(&settled, true),
            Some(Answered::Nobody) => {}
        }
        true
    }

    /// A write is over, however it ended. `stays` is whether its page is still there to say it.
    pub(super) fn write_settled(&mut self, settled: &Settled, stays: bool) {
        let now = Instant::now();
        let reference = &settled.reference;
        let done = settled.ending == Ending::Done;
        if matches!(settled.write, Write::Viewed(_)) {
            // The boxes tell what was taken. What was not is told wherever the reader is by now.
            self.prs.cache.marks_settled(reference, done, now);
            if !done {
                self.tell_of(settled);
            }
            return;
        }
        let mut sending = self.prs.sending.iter();
        let place = sending.position(|(of, _)| of.same_place(reference));
        let page = place.map(|place| self.prs.sending.swap_remove(place).1);
        if let Some(page) = page.filter(|_| settled.words_sent()) {
            let mut left = self.prs.drafts.take(&page);
            words::sent(&mut left, &settled.write);
            self.keep_words(&page, left);
        }
        let changed = changed_by(reference, &settled.write);
        if done && settled.write.needs_the_host() {
            // The reader asked for the commits that come: they are no news to them.
            for (of, view) in &mut self.prs.views {
                if changed.iter().any(|changed| of.same_place(changed)) {
                    view.loading = Some(now);
                }
            }
        }
        // Refused, it may be that something changed on the forge meanwhile.
        for changed in &changed {
            self.prs.cache.written(changed);
        }

        let shown = self.pull_request_in_view();
        let shown =
            stays && shown.is_some_and(|(opened, _)| opened.reference.same_place(reference));
        if shown && (!done || settled.write.shows_by_itself()) {
            return;
        }
        self.tell_of(settled);
    }

    /// Tells what came of a write in a toast.
    fn tell_of(&mut self, settled: &Settled) {
        let reference = &settled.reference;
        let known = self.prs.cache.known(reference);
        let detail = known.and_then(|known| known.detail.value());
        let terms = detail.map_or(Terms::of("github"), |detail| detail.terms());
        let (title, why) = settled.told(terms);
        let kind = match settled.ending {
            Ending::Done => Kind::Success,
            Ending::Refused(_) => Kind::Error,
            Ending::Partly(_) | Ending::Unknown(_) => Kind::Warning,
        };
        let place = format!("{} #{}.", reference.repository, reference.number);
        let about = match why {
            Some(why) => format!("{place} {why}"),
            None => place,
        };
        self.toasts.add(Toast::new(kind, title).description(about));
    }

    /// Reads again what the last write changed, before the next one may leave, and the commits that
    /// the reader asked for.
    pub(super) fn read_after_writes(&mut self, reference: &Reference, now: Instant) {
        let unread = self.prs.writes.unread(reference);
        let view = self.prs.views.iter().find(|(of, _)| of == reference);
        let loading = view.and_then(|(_, view)| view.loading);
        let Some(known) = self.prs.cache.known(reference) else {
            return;
        };
        if unread.is_some_and(|unread| known.has_read(&unread)) {
            self.prs.writes.read(reference);
            return;
        }
        let doubt = unread.filter(|unread| unread.doubt);
        let since = doubt.map(|unread| unread.since).max(loading);
        if since.is_some_and(|since| known.to_renew(since)) {
            let request = self.prs.cache.refresh(reference, now);
            self.ask_of_pull_requests(request);
        }
    }

    /// Saves the words that were typed, once the typing pauses.
    pub(super) fn save_words(&mut self, ctx: &egui::Context, now: Instant) {
        match self.prs.drafts.unsaved(now) {
            None => {}
            Some(Duration::ZERO) => {
                self.prs.drafts.saved();
                save_ui_state(self);
            }
            Some(left) => ctx.request_repaint_after(left),
        }
    }
}
