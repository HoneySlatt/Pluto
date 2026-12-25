//! What the reader writes on a pull request (`PullRequestCommentForm.tsx`,
//! `PullRequestReviewForm.tsx`, `PullRequestThreads.tsx`): a comment, a review, answers, its title,
//! its description, and another text for their own comments. What is typed is kept until the forge
//! has it. What is written on lines is in `remarks`.

use eframe::egui::{Align, Id, Pos2, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType};
use pluto_core::forge::{Comment, TEXT};
use pluto_core::pull_requests::Detail;
use pluto_core::pull_requests::activity::Thread;
use pluto_core::pull_requests::rights::Ruling;
use pluto_core::pull_requests::writes::{After, Write};

use super::view::{Ask, Sheet};
use crate::theme::{self, Weight, font};
use crate::ui::forge::{AMBER, Act, Field, Notice, Words, acts, give_back, held, nothing, section};
use crate::ui::settings_parts::{icon_button, show_focus};
use crate::ui::usage::segmented;
use crate::ui::widgets;

/// How long a title the server takes (`PullRequestUpdateInput`).
const TITLE: usize = 1024;
/// What the second press is waited for, for `Confirm`.
const CLOSE: &str = "close with comment";
const APPROVE: &str = "approve";
const EDIT_TITLE: &str = "Edit title";
const EDIT_COMMENT: &str = "Edit comment";
pub(super) const EDIT_DESCRIPTION: &str = "Edit description";
/// The names that the words of a page are kept by.
const COMMENT: &str = "comment";
pub(super) const REVIEW: &str = "review";
/// Whichever lines they are for.
pub(super) const ON_LINES: &str = "line comment";
const OWN_TITLE: &str = "title";
const DESCRIPTION: &str = "description";
/// The title and the description that were there when their edition began.
const TITLED: &str = "title\0from";
const DESCRIBED: &str = "description\0from";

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
            edited(words, &own, &from, body);
        }
        Write::Title(title) => edited(words, OWN_TITLE, TITLED, title),
        Write::Description(body) => edited(words, DESCRIPTION, DESCRIBED, body),
        _ => {}
    }
}

/// The same for what replaces a text of the page: what is written on from there started from it.
fn edited(words: &mut Words, name: &str, from: &str, text: &str) {
    words.sent(name, text);
    match words.has(name) {
        true => words.set(from, text.to_owned()),
        false => words.remove(from),
    }
}

impl Sheet<'_> {
    pub(super) fn field_id(&self, name: &str) -> Id {
        self.around.id.with(("field", name))
    }

    /// Opens a field that holds `text`, unless it is open already, and goes to it.
    fn open_field(&mut self, ui: &Ui, name: &str, text: &str) {
        if !self.words.has(name) {
            self.words.set(name, text.to_owned());
        }
        self.go_to(ui, name);
    }

    /// The keyboard goes to what is called `name`, which may only be drawn from the next frame on.
    pub(super) fn go_to(&mut self, ui: &Ui, name: &str) {
        self.view.focus = Some(name.to_owned());
        ui.ctx().request_repaint();
    }

    /// Gives the keyboard to `control`, just drawn, when it was to go to what is called `name`.
    fn arrive(&mut self, ui: &Ui, name: &str, control: Id) {
        // A click takes the keyboard from whatever is not under it, to the end of its frame.
        if ui.input(|input| input.pointer.any_released()) {
            return;
        }
        if self.view.focus.take_if(|focus| focus == name).is_some() {
            give_back(ui, control);
        }
    }

    /// The same for the button that a field took the place of. The answer that closes the field may
    /// be long to come: whoever writes elsewhere meanwhile keeps the keyboard.
    pub(super) fn come_back(&mut self, ui: &Ui, name: &str, control: Id) {
        let elsewhere = ui.memory(|memory| memory.focused().is_some());
        match elsewhere {
            true => drop(self.view.focus.take_if(|focus| focus == name)),
            false => self.arrive(ui, name, control),
        }
    }

    /// Draws a field with the words kept under `name`; those, and whether they are sent, left or
    /// too long.
    pub(super) fn typed(
        &mut self,
        ui: &mut Ui,
        name: &str,
        field: &Field<'_>,
        width: f32,
    ) -> Written {
        let mut text = self.words.get(name).unwrap_or_default().to_owned();
        let typed = field.show(ui, width, &mut text);
        self.arrive(ui, name, field.id);
        // These are there without a word in them.
        match text.is_empty() && matches!(name, COMMENT | REVIEW | ON_LINES) {
            true => self.words.remove(name),
            false => self.words.set(name, text.clone()),
        }
        ui.add_space(8.0);
        Written {
            sent: typed.sent,
            left: typed.left,
            ready: self.free() && !typed.too_long,
            too_long: typed.too_long,
            blank: text.trim().is_empty(),
            text,
        }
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
            self.words.set(&from, comment.written.to_string());
            self.open_field(ui, &own, &comment.written);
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
        let id = self.field_id(&own);
        self.changed_since(ui, (id, "comment"), &from, &comment.written, width);
        let field = Field {
            id,
            name: "Comment",
            hint: "Leave a comment",
            rows: 3,
            most: TEXT,
        };
        let written = self.typed(ui, &own, &field, width);
        let same = written.text == *comment.written;
        let ready = !written.blank && (written.ready || same);
        let busy = self.around.acts.busy;
        let saving = matches!(busy, Some(Write::Edit { comment: of, .. }) if *of == comment.id);
        let end = finish(ui, id, saving, ready, width);
        let saves = ready && (end == Some(End::Save) || written.sent);
        if end == Some(End::Cancel) || same && (saves || written.left) {
            self.words.remove(&own);
            self.words.remove(&from);
        } else if saves {
            self.asks.push(Ask::Write(Write::Edit {
                comment: comment.id.clone(),
                kind,
                body: written.text,
            }));
        } else {
            return true;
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
            None if replies && click(first) => self.open_field(ui, &name, ""),
            None if replies => self.come_back(ui, &answer, pressed[first].id),
            None => {}
        }
    }

    /// Says that somebody else changed `what` since its edition began, from the words kept under
    /// `from`.
    fn changed_since(
        &self,
        ui: &mut Ui,
        (field, what): (Id, &str),
        from: &str,
        held: &str,
        width: f32,
    ) {
        let from = self.words.get(from);
        // A title is sent without the spaces around it.
        if from.is_none_or(|from| from.trim() == held.trim()) {
            return;
        }
        let text = format!(
            "The {what} was changed on the host since you began. Saving yours replaces it."
        );
        let notice = Notice {
            icon: "triangle-alert",
            color: AMBER,
            text: &text,
            button: None,
        };
        notice.show(ui, field.with("changed"), width);
        ui.add_space(8.0);
    }

    fn edit_title(&mut self, ui: &Ui, detail: &Detail) {
        if !self.words.has(OWN_TITLE) {
            self.words.set(TITLED, detail.written_title.clone());
        }
        self.open_field(ui, OWN_TITLE, &detail.written_title);
    }

    /// The title, or the field that changes it.
    pub(super) fn title(&mut self, ui: &mut Ui, id: Id, detail: &Detail, width: f32) {
        let edits = self.offers(detail, &Write::Title(String::new()));
        if edits && self.words.has(OWN_TITLE) {
            self.title_field(ui, detail, width);
            return;
        }
        let bold = font(16.0, Weight::SemiBold);
        let color = theme::foreground();
        let own = if edits { width - 32.0 } else { width };
        let title = widgets::galley(ui, &detail.title, bold, color, 24.0, own);
        let at = ui.cursor().min;
        let height = title.size().y;
        let said = widgets::selectable_galley(ui, id, at, title, color);
        said.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &detail.title));
        if edits {
            let place =
                Rect::from_min_size(Pos2::new(at.x + width - 24.0, at.y), Vec2::splat(24.0));
            let pencil = icon_button(ui, place, id.with("edit"), "pencil", EDIT_TITLE, true);
            self.come_back(ui, EDIT_TITLE, pencil.id);
            if pencil.clicked() && !held(ui) {
                self.edit_title(ui, detail);
            }
        }
        ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    }

    fn title_field(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let id = self.field_id(OWN_TITLE);
        self.changed_since(ui, (id, OWN_TITLE), TITLED, &detail.written_title, width);
        let field = Field {
            id,
            name: "Title",
            hint: "Title",
            rows: 1,
            most: TITLE,
        };
        let written = self.typed(ui, OWN_TITLE, &field, width);
        let same = written.text.trim() == detail.written_title.trim();
        let ready = !written.blank && (written.ready || same);
        let saving = matches!(self.around.acts.busy, Some(Write::Title(_)));
        let end = finish(ui, field.id, saving, ready, width);
        let saves = ready && (end == Some(End::Save) || written.sent);
        if end == Some(End::Cancel) || written.left || same && saves {
            self.words.remove(OWN_TITLE);
            self.words.remove(TITLED);
        } else if saves {
            self.asks.push(Ask::Write(Write::Title(written.text)));
        } else {
            return;
        }
        self.go_to(ui, EDIT_TITLE);
    }

    /// Whether the description is being written.
    pub(super) fn describes(&self, detail: &Detail) -> bool {
        self.edits_description(detail) && self.words.has(DESCRIPTION)
    }

    pub(super) fn edits_description(&self, detail: &Detail) -> bool {
        self.offers(detail, &Write::Description(String::new()))
    }

    pub(super) fn edit_description(&mut self, ui: &Ui, detail: &Detail) {
        if !self.words.has(DESCRIPTION) {
            self.words.set(DESCRIBED, detail.written_body.clone());
        }
        self.open_field(ui, DESCRIPTION, &detail.written_body);
    }

    pub(super) fn description_field(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let id = self.field_id(DESCRIPTION);
        let held = &detail.written_body;
        self.changed_since(ui, (id, DESCRIPTION), DESCRIBED, held, width);
        let field = Field {
            id,
            name: "Description",
            hint: "Describe this change",
            rows: 8,
            most: TEXT,
        };
        let written = self.typed(ui, DESCRIPTION, &field, width);
        let same = written.text == detail.written_body;
        let ready = written.ready || same;
        let saving = matches!(self.around.acts.busy, Some(Write::Description(_)));
        let end = finish(ui, id, saving, ready, width);
        let saves = ready && (end == Some(End::Save) || written.sent);
        ui.add_space(12.0);
        if end == Some(End::Cancel) || same && (saves || written.left) {
            self.words.remove(DESCRIPTION);
            self.words.remove(DESCRIBED);
        } else if saves {
            self.asks.push(Ask::Write(Write::Description(written.text)));
        } else {
            return;
        }
        self.go_to(ui, EDIT_DESCRIPTION);
    }
}

/// What a field holds, and what was done in it.
pub(super) struct Written {
    pub text: String,
    pub blank: bool,
    pub too_long: bool,
    /// It can be sent now, as far as its length and the connection go.
    pub ready: bool,
    pub sent: bool,
    pub left: bool,
}

/// How the edition of a text ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Cancel,
    Save,
}

/// The two buttons under a text that is being edited; the one that was pressed.
fn finish(ui: &mut Ui, id: Id, saving: bool, ready: bool, width: f32) -> Option<End> {
    let button = |name: &str, label, enabled| Act {
        id: id.with(name),
        icon: None,
        label,
        or: "",
        enabled,
    };
    let save = if saving { "Saving..." } else { "Save" };
    let buttons = [
        button("cancel", "Cancel", true),
        button("save", save, ready),
    ];
    let pressed = acts(ui, width, Align::Max, &buttons);
    match (pressed[0].now, pressed[1].now) {
        (true, _) => Some(End::Cancel),
        (_, true) => Some(End::Save),
        _ => None,
    }
}
