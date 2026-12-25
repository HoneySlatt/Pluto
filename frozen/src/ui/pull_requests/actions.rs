//! What is done to a pull request as a whole (`PullRequestDetailActions.tsx`,
//! `PullRequestActionsMenu.tsx`): the button of what comes next, the menu of the rest, what brings
//! its branch up to date, and what came of it all.
//!
//! What its forge cannot do, or this account may not, does not show. A merge, a review and the
//! workflows are for the commit that was read: a later one is said, and nothing is sent for it until
//! the reader has loaded it.

use eframe::egui::{Align, Id, Ui};
use pluto_core::pull_requests::cache::Known;
use pluto_core::pull_requests::rights::{Method, Primary, Update};
use pluto_core::pull_requests::writes::{Ending, Settled, Unread, Write};
use pluto_core::pull_requests::{Detail, Handoff, State};

use super::view::{Ask, ForAgent, Sheet};
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::Item;
use crate::ui::forge::{AMBER, Act, Line, Notice, acts, held};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// What may be sent now, and what became of what was.
#[derive(Clone, Copy)]
pub(super) struct Acts<'a> {
    /// The connection may write to a forge, as far as the server said.
    pub allowed: bool,
    /// The server refuses what was meant for another commit.
    pub pins: bool,
    /// The last thing that was done is on its way, or not read yet.
    pub waits: bool,
    pub busy: Option<&'a Write>,
    /// What came of the last one when it was not done, and whether that is not known.
    pub told: Option<&'a Settled>,
    pub doubt: bool,
    /// How a merge is made by the project's settings, then as the last one was.
    pub methods: [Option<&'a Method>; 2],
}

/// What the second press is waited for, for `Confirm`.
const WORKFLOWS: &str = "approve-workflows";

/// The first characters of a commit, as every forge shows it.
pub(super) fn short(sha: &str) -> &str {
    sha.char_indices().nth(7).map_or(sha, |(at, _)| &sha[..at])
}

/// The method that a merge of `detail` starts from.
pub(super) fn method(detail: &Detail, wished: [Option<&Method>; 2]) -> Option<Method> {
    let allowed = &detail.rights.methods;
    let mut wished = wished.into_iter().flatten();
    let wished = wished.find(|method| allowed.contains(method));
    wished.or(allowed.first()).cloned()
}

impl Sheet<'_> {
    /// Something can be sent now.
    pub(super) fn free(&self) -> bool {
        self.around.connected && self.around.acts.allowed && !self.around.acts.waits
    }

    /// What `write` is about shows on the page.
    pub(super) fn offers(&self, detail: &Detail, write: &Write) -> bool {
        self.around.acts.allowed && detail.may(write)
    }

    /// Keeps the commit that the page opened at, until the later ones were asked for and read.
    pub(super) fn keep_commit(&mut self, detail: Option<&Detail>) {
        let (Some(detail), Some(known)) = (detail, self.known) else {
            return;
        };
        let loaded = self.view.loading.is_some_and(|since| {
            known.has_read(&Unread {
                since,
                doubt: true,
                detail: true,
                activity: true,
            })
        });
        if loaded {
            self.view.loading = None;
            self.view.seen = None;
        }
        if self.view.seen.is_none() {
            self.view.seen.clone_from(&detail.sha);
        }
    }

    /// The commit that a merge or a review is for; `None` where the server could not hold to it, or
    /// when there are later ones that were not read.
    pub(super) fn seen_commit<'d>(&self, detail: &'d Detail) -> Option<&'d str> {
        let sha = detail.sha.as_deref().filter(|_| self.around.acts.pins)?;
        (self.view.seen.as_deref() == Some(sha)).then_some(sha)
    }

    /// Whether what is tied to a commit shows, whether or not it can be sent now.
    pub(super) fn ties(&self, detail: &Detail) -> bool {
        self.around.acts.pins && self.around.acts.allowed && detail.sha.is_some()
    }

    fn moved(&self, detail: &Detail) -> bool {
        self.ties(detail) && detail.acts_on_commits() && self.seen_commit(detail).is_none()
    }

    /// The button of what comes next for it, at the end of the page's first line.
    pub(super) fn primary(&mut self, ui: &mut Ui, line: &mut Line, detail: &Detail) {
        let acts = self.around.acts;
        let Some(primary) = self.next(detail) else {
            return;
        };
        let stacked = self.stack().is_some() && detail.rights.stack_merges;
        let method = method(detail, acts.methods);
        let label = match (primary, &method) {
            (Primary::Resolve, _) => "Resolve conflicts",
            (Primary::Ready, _) => "Ready for review",
            (Primary::Armed, _) if detail.queue.is_some() => "Queued",
            (Primary::Arm, _) if stacked => "Auto-merge stack",
            (Primary::Armed | Primary::Arm, _) => "Auto-merge",
            (Primary::Merge, Some(_)) if stacked => "Merge stack",
            (Primary::Merge, Some(method)) => method.label(),
            (Primary::Merge, None) => return,
        };
        // A question for an agent is written, and sent by the reader alone.
        let shown = match primary {
            Primary::Resolve | Primary::Armed => true,
            Primary::Ready => acts.allowed,
            Primary::Arm | Primary::Merge => self.ties(detail),
        };
        if !shown {
            return;
        }
        let medium = font(12.0, Weight::Medium);
        let muted = theme::muted_foreground();
        if primary == Primary::Armed {
            let width = 18.0 + widgets::text_width(ui, label, medium.clone()).ceil() + 1.0;
            if let Some(place) = line.take_right(width, 24.0, 8.0) {
                let mut inner = Line::new(place);
                inner.icon(ui, "git-merge", 12.0, muted, 6.0);
                inner.text(ui, label, medium, muted, 0.0);
            }
            return;
        }
        let going = acts.busy.filter(|write| {
            matches!(
                write,
                Write::Merge { .. } | Write::Arm { .. } | Write::MergeStack { .. }
            ) || primary == Primary::Ready && **write == Write::Ready
        });
        let words = match going {
            Some(going) => going.doing(),
            None => label,
        };
        let width = |label| widgets::text_width(ui, label, medium.clone()).ceil() + 18.0;
        let width = width(label).max(width(words));
        let Some(place) = line.take_right(width, 24.0, 8.0) else {
            return;
        };
        let moved =
            matches!(primary, Primary::Arm | Primary::Merge) && self.seen_commit(detail).is_none();
        let enabled = primary == Primary::Resolve || self.free() && !moved;
        let id = self.around.id.with("primary");
        let button = widgets::primary_button(ui, place, id, words, enabled);
        show_focus(ui, &button, place, 6);
        if button.clicked() && !held(ui) {
            match primary {
                Primary::Resolve => {
                    let resolve = ForAgent::About(Handoff::Resolve);
                    self.asks.push(Ask::Fill(resolve));
                }
                Primary::Ready => self.asks.push(Ask::Write(Write::Ready)),
                Primary::Arm => self.merge(detail, true),
                Primary::Merge | Primary::Armed => self.merge(detail, false),
            }
        }
        if moved {
            button.on_hover_text("New commits were pushed. Load them first.");
        }
    }

    /// Asks to merge the commit that was read.
    pub(super) fn merge(&mut self, detail: &Detail, auto: bool) {
        if let Some(sha) = self.seen_commit(detail) {
            let sha = sha.to_owned();
            self.asks.push(Ask::Merge { sha, auto });
        }
    }

    /// What its branch or its checks wait for, with what does it.
    pub(super) fn branch_and_checks(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let busy = self.around.acts.busy;
        let muted = theme::muted_foreground();
        let id = self.around.id.with("to do");
        let mut buttons = Vec::new();
        let mut asks = Vec::new();
        let mut add = |label, or, going: bool, enabled, ask| {
            let label = match (going, busy) {
                (true, Some(write)) => write.doing(),
                _ => label,
            };
            buttons.push(Act {
                id: id.with(buttons.len()),
                icon: Some(("git-merge", muted)),
                label,
                or,
                enabled,
            });
            asks.push(ask);
        };
        let free = self.free();
        for how in &detail.rights.updates {
            let write = Write::Update {
                how: how.clone(),
                sha: None,
            };
            if !self.offers(detail, &write) {
                continue;
            }
            let going = matches!(busy, Some(Write::Update { how: of, .. }) if of == how);
            match how {
                Update::Rebase => {
                    let enabled = free && !self.moved(detail);
                    add("Update with rebase", "", going, enabled, Ask::Rebase);
                }
                _ => add("Update branch", "", going, free, Ask::Write(write)),
            }
        }
        if let Some(sha) = detail.sha.clone().filter(|_| self.ties(detail)) {
            let write = Write::ApproveWorkflows { sha };
            if detail.may(&write) {
                let going = matches!(busy, Some(Write::ApproveWorkflows { .. }));
                let enabled = free && self.seen_commit(detail).is_some();
                let words = "Approve workflows to run";
                let label = match self.view.confirm.waits_for(ui, WORKFLOWS) {
                    true => "Confirm approve?",
                    false => words,
                };
                add(label, words, going, enabled, Ask::Write(write));
            }
        }
        if buttons.is_empty() {
            return;
        }
        ui.add_space(8.0);
        let pressed = acts(ui, width, Align::Min, &buttons);
        for (button, ask) in pressed.iter().zip(asks) {
            let asked = match ask {
                Ask::Write(Write::ApproveWorkflows { .. }) => {
                    self.view.confirm.button(ui, WORKFLOWS, button)
                }
                _ => button.now,
            };
            if asked {
                self.asks.push(ask);
            }
        }
    }

    /// What came of the last thing done, and what stands before the next.
    pub(super) fn outcomes(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let Acts {
            told,
            doubt,
            waits,
            allowed,
            pins,
            ..
        } = self.around.acts;
        let id = self.around.id.with("outcome");
        if let Some(settled) = told {
            let (title, why) = settled.told(detail.terms());
            let mut text = format!("{title}.");
            if let Some(why) = why {
                text.push(' ');
                text.push_str(&why);
            }
            let unreadable = self.known.is_some_and(Known::is_unreadable);
            let read = match self.around.connected {
                _ if !doubt => "",
                false => " The page is read again once the server is back.",
                true if unreadable => " The page could not be read again.",
                true => " The page is being read again.",
            };
            text.push_str(read);
            let (icon, color) = match settled.ending {
                Ending::Partly(_) | Ending::Unknown(_) => ("triangle-alert", AMBER),
                _ => ("circle-x", theme::error()),
            };
            let button = match self.around.connected {
                _ if !waits => Some(("Dismiss", Ask::Dismiss)),
                true if unreadable => Some(("Refresh", Ask::Refresh)),
                _ => None,
            };
            let notice = Notice {
                icon,
                color,
                text: &text,
                button: button.as_ref().map(|(label, _)| *label),
            };
            ui.add_space(12.0);
            if notice.show(ui, id.with("told"), width) {
                self.asks.extend(button.map(|(_, ask)| ask));
            }
        }
        self.picks_wait(ui, id.with("picks"), width);
        if self.moved(detail)
            && let Some(seen) = self.view.seen.as_deref()
        {
            let text = format!(
                "New commits were pushed. A merge or a review still applies to {}.",
                short(seen)
            );
            let loading = self.view.loading.is_some() && self.known.is_some_and(Known::refreshing);
            let notice = Notice {
                icon: "git-commit-horizontal",
                color: AMBER,
                text: &text,
                button: (!loading).then_some("Load new commits"),
            };
            ui.add_space(12.0);
            if notice.show(ui, id.with("commits"), width) {
                self.asks.push(Ask::LoadCommits);
            }
        }
        let missing = match detail.state {
            State::Open if !allowed => Some(format!(
                "This connection may only read. Pair this device again to act on a {} from here.",
                detail.terms().singular
            )),
            _ if !detail.acts_on_commits() => None,
            _ if !pins => Some(
                "This server can't tie a merge or a review to the commits you read, so they are \
                 not offered here. Update it to 0.1.13 or later."
                    .to_owned(),
            ),
            _ if detail.sha.is_none() => Some(
                "The host did not say which commit this is, so a merge or a review is not offered \
                 here."
                    .to_owned(),
            ),
            _ => None,
        };
        if let Some(text) = missing {
            let notice = Notice {
                icon: "info",
                color: theme::muted_foreground(),
                text: &text,
                button: None,
            };
            ui.add_space(12.0);
            notice.show(ui, id.with("missing"), width);
        }
    }

    /// Says that what was picked is not sent yet, and why.
    fn picks_wait(&mut self, ui: &mut Ui, id: Id, width: f32) {
        let Acts { told, waits, .. } = self.around.acts;
        let picks: Vec<&str> = self.view.picks.iter().map(|(of, _)| of.word()).collect();
        if picks.is_empty() {
            return;
        }
        let until = match self.around.connected {
            false => "the server is back",
            true if !waits && told.is_some() => "you dismiss what came of the last change",
            true => "the last change is over",
        };
        let text = format!(
            "The {} you picked are sent once {until}.",
            picks.join(" and ")
        );
        let notice = Notice {
            icon: "clock",
            color: theme::muted_foreground(),
            text: &text,
            button: Some("Cancel"),
        };
        ui.add_space(12.0);
        if notice.show(ui, id, width) {
            self.view.picks.clear();
        }
    }

    /// The items of the menu that change it. What is asked twice comes last: the second press is
    /// where the first was, as long as the whole menu shows, which 24rem let it.
    pub(super) fn life(&mut self, ui: &Ui, detail: &Detail, items: &mut Vec<Item>) {
        let free = self.free();
        let start = items.len();
        let mut add = |id: &str, label: String, icon, enabled: bool| {
            let mut item = Item::new(id, label).icon(icon);
            item.disabled = !enabled;
            items.push(item);
        };
        if self.offers(detail, &Write::Ready) && detail.primary() != Some(Primary::Ready) {
            add(
                "ready",
                "Ready for review".into(),
                "git-pull-request-arrow",
                free,
            );
        }
        if self.offers(detail, &Write::Draft) {
            add(
                "draft",
                "Convert to draft".into(),
                "git-pull-request-draft",
                free,
            );
        }
        // For the commit that is there: a later one than was read is refused by what follows.
        let ready = free && self.seen_commit(detail).is_some();
        let tied = method(detail, self.around.acts.methods)
            .zip(detail.sha.clone())
            .filter(|_| self.ties(detail));
        let primary = self.next(detail);
        if let Some((method, sha)) = tied {
            let (own, other) = ((method.clone(), sha.clone()), (method, sha));
            let merge = Write::Merge {
                method: own.0,
                sha: own.1,
            };
            let waits = matches!(primary, Some(Primary::Arm | Primary::Armed));
            if waits && self.offers(detail, &merge) {
                add("merge", "Merge now".into(), "git-merge", ready);
            }
            let arm = Write::Arm {
                method: other.0,
                sha: other.1,
            };
            if primary != Some(Primary::Arm) && self.arms(detail) && self.offers(detail, &arm) {
                add("auto-merge", "Enable auto-merge".into(), "git-merge", ready);
            }
        }
        if self.offers(detail, &Write::Disarm) {
            let label = match detail.queue {
                Some(_) => "Remove from queue",
                None => "Disable auto-merge",
            };
            add("disarm", label.into(), "git-merge", free);
        }
        let mut access = Vec::new();
        if let Some(may) = detail.maintainers_push
            && self.offers(detail, &Write::Maintainers(!may))
        {
            let mut item = Item::new("maintainers", "Allow edits from maintainers");
            item.checked = Some(may);
            item.disabled = !free;
            access.push(item);
            if !may {
                let words = "This also opens the secrets of your fork's workflows.";
                let mut note = Item::new("", words);
                note.note = Some(theme::muted_foreground());
                access.push(note);
            }
        }
        items.append(&mut access);
        let ends = items.len();
        let mut add = |id: &str, label: String, icon, destructive| {
            let mut item = Item::new(id, label).icon(icon);
            item.disabled = !free;
            item.destructive = destructive;
            items.push(item);
        };
        if self.offers(detail, &Write::Reopen) {
            let label = format!("Reopen {}", detail.terms().singular);
            add("reopen", label, "git-pull-request-arrow", false);
        }
        if self.offers(detail, &Write::DeleteBranch) {
            add("delete-branch", "Delete branch".into(), "trash-2", true);
        }
        if self.offers(detail, &Write::Revert) {
            let label = match self.view.confirm.waits_for(ui, "revert") {
                true => "Confirm revert?",
                false => "Revert changes",
            };
            add("revert", label.into(), "undo-2", false);
        }
        if self.offers(detail, &Write::Close) {
            let label = match self.view.confirm.waits_for(ui, "close") {
                true => "Confirm close?".to_owned(),
                false => format!("Close {}", detail.terms().singular),
            };
            add("close", label, "git-pull-request-closed", true);
        }
        for first in [start, ends] {
            if let Some(item) = items.get_mut(first) {
                item.separator_before = true;
            }
        }
    }

    /// Does what an item of `life` says; whether the menu stays, for a second press.
    pub(super) fn live(&mut self, ui: &Ui, detail: &Detail, picked: &str) -> bool {
        let write = match picked {
            "merge" | "auto-merge" => {
                self.merge(detail, picked == "auto-merge");
                return false;
            }
            "delete-branch" => {
                self.asks.push(Ask::DeleteBranch);
                return false;
            }
            "ready" => Write::Ready,
            "draft" => Write::Draft,
            "disarm" => self.disarm(detail),
            "maintainers" => Write::Maintainers(detail.maintainers_push == Some(false)),
            "reopen" => Write::Reopen,
            "revert" | "close" => {
                if !self.view.confirm.press(ui, picked) {
                    return true;
                }
                match picked {
                    "close" => Write::Close,
                    _ => Write::Revert,
                }
            }
            _ => return false,
        };
        self.asks.push(Ask::Write(write));
        false
    }
}
