//! The dialogs of a thread group (`ThreadGroupDialog.tsx`): Add to group, Edit group and Ungroup
//! threads.

use std::sync::Arc;

use eframe::egui::{self, Pos2, Rect, Ui, Vec2};
use pluto_core::thread_groups::{NAME_LIMIT, ThreadGroup, group_name};

use crate::app::App;
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::action_editor::input;
use crate::ui::group_icon::IconDraft;
use crate::ui::organize_dialog::{FIELD, Footer, Frame, Part, SPACE, block, choice, footer, label};
use crate::ui::{project_icon, widgets};

/// `sm:max-w-md`, and `sm:w-[34rem]`.
const NARROW: f32 = 448.0;
const WIDE: f32 = 544.0;
const NAME: &str = "group-name";

pub(crate) struct GroupDialog {
    kind: Kind,
    name: String,
    /// The name takes the keyboard when the dialog opens.
    focus: bool,
    /// The server is asked: nothing can be used until it answers.
    busy: bool,
}

enum Kind {
    /// The threads still to add, as they were seen: the server refuses one that changed group
    /// since.
    Add(Vec<Arc<Thread>>),
    Edit(ThreadGroup, Box<IconDraft>),
    Dissolve(ThreadGroup),
}

/// What a dialog asks for.
enum Ask {
    Close,
    /// Puts the threads in this group.
    Join(ThreadGroup),
    /// The form's own button, or Enter.
    Submit,
}

impl GroupDialog {
    fn new(kind: Kind, name: String) -> Self {
        Self {
            kind,
            name,
            focus: true,
            busy: false,
        }
    }

    /// The offered group whose name is typed. Only offered ones count: a typed name does not
    /// reopen a settled group unseen.
    fn named<'a>(&self, groups: &'a [ThreadGroup]) -> Option<&'a ThreadGroup> {
        let name = group_name(&self.name)?.to_lowercase();
        groups
            .iter()
            .find(|group| group.name.to_lowercase() == name)
    }

    /// What the form's button does to the threads: `Some(None)` takes them out of their group.
    /// `None` while what is typed cannot be sent.
    fn target(&self, groups: &[ThreadGroup]) -> Option<Option<ThreadGroup>> {
        let name = group_name(&self.name);
        match &self.kind {
            Kind::Add(_) => {
                let named = self.named(groups).cloned();
                named.or_else(|| Some(ThreadGroup::new(&name?))).map(Some)
            }
            Kind::Edit(group, icon) => Some(Some(group.edited(&name?, icon.chosen()?))),
            Kind::Dissolve(_) => Some(None),
        }
    }

    fn name_field(&mut self, ui: &mut Ui, placeholder: &str) -> bool {
        let line = block(ui, FIELD);
        let field = input(ui, line, NAME, &mut self.name, placeholder, false);
        while self.name.encode_utf16().count() > NAME_LIMIT {
            self.name.pop();
        }
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
    }

    fn draw(&mut self, ui: &mut Ui, groups: &[ThreadGroup], count: usize) -> Option<Ask> {
        let (title, description, width) = match &self.kind {
            Kind::Add(_) => ("Add to group", "", NARROW),
            Kind::Edit(..) => (
                "Edit group",
                "Change the group's name, icon, and color.",
                WIDE,
            ),
            Kind::Dissolve(_) => (
                "Ungroup threads",
                "Threads stay in their current lists.",
                NARROW,
            ),
        };
        let submit = match &self.kind {
            Kind::Add(_) if self.named(groups).is_some() => "Add to group",
            Kind::Add(_) => "Create group",
            Kind::Edit(..) => "Save",
            Kind::Dissolve(_) => "Ungroup threads",
        };
        let frame = Frame {
            title,
            icon: "list-tree",
            description,
            width,
            closes: !self.busy,
        };
        let mut ask = None;
        let closed = frame.show(ui, |ui, part| match part {
            Part::Content => {
                if self.busy {
                    ui.disable();
                }
                if let Some(asked) = self.content(ui, groups, count) {
                    ask = Some(asked);
                }
            }
            Part::Footer(line) => {
                let ready = self.target(groups).is_some() && !self.busy;
                match footer(ui, line, submit, !self.busy, ready) {
                    Some(Footer::Submit) => ask = Some(Ask::Submit),
                    Some(Footer::Cancel) => ask = Some(Ask::Close),
                    None => {}
                }
            }
        });
        if closed { Some(Ask::Close) } else { ask }
    }

    fn content(&mut self, ui: &mut Ui, groups: &[ThreadGroup], count: usize) -> Option<Ask> {
        let shown = group_name(&self.name);
        if let Kind::Dissolve(_) = &self.kind {
            // Its footer is all there is to use.
            let entered = !self.busy && ui.input(|input| input.key_pressed(egui::Key::Enter));
            return entered.then_some(Ask::Submit);
        }
        if let Kind::Edit(..) = &self.kind {
            label(ui, "Name");
            let entered = self.name_field(ui, "");
            block(ui, SPACE);
            if let Kind::Edit(group, icon) = &mut self.kind {
                icon.fields(ui, shown.as_deref().unwrap_or(&group.name), count);
            }
            return entered.then_some(Ask::Submit);
        }
        let entered = self.name_field(ui, "Group name");
        let typed = shown.unwrap_or_default().to_lowercase();
        let matching: Vec<&ThreadGroup> = groups
            .iter()
            .filter(|group| group.name.to_lowercase().contains(&typed))
            .collect();
        if !matching.is_empty() {
            block(ui, 12.0);
        }
        let mut joined = None;
        for group in matching {
            let (row, response) = choice(ui, ("join-group", &group.id), &group.name);
            let icon = Rect::from_min_size(
                Pos2::new(row.left() + 8.0, row.center().y - 8.0),
                Vec2::splat(16.0),
            );
            match group.icon() {
                Some(own) => {
                    project_icon::paint(ui, icon, &crate::ui::sidebar_groups::wearing(own));
                }
                None => crate::ui::lucide::paint(ui, icon, "list-tree", theme::muted_foreground()),
            }
            let name = Rect::from_min_max(
                Pos2::new(row.left() + 32.0, row.top()),
                Pos2::new(row.right() - 8.0, row.bottom()),
            );
            let color = theme::foreground();
            widgets::text_in(ui, name, &group.name, font(14.0, Weight::Regular), color);
            if response.clicked() {
                joined = Some(Ask::Join(group.clone()));
            }
        }
        joined.or(entered.then_some(Ask::Submit))
    }
}

impl App {
    /// "New group…", or "Add to group…" when there is none to join yet.
    pub(crate) fn open_group_dialog(&mut self, threads: Vec<Arc<Thread>>) {
        let dialog = GroupDialog::new(Kind::Add(threads), String::new());
        self.organize.group_dialog = Some(dialog);
    }

    pub(crate) fn open_group_editor(&mut self, group: &ThreadGroup) {
        let icon = Box::new(IconDraft::new(group));
        let dialog = GroupDialog::new(Kind::Edit(group.clone(), icon), group.name.clone());
        self.organize.group_dialog = Some(dialog);
    }

    pub(crate) fn open_group_dissolve(&mut self, group: &ThreadGroup) {
        let dialog = GroupDialog::new(Kind::Dissolve(group.clone()), group.name.clone());
        self.organize.group_dialog = Some(dialog);
    }

    pub(crate) fn group_dialog(&mut self, ui: &mut Ui) {
        let Some(mut dialog) = self.organize.group_dialog.take() else {
            return;
        };
        let (groups, count) = match &dialog.kind {
            Kind::Add(threads) => (self.joinable_groups(threads), 0),
            Kind::Edit(group, _) => {
                let members = self.group_threads(&group.id);
                let shown =
                    |thread: &&Arc<Thread>| thread.archived_at.is_none() && thread.is_listed();
                (Vec::new(), members.iter().filter(shown).count())
            }
            Kind::Dissolve(_) => (Vec::new(), 0),
        };
        let ask = dialog.draw(ui, &groups, count);
        let change = match ask {
            Some(Ask::Close) => return,
            Some(Ask::Join(group)) if !dialog.busy => Some(Some(group)),
            Some(Ask::Submit) if !dialog.busy => dialog.target(&groups),
            _ => None,
        };
        let threads = match (&dialog.kind, &change) {
            (_, None) => Vec::new(),
            (Kind::Add(threads), _) => threads.clone(),
            // Read now: a thread can have joined while the dialog was open.
            (Kind::Edit(group, _) | Kind::Dissolve(group), _) => self.group_threads(&group.id),
        };
        dialog.busy |= change.is_some();
        self.organize.group_dialog = Some(dialog);
        if let Some(group) = change {
            self.set_thread_groups(&threads, group.as_ref(), true);
        }
    }

    /// The server's answers to the dialog's changes, `refused` being the threads that did not
    /// change: the dialog closes, or stays for them alone.
    pub(crate) fn group_dialog_answered(&mut self, refused: &[String]) {
        let Some(dialog) = &mut self.organize.group_dialog else {
            return;
        };
        if refused.is_empty() {
            self.organize.group_dialog = None;
            return;
        }
        dialog.busy = false;
        if let Kind::Add(threads) = &mut dialog.kind {
            threads.retain(|thread| refused.contains(&thread.id));
        }
    }
}
