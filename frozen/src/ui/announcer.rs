//! What a screen reader is told while the keyboard stays where it is (`ThreadActivityAnnouncer.tsx`,
//! `BackgroundThreadAnnouncer.tsx`, `lib/announce.ts`): a turn that starts, waits on the user or
//! ends, and the toasts, which are nowhere on the keyboard's way. An alert over a conversation
//! speaks for itself (`thread_error`).
//!
//! Each text is a live region of its own, in accesskit's tree and nowhere on screen: a new one is
//! read as it comes, twice the same is read twice, and none replaces another before it is read.
//! T3's messages and steps, read in one of its settings, are not ported.

mod turns;

use std::sync::Arc;

use eframe::egui::accesskit::{Live, Role};
use eframe::egui::{Context, Id};

use crate::app::{App, Screen};
use crate::model::Thread;
use crate::ui::toasts::Toast;
use turns::Told;

/// How long a text stays (`CLEAR_SPOKEN_AFTER_MS`), in seconds: the time to be read out, and no
/// more, since a screen reader also finds it when it goes over the window.
const STAYS: f64 = 7.0;

/// Nobody listens to a longer one to its end (`MESSAGE_MAX_LENGTH`).
const LONGEST: usize = 2000;

#[derive(Default)]
pub(crate) struct Announcer {
    turns: turns::Turns,
    /// What was told in this frame, and the ends of before whose toast is still to come.
    told: Vec<Told>,
    said: Vec<Said>,
    count: u64,
}

struct Said {
    id: Id,
    at: f64,
    text: String,
}

impl Announcer {
    /// What was known of a server's threads, for another server's.
    pub(crate) fn forget_server(&mut self) {
        self.turns = Default::default();
    }

    #[cfg(test)]
    pub(crate) fn knows_nothing(&self) -> bool {
        self.turns.is_empty() && self.said.is_empty()
    }

    /// Says `texts` at once, and keeps what is still being read. A text goes with the first frame
    /// drawn once its time is over: none is asked for that.
    fn say(&mut self, ctx: &Context, texts: &[String]) {
        let now = ctx.input(|input| input.time);
        self.said.retain(|said| now - said.at < STAYS);
        if !texts.is_empty() {
            self.count += 1;
            self.said.push(Said {
                id: Id::new(("announcement", self.count)),
                at: now,
                text: short(in_sentences(texts)),
            });
        }
        for said in &self.said {
            ctx.accesskit_node_builder(said.id, |node| {
                node.set_role(Role::Label);
                node.set_value(said.text.as_str());
                node.set_live(Live::Polite);
            });
        }
    }
}

/// `asOneAnnouncement`: a pause between two texts, unless the first has its own.
pub(crate) fn in_sentences(texts: &[impl AsRef<str>]) -> String {
    let mut all = String::new();
    for text in texts {
        if !all.is_empty() {
            let paused = all.ends_with(['.', '!', '?', ':', '…']);
            all.push_str(if paused { " " } else { ". " });
        }
        all.push_str(text.as_ref().trim());
    }
    all
}

fn short(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(LONGEST) {
        text.truncate(end);
        text.push('…');
    }
    text
}

impl App {
    /// Tells a screen reader what came since the last frame. Nothing is followed, nor kept, while
    /// none listens; one that starts to hears what comes from then on. Called as the frame ends.
    pub(crate) fn announce(&mut self, ctx: &Context) {
        // egui builds the tree only for a screen reader that asked for it.
        if ctx.viewport(|viewport| viewport.this_pass.accesskit_state.is_none()) {
            self.announcer = Default::default();
            self.toasts.unfollow();
            return;
        }
        let told = self.turns_to_say();
        let mut texts: Vec<_> = told.iter().map(Told::text).collect();
        let before = &mut self.announcer.told;
        before.retain(|before| before.shows_later(&self.state.threads));
        before.retain(|before| told.iter().all(|now| now.thread.id != before.thread.id));
        before.extend(told);
        if self.screen == Screen::Main {
            let told = &self.announcer.told;
            let shown = |toast: &Toast| told.iter().any(|told| told.is_shown_by(toast));
            texts.extend(self.toasts.unheard(self.selected.as_deref(), shown));
        }
        self.announcer.say(ctx, &texts);
    }

    fn turns_to_say(&mut self) -> Vec<Told> {
        if !self.connected() {
            self.announcer.turns.connection_lost();
            return Vec::new();
        }
        let mut open = Vec::new();
        for thread in self.threads_in_sight().into_iter().flatten() {
            let detail = self.open_detail(&thread.id);
            open.push((thread, detail));
        }
        let mut texts = self.announcer.turns.of_open_threads(&open);
        if !self.announcer.turns.changed(self.state.threads.stamp()) {
            return texts;
        }
        let others = (self.announcer.turns).of_other_threads(&self.state.threads, &open);
        if others.is_empty() {
            return texts;
        }
        let hidden = self.tag_hidden_threads();
        let now = chrono::Utc::now();
        let heard = |thread: &Arc<Thread>| {
            !hidden.contains(thread.id.as_str()) && !crate::snooze::effective_snoozed(thread, now)
        };
        let on_screen = |thread: &Thread| open.iter().any(|(open, _)| open.id == thread.id);
        let others = others.into_iter();
        texts.extend(others.filter(|told| on_screen(&told.thread) || heard(&told.thread)));
        texts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_said_together_are_apart_and_a_huge_one_is_cut() {
        assert_eq!(in_sentences(&[""; 0]), "");
        assert_eq!(in_sentences(&["Done"]), "Done");
        assert_eq!(
            in_sentences(&["Done: One", "Failed: Really?", "Could not push.\n", "Gone"]),
            "Done: One. Failed: Really? Could not push. Gone"
        );
        assert_eq!(short("é".repeat(LONGEST)), "é".repeat(LONGEST));
        assert_eq!(
            short("é".repeat(LONGEST + 1)),
            format!("{}…", "é".repeat(LONGEST))
        );
    }
}
