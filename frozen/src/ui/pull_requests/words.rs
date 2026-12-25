//! What the reader writes on a pull request (`PullRequestCommentForm.tsx`,
//! `PullRequestReviewForm.tsx`, `PullRequestThreads.tsx`): a comment, a review, answers, its title,
//! its description, and another text for their own comments. What is typed is kept until the forge
//! has it. What is written on lines is in `remarks`.

use eframe::egui::{Align, Id, Rect, Sense, Ui, Vec2};
use pluto_core::forge::{Comment, TEXT};
use pluto_core::pull_requests::Detail;
use pluto_core::pull_requests::activity::Thread;
use pluto_core::pull_requests::rights::Ruling;
use pluto_core::pull_requests::writes::{After, Write};

use super::view::{Ask, Sheet};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{
    Act, DESCRIPTION, Edited, Edition, Field, Fields, Own, TITLE, Words, Written, acts, held,
    nothing, replaced, section,
};
use crate::ui::settings_parts::{icon_button, show_focus};
use crate::ui::usage::segmented;
use crate::ui::widgets;

/// What the second press is waited for, for `Confirm`.
const CLOSE: &str = "close with comment";
const APPROVE: &str = "approve";
const EDIT_COMMENT: &str = "Edit comment";
/// The names that the words of a page are kept by.
const COMMENT: &str = "comment";
pub(super) const REVIEW: &str = "review";
/// Whichever lines they are for.
pub(super) const ON_LINES: &str = "line comment";

fn reply_to(thread: &str) -> String {
    format!("reply\0{thread}")
}

/// The name of the text that replaces a comment's, and of the one that was there before.
fn instead_of(comment: &str) -> (String, String) {
    (
        format!("edit\0{comment}"),
        format!("edited from\0{comment}"),
    )
}

/// The forge has the words that `write` carried: they go, unless they were changed on their way.
pub(super) fn sent(words: &mut Words, write: &Write) {
    match write {
        Write::Comment { body, .. } => words.sent(COMMENT, body),
        Write::Review { body, comments, .. } => {
            words.sent(REVIEW, body);
            // Those that were discarded meanwhile are gone already.
            for comment in comments {
                words.sent(&comment.kept.0, &comment.kept.1);
            }
        }
        Write::Reply { thread, body } => words.sent(&reply_to(thread), body),
        Write::Edit { comment, body, .. } => {
            let (own, from) = instead_of(comment);
            replaced(words, &own, &from, body);
        }
        Write::Title(title) => replaced(words, TITLE.0, TITLE.1, title),
        Write::Description(body) => replaced(words, DESCRIPTION.0, DESCRIPTION.1, body),
        _ => {}
    }
}

impl Sheet<'_> {
    pub(super) fn fields(&mut self) -> Fields<'_> {
        Fields {
            id: self.around.id,
            free: self.free(),
            words: self.words,
            focus: &mut self.view.focus,
        }
    }

    pub(super) fn field_id(&mut self, name: &str) -> Id {
        self.fields().id(name)
    }

    pub(super) fn go_to(&mut self, ui: &Ui, name: &str) {
        self.fields().go_to(ui, name);
    }

    pub(super) fn come_back(&mut self, ui: &Ui, name: &str, control: Id) {
        self.fields().come_back(ui, name, control);
    }

    pub(super) fn typed(
        &mut self,
        ui: &mut Ui,
        name: &str,
        field: &Field<'_>,
        width: f32,
    ) -> Written {
        let always = matches!(name, COMMENT | REVIEW | ON_LINES);
        self.fields().typed(ui, name, field, always, width)
    }

    /// A comment, which may close it or open it again in the same go.
    pub(super) fn comment_form(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let write = |body: String, after| Write::Comment { body, after };
        if !self.offers(detail, &write(String::new(), None)) {
            return;
        }
        let id = self.field_id(COMMENT);
        let name = format!("Comment on this {}", detail.terms().singular);
        let field = Field {
            id,
            name: &name,
            hint: "Leave a comment",
            rows: 3,
            most: TEXT,
        };
        let written = self.typed(ui, COMMENT, &field, width);
        let ready = written.ready && !written.blank;

        let mut after = [After::Close, After::Reopen].into_iter();
        let after = after.find(|after| self.offers(detail, &write(String::new(), Some(*after))));
        let busy = self.around.acts.busy;
        let going = |of: Option<After>| {
            let own =
                |write: &&Write| matches!(write, Write::Comment { after, .. } if *after == of);
            busy.filter(own).map(Write::doing)
        };
        let muted = theme::muted_foreground();
        let mut buttons = Vec::new();
        if let Some(after) = after {
            let (icon, words) = match after {
                After::Close => ("git-pull-request-closed", "Close with comment"),
                After::Reopen => ("git-pull-request-arrow", "Reopen with comment"),
            };
            let label = match self.view.confirm.waits_for(ui, CLOSE) {
                true if after == After::Close => "Confirm close?",
                _ => words,
            };
            buttons.push(Act {
                id: id.with("after"),
                icon: Some((icon, muted)),
                label: going(Some(after)).unwrap_or(label),
                or: words,
                enabled: ready,
            });
        }
        buttons.push(Act {
            id: id.with("send"),
            icon: Some(("send-arrow", muted)),
            label: going(None).unwrap_or("Comment"),
            or: "",
            enabled: ready,
        });
        let pressed = acts(ui, width, Align::Max, &buttons);
        let click = |place: usize| pressed[place].now;
        let mut sent = (written.sent || click(pressed.len() - 1)).then_some(None);
        let follows = match after {
            Some(After::Close) => self.view.confirm.button(ui, CLOSE, &pressed[0]),
            Some(After::Reopen) => click(0),
            None => false,
        };
        if follows {
            sent = Some(after);
        }
        if let Some(after) = sent.filter(|_| ready) {
            self.asks.push(Ask::Write(write(written.text, after)));
        }
        ui.add_space(12.0);
    }

    /// What the reader thinks of the commits that they read.
    pub(super) fn review_form(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let Some(sha) = detail.sha.as_ref().filter(|_| self.ties(detail)) else {
            return self.kept_comments(ui, detail, width);
        };
        let write = |ruling: &Ruling, body, comments| {
            detail.review(ruling.clone(), body, sha.clone(), comments)
        };
        let mut offered = vec![Ruling::Comment, Ruling::Approve, Ruling::RequestChanges];
        offered.retain(|ruling| detail.may(&write(ruling, String::new(), Vec::new())));
        let Some(first) = offered.first() else {
            return self.kept_comments(ui, detail, width);
        };
        if !offered.contains(&self.view.ruling) {
            self.view.ruling = first.clone();
        }
        let id = self.around.id.with("your review");
        let count = self.count_waiting();
        // Words that were left there are not to be looked for.
        let left = self.words.has(REVIEW) || !self.waiting().is_empty();
        let open = self.view.folds.open("review", left);
        let title = match count {
            0 => "Your review".to_owned(),
            count => format!("Your review ({count})"),
        };
        if section(ui, id, width, &title, open, |_, _| {}) {
            self.view.folds.set("review", !open);
        }
        if !open {
            return;
        }
        ui.add_space(4.0);
        let comments = self.waiting_comments(ui, detail, width);
        if offered.len() > 1 {
            self.rulings(ui, &offered, width);
        }
        let ruling = self.view.ruling.clone();
        let approves = ruling == Ruling::Approve;
        // What is said of the lines may be all there is to say (`canSubmit`).
        let enough = approves || count > 0 && !detail.needs_summary(&ruling);
        let hint = match ruling {
            _ if enough => "Summarize your review (optional)",
            Ruling::RequestChanges
                if detail.needs_summary(&ruling) || !detail.rights.comment_lines =>
            {
                "Summarize your review (required to request changes)"
            }
            _ if detail.rights.comment_lines => "Summarize your review or add line comments",
            _ => "Summarize your review",
        };
        let field = Field {
            id: self.field_id(REVIEW),
            name: "Review summary",
            hint,
            rows: 3,
            most: TEXT,
        };
        let written = self.typed(ui, REVIEW, &field, width);
        if approves && detail.rights.advisory {
            let note = "Without write access, your approval is visible but doesn't count toward \
                        required reviews.";
            nothing(ui, width, note);
            ui.add_space(8.0);
        }
        let seen = self.seen_commit(detail).is_some();
        let comments = comments.filter(|_| written.ready && seen && (enough || !written.blank));
        let ready = comments.is_some();
        let label = match self.around.acts.busy {
            Some(going @ Write::Review { .. }) => going.doing(),
            _ if approves && self.view.confirm.waits_for(ui, APPROVE) => "Confirm approve?",
            _ => "Submit review",
        };
        let button = Act {
            id: id.with("send"),
            icon: Some(("send-arrow", theme::muted_foreground())),
            label,
            or: "",
            enabled: ready,
        };
        let pressed = &acts(ui, width, Align::Max, &[button])[0];
        let sent = match approves {
            true => {
                let clicked = self.view.confirm.button(ui, APPROVE, pressed);
                clicked || written.sent && ready && self.view.confirm.press(ui, APPROVE)
            }
            false => written.sent || pressed.now,
        };
        if let Some(comments) = comments.filter(|_| sent) {
            self.asks
                .push(Ask::Write(write(&ruling, written.text, comments)));
        }
        ui.add_space(12.0);
    }

    /// Whether `comment` may be changed from here.
    pub(super) fn edits(&self, comment: &Comment) -> bool {
        let detail = self.known.and_then(|known| known.detail.value());
        self.around.acts.allowed && detail.is_some_and(|detail| detail.rights.edits(comment))
    }

    /// What opens the text of one's own comment, at the end of its heading.
    pub(super) fn edit_button(&mut self, ui: &mut Ui, place: Rect, id: Id, comment: &Comment) {
        let (own, from) = instead_of(&comment.id);
        if self.words.has(&own) {
            return;
        }
        let pencil = icon_button(ui, place, id.with("edit"), "pencil", EDIT_COMMENT, true);
        self.come_back(ui, &format!("{EDIT_COMMENT}\0{}", comment.id), pencil.id);
        if pencil.clicked() && !held(ui) {
            self.fields().edit(ui, &own, &from, &comment.written);
        }
    }

    /// The field that a comment being changed is in; `false` when it is not.
    pub(super) fn edit_field(&mut self, ui: &mut Ui, comment: &Comment, width: f32) -> bool {
        let (own, from) = instead_of(&comment.id);
        let Some(kind) = comment
            .kind
            .filter(|_| self.edits(comment) && self.words.has(&own))
        else {
            return false;
        };
        let busy = self.around.acts.busy;
        let edition = Edition {
            name: &own,
            from: &from,
            held: &comment.written,
            what: "comment",
            field: Field {
                id: self.field_id(&own),
                name: "Comment",
                hint: "Leave a comment",
                rows: 3,
                most: TEXT,
            },
            may_be_blank: false,
            saving: matches!(busy, Some(Write::Edit { comment: of, .. }) if *of == comment.id),
        };
        match self.fields().edition(ui, &edition, width) {
            Edited::Nothing => return true,
            Edited::Left => {}
            Edited::Save(body) => self.asks.push(Ask::Write(Write::Edit {
                comment: comment.id.clone(),
                kind,
                body,
            })),
        }
        self.go_to(ui, &format!("{EDIT_COMMENT}\0{}", comment.id));
        true
    }

    fn rulings(&mut self, ui: &mut Ui, offered: &[Ruling], width: f32) {
        let labels: Vec<&str> = offered.iter().map(Ruling::label).collect();
        let medium = font(14.0, Weight::Medium);
        let texts: f32 = labels
            .iter()
            .map(|label| widgets::text_width(ui, label, medium.clone()) + 24.0)
            .sum();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let own = offered.iter().position(|one| *one == self.view.ruling);
        let salt = "pull-request-ruling";
        let right = (rect.left() + texts + 2.0).round();
        let active = own.unwrap_or_default();
        let (_, picked) = segmented(ui, right, rect.top(), &labels, active, false, salt);
        for index in 0..labels.len() {
            if let Some(part) = ui.ctx().read_response(ui.id().with((salt, index))) {
                show_focus(ui, &part, part.rect, 8);
            }
        }
        if let Some(picked) = picked {
            self.view.ruling = offered[picked].clone();
            self.view.confirm.release();
        }
        ui.add_space(8.0);
    }

    /// What is done to a remark on a line: an answer, and whether it is settled.
    pub(super) fn answers(&mut self, ui: &mut Ui, id: Id, thread: &Thread, width: f32) {
        let detail = self.known.and_then(|known| known.detail.value()).cloned();
        let Some(detail) = detail else {
            return;
        };
        let reply = |body: String| Write::Reply {
            thread: thread.id.clone(),
            body,
        };
        let resolve = Write::Resolve {
            thread: thread.id.clone(),
            resolved: !thread.resolved,
        };
        let replies = self.offers(&detail, &reply(String::new()));
        let resolves = thread.resolvable && self.offers(&detail, &resolve);
        if !replies && !resolves {
            return;
        }
        ui.add_space(4.0);
        let name = reply_to(&thread.id);
        let busy = self.around.acts.busy;
        let muted = theme::muted_foreground();
        let mut buttons = Vec::new();
        if resolves {
            buttons.push(Act {
                id: id.with("resolve"),
                icon: Some(("check", muted)),
                label: match (busy == Some(&resolve), thread.resolved) {
                    (true, _) => resolve.doing(),
                    (_, true) => "Unresolve",
                    (_, false) => "Resolve",
                },
                or: "",
                enabled: self.free(),
            });
        }
        let written = (replies && self.words.has(&name)).then(|| {
            let field = Field {
                id: self.field_id(&name),
                name: "Reply",
                hint: "Leave a reply",
                rows: 2,
                most: TEXT,
            };
            self.typed(ui, &name, &field, width)
        });
        let own =
            |write: &Write| matches!(write, Write::Reply { thread: of, .. } if *of == thread.id);
        match &written {
            Some(written) => {
                buttons.push(Act {
                    id: id.with("cancel"),
                    icon: None,
                    label: "Cancel",
                    or: "",
                    enabled: true,
                });
                buttons.push(Act {
                    id: id.with("reply"),
                    icon: Some(("send-arrow", muted)),
                    label: busy
                        .filter(|write| own(write))
                        .map_or("Reply", Write::doing),
                    or: "",
                    enabled: written.ready && !written.blank,
                });
            }
            None if replies => buttons.push(Act {
                id: id.with("answer"),
                icon: Some(("message-square", muted)),
                label: "Reply",
                or: "",
                enabled: true,
            }),
            None => {}
        }
        let pressed = acts(ui, width, Align::Max, &buttons);
        let click = |place: usize| pressed[place].now;
        if resolves && click(0) {
            self.asks.push(Ask::Write(resolve));
        }
        let first = usize::from(resolves);
        let answer = format!("answer\0{}", thread.id);
        match written {
            Some(written) => {
                if (click(first + 1) || written.sent) && written.ready && !written.blank {
                    self.asks.push(Ask::Write(reply(written.text)));
                } else if click(first) || written.left && written.blank {
                    self.words.remove(&name);
                    self.go_to(ui, &answer);
                }
            }
            None if replies && click(first) => self.fields().open(ui, &name, ""),
            None if replies => self.come_back(ui, &answer, pressed[first].id),
            None => {}
        }
    }

    /// The title, or the field that changes it.
    pub(super) fn title(&mut self, ui: &mut Ui, id: Id, detail: &Detail, width: f32) {
        let own = Own {
            held: &detail.written_title,
            edits: self.offers(detail, &Write::Title(String::new())),
            saving: matches!(self.around.acts.busy, Some(Write::Title(_))),
        };
        let saved = self.fields().title(ui, id, &detail.title, &own, width);
        self.asks
            .extend(saved.map(|title| Ask::Write(Write::Title(title))));
    }

    pub(super) fn own_description<'d>(&self, detail: &'d Detail) -> Own<'d> {
        Own {
            held: &detail.written_body,
            edits: self.offers(detail, &Write::Description(String::new())),
            saving: matches!(self.around.acts.busy, Some(Write::Description(_))),
        }
    }

    pub(super) fn description_field(&mut self, ui: &mut Ui, own: &Own<'_>, width: f32) {
        let hint = "Describe this change";
        let saved = self.fields().description(ui, hint, own, width);
        self.asks
            .extend(saved.map(|body| Ask::Write(Write::Description(body))));
    }
}
