//! What the reader writes on an issue (`IssueCommentComposer.tsx`, `IssueDetailPanel.tsx`): a
//! comment, its title and its description. What is typed is kept until the tracker has it.

use eframe::egui::{Align, Id, Ui};
use pluto_core::forge::TEXT;
use pluto_core::issues::writes::Write;
use pluto_core::issues::{Detail, Summary, tracker_name};

use super::view::{Ask, Sheet};
use crate::theme;
use crate::ui::forge::{
    Act, DESCRIPTION, EDIT_DESCRIPTION, Field, Fields, Own, TITLE, Words, acts, held, nothing,
    replaced, section,
};
use crate::ui::settings_parts::icon_button;

/// The name that the words of a comment are kept by.
const COMMENT: &str = "comment";

/// The tracker has the words that `write` carried: they go, unless they were changed on their way.
pub(super) fn sent(words: &mut Words, write: &Write) {
    match write {
        Write::Comment(body) => words.sent(COMMENT, body),
        Write::Title(title) => replaced(words, TITLE.0, TITLE.1, title),
        Write::Description(body) => replaced(words, DESCRIPTION.0, DESCRIPTION.1, body),
        _ => {}
    }
}

/// Why nothing can be said on an issue from here, as its server and its tracker told.
fn silence(detail: &Detail) -> String {
    let tracker = &detail.summary.reference.tracker;
    match tracker.as_str() {
        _ if !detail.writable => {
            "This issue is outside every project's own scope, so it is read-only here.".to_owned()
        }
        "github" | "gitlab" | "forgejo" => "You cannot comment here.".to_owned(),
        _ => format!("Pluto only reads the issues of {}.", tracker_name(tracker)),
    }
}

impl Sheet<'_, '_> {
    fn fields(&mut self) -> Fields<'_> {
        Fields {
            id: self.around.id,
            free: self.free(),
            words: self.words,
            focus: &mut self.view.focus,
        }
    }

    /// The same for those that replace a text of the issue: nothing is saved over one that is
    /// being read, which somebody may have changed.
    fn own_fields(&mut self) -> Fields<'_> {
        let read = self
            .known
            .is_some_and(|known| known.is_current() || known.is_unreadable());
        Fields {
            free: self.free() && read,
            ..self.fields()
        }
    }

    /// The title, or the field that changes it.
    pub(super) fn title(&mut self, ui: &mut Ui, id: Id, issue: &Summary, width: f32) {
        let own = Own {
            held: issue.written_title(),
            edits: self.rights().is_some_and(|rights| rights.edits),
            saving: matches!(self.around.acts.busy, Some(Write::Title(_))),
        };
        let mut fields = self.own_fields();
        let saved = fields.title(ui, id, &issue.title, &own, width);
        self.asks
            .extend(saved.map(|title| Ask::Write(Write::Title(title))));
    }

    /// The heading of the description, and the field that changes it; whether its text is to be
    /// drawn.
    pub(super) fn describes(&mut self, ui: &mut Ui, id: Id, width: f32) -> bool {
        let open = self.view.folds.open("description", true);
        let own = Own {
            held: self.detail().map_or("", |detail| &detail.written_body),
            edits: self.rights().is_some_and(|rights| rights.edits),
            saving: matches!(self.around.acts.busy, Some(Write::Description(_))),
        };
        let writes = self.fields().describes(&own);
        let (mut edit, mut pencil) = (false, None);
        let folded = section(ui, id, width, "Description", open, |ui, line| {
            if open
                && own.edits
                && !writes
                && let Some(place) = line.take_right(24.0, 24.0, 4.0)
            {
                let (id, name) = (id.with("edit"), EDIT_DESCRIPTION);
                let button = icon_button(ui, place, id, "pencil", name, true);
                edit = button.clicked() && !held(ui);
                pencil = Some(button.id);
            }
        });
        if let Some(pencil) = pencil {
            self.fields().come_back(ui, EDIT_DESCRIPTION, pencil);
        }
        if edit {
            self.fields().describe(ui, own.held);
        }
        if folded {
            self.view.folds.set("description", !open);
        }
        if !open || !(writes || edit) {
            return open;
        }
        let hint = "Describe the issue";
        let saved = self.own_fields().description(ui, hint, &own, width);
        self.asks
            .extend(saved.map(|body| Ask::Write(Write::Description(body))));
        false
    }

    /// The field of a comment, or why there is none.
    pub(super) fn comment_form(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        if !detail.rights.comments {
            nothing(ui, width, &silence(detail));
            ui.add_space(12.0);
            return;
        }
        if !self.around.acts.allowed {
            // It is said once, at the head of the page.
            return;
        }
        let id = self.fields().id(COMMENT);
        let field = Field {
            id,
            name: "Add a comment",
            hint: "Leave a comment",
            rows: 3,
            most: TEXT,
        };
        let written = self.fields().typed(ui, COMMENT, &field, true, width);
        let ready = written.ready && !written.blank;
        let button = Act {
            id: id.with("send"),
            icon: Some(("send-arrow", theme::muted_foreground())),
            label: match self.around.acts.busy {
                Some(going @ Write::Comment(_)) => going.doing(),
                _ => "Comment",
            },
            or: "",
            enabled: ready,
        };
        let pressed = acts(ui, width, Align::Max, &[button]);
        if ready && (written.sent || pressed.iter().any(|button| button.now)) {
            self.asks.push(Ask::Write(Write::Comment(written.text)));
        }
        ui.add_space(12.0);
    }
}
