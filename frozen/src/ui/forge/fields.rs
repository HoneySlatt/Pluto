//! The fields of a page and the words typed in them, which are kept until the forge has them: where
//! the keyboard goes from one to the other, and the text of the page that one of them replaces.

use eframe::egui::{Align, Id, Pos2, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType};
use pluto_core::forge::TEXT;

use super::{AMBER, Act, Field, Notice, Words, acts, give_back, held};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::icon_button;
use crate::ui::widgets;

/// How long a title the server takes (`PullRequestUpdateInput`, `IssueUpdateInput`).
pub(crate) const LONGEST_TITLE: usize = 1024;
/// The names that the words of the page's own texts are kept by, and the texts that were there when
/// their edition began.
pub(crate) const TITLE: (&str, &str) = ("title", "title\0from");
pub(crate) const DESCRIPTION: (&str, &str) = ("description", "description\0from");
const EDIT_TITLE: &str = "Edit title";
pub(crate) const EDIT_DESCRIPTION: &str = "Edit description";

/// The fields of one page, for the time of a frame.
pub(crate) struct Fields<'a> {
    /// The page.
    pub id: Id,
    pub words: &'a mut Words,
    /// The field or the button that gets the keyboard once it is drawn.
    pub focus: &'a mut Option<String>,
    /// Something can be sent now.
    pub free: bool,
}

/// What a field holds, and what was done in it.
pub(crate) struct Written {
    pub text: String,
    pub blank: bool,
    pub too_long: bool,
    /// It can be sent now, as far as its length and the connection go.
    pub ready: bool,
    pub sent: bool,
    pub left: bool,
}

/// A text of the page that is being replaced.
pub(crate) struct Edition<'a> {
    /// The names that its words are kept by, and those that were there when it began.
    pub name: &'a str,
    pub from: &'a str,
    /// What the forge has now.
    pub held: &'a str,
    /// What it is called, as in "The title was changed".
    pub what: &'a str,
    pub field: Field<'a>,
    /// It may be sent without a word in it.
    pub may_be_blank: bool,
    /// Its last text is on its way.
    pub saving: bool,
}

/// One of the two texts of the page itself, which are replaced where they are.
pub(crate) struct Own<'a> {
    /// What the forge has now.
    pub held: &'a str,
    /// The reader may change it.
    pub edits: bool,
    /// Its last text is on its way.
    pub saving: bool,
}

/// How the edition of a text goes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Edited {
    Nothing,
    /// It was given up, or changes nothing: its words are gone.
    Left,
    Save(String),
}

impl Fields<'_> {
    pub(crate) fn id(&self, name: &str) -> Id {
        self.id.with(("field", name))
    }

    /// Opens a field that holds `text`, unless it is open already, and goes to it.
    pub(crate) fn open(&mut self, ui: &Ui, name: &str, text: &str) {
        if !self.words.has(name) {
            self.words.set(name, text.to_owned());
        }
        self.go_to(ui, name);
    }

    /// The same for one that replaces `held`, a text of the page, which is kept under `from`.
    pub(crate) fn edit(&mut self, ui: &Ui, name: &str, from: &str, held: &str) {
        if !self.words.has(name) {
            self.words.set(from, held.to_owned());
        }
        self.open(ui, name, held);
    }

    /// The keyboard goes to what is called `name`, which may only be drawn from the next frame on.
    pub(crate) fn go_to(&mut self, ui: &Ui, name: &str) {
        *self.focus = Some(name.to_owned());
        ui.ctx().request_repaint();
    }

    /// Gives the keyboard to `control`, just drawn, when it was to go to what is called `name`.
    pub(crate) fn arrive(&mut self, ui: &Ui, name: &str, control: Id) {
        // A click takes the keyboard from whatever is not under it, to the end of its frame.
        if ui.input(|input| input.pointer.any_released()) {
            return;
        }
        if self.focus.take_if(|focus| focus == name).is_some() {
            give_back(ui, control);
        }
    }

    /// The same for the button that a field took the place of. The answer that closes the field may
    /// be long to come: whoever writes elsewhere meanwhile keeps the keyboard.
    pub(crate) fn come_back(&mut self, ui: &Ui, name: &str, control: Id) {
        let elsewhere = ui.memory(|memory| memory.focused().is_some());
        match elsewhere {
            true => drop(self.focus.take_if(|focus| focus == name)),
            false => self.arrive(ui, name, control),
        }
    }

    /// Draws a field with the words kept under `name`; those, and whether they are sent, left or
    /// too long. One that is `always` there keeps nothing without a word in it.
    pub(crate) fn typed(
        &mut self,
        ui: &mut Ui,
        name: &str,
        field: &Field<'_>,
        always: bool,
        width: f32,
    ) -> Written {
        let mut text = self.words.get(name).unwrap_or_default().to_owned();
        let typed = field.show(ui, width, &mut text);
        self.arrive(ui, name, field.id);
        match text.is_empty() && always {
            true => self.words.remove(name),
            false => self.words.set(name, text.clone()),
        }
        ui.add_space(8.0);
        Written {
            sent: typed.sent,
            left: typed.left,
            ready: self.free && !typed.too_long,
            too_long: typed.too_long,
            blank: text.trim().is_empty(),
            text,
        }
    }

    /// Draws the field that replaces a text of the page, and what ends it.
    pub(crate) fn edition(&mut self, ui: &mut Ui, of: &Edition<'_>, width: f32) -> Edited {
        self.changed_since(ui, of, width);
        let written = self.typed(ui, of.name, &of.field, false, width);
        // A line of its own is sent without the spaces around it.
        let one_line = of.field.rows == 1;
        let same = match one_line {
            true => written.text.trim() == of.held.trim(),
            false => written.text == of.held,
        };
        let ready = (of.may_be_blank || !written.blank) && (written.ready || same);
        let (cancel, save) = finish(ui, of.field.id, of.saving, ready, width);
        let saves = ready && (save || written.sent);
        // Escape gives up a line; a longer text only while nothing of it would be lost.
        let left = written.left && (one_line || same);
        if cancel || left || same && saves {
            self.words.remove(of.name);
            self.words.remove(of.from);
            return Edited::Left;
        }
        match saves {
            true => Edited::Save(written.text),
            false => Edited::Nothing,
        }
    }

    /// The title of the page, `shown`, with what opens the field that changes it, or that field;
    /// the title to save.
    pub(crate) fn title(
        &mut self,
        ui: &mut Ui,
        id: Id,
        shown: &str,
        of: &Own<'_>,
        width: f32,
    ) -> Option<String> {
        let (name, from) = TITLE;
        if of.edits && self.words.has(name) {
            let edition = Edition {
                name,
                from,
                held: of.held,
                what: "title",
                field: Field {
                    id: self.id(name),
                    name: "Title",
                    hint: "Title",
                    rows: 1,
                    most: LONGEST_TITLE,
                },
                may_be_blank: false,
                saving: of.saving,
            };
            return self.replace(ui, &edition, EDIT_TITLE, width);
        }
        let bold = font(16.0, Weight::SemiBold);
        let color = theme::foreground();
        let own = if of.edits { width - 32.0 } else { width };
        let title = widgets::galley(ui, shown, bold, color, 24.0, own);
        let at = ui.cursor().min;
        let height = title.size().y;
        let said = widgets::selectable_galley(ui, id, at, title, color);
        said.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, shown));
        if of.edits {
            let place =
                Rect::from_min_size(Pos2::new(at.x + width - 24.0, at.y), Vec2::splat(24.0));
            let pencil = icon_button(ui, place, id.with("edit"), "pencil", EDIT_TITLE, true);
            self.come_back(ui, EDIT_TITLE, pencil.id);
            if pencil.clicked() && !held(ui) {
                self.edit(ui, name, from, of.held);
            }
        }
        ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        None
    }

    /// Whether the text of the page is being written.
    pub(crate) fn describes(&self, of: &Own<'_>) -> bool {
        of.edits && self.words.has(DESCRIPTION.0)
    }

    pub(crate) fn describe(&mut self, ui: &Ui, held: &str) {
        let (name, from) = DESCRIPTION;
        self.edit(ui, name, from, held);
    }

    /// The field that changes the text of the page; the text to save.
    pub(crate) fn description(
        &mut self,
        ui: &mut Ui,
        hint: &str,
        of: &Own<'_>,
        width: f32,
    ) -> Option<String> {
        let (name, from) = DESCRIPTION;
        let edition = Edition {
            name,
            from,
            held: of.held,
            what: "description",
            field: Field {
                id: self.id(name),
                name: "Description",
                hint,
                rows: 8,
                most: TEXT,
            },
            may_be_blank: true,
            saving: of.saving,
        };
        let saved = self.replace(ui, &edition, EDIT_DESCRIPTION, width);
        ui.add_space(12.0);
        saved
    }

    /// Draws an edition, and leads back to what is called `back` once it is over; what to save.
    fn replace(&mut self, ui: &mut Ui, of: &Edition<'_>, back: &str, width: f32) -> Option<String> {
        let saved = match self.edition(ui, of, width) {
            Edited::Nothing => return None,
            Edited::Left => None,
            Edited::Save(text) => Some(text),
        };
        self.go_to(ui, back);
        saved
    }

    /// Says that somebody else changed a text since its edition began.
    fn changed_since(&self, ui: &mut Ui, of: &Edition<'_>, width: f32) {
        let from = self.words.get(of.from);
        // A title is sent without the spaces around it.
        if from.is_none_or(|from| from.trim() == of.held.trim()) {
            return;
        }
        let text = format!(
            "The {} was changed on the host since you began. Saving yours replaces it.",
            of.what
        );
        let notice = Notice {
            icon: "triangle-alert",
            color: AMBER,
            text: &text,
            button: None,
        };
        notice.show(ui, of.field.id.with("changed"), width);
        ui.add_space(8.0);
    }
}

/// The two buttons under a text that is being replaced; whether each was pressed.
fn finish(ui: &mut Ui, id: Id, saving: bool, ready: bool, width: f32) -> (bool, bool) {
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
    (pressed[0].now, pressed[1].now)
}

/// The forge has `text`, which replaced one of the page: it goes from `words`, and what was written
/// on meanwhile started from it.
pub(crate) fn replaced(words: &mut Words, name: &str, from: &str, text: &str) {
    words.sent(name, text);
    match words.has(name) {
        true => words.set(from, text.to_owned()),
        false => words.remove(from),
    }
}
