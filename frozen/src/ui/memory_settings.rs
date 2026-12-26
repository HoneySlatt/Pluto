//! Settings → Personalization (Pluto, not upstream), after the providers'
//! own personalization settings: the custom instructions every chat gets,
//! and what Chat mode remembers about the user across chats.
//!
//! The instructions live in each chat space's `.pluto/instructions.json`
//! (the server's `chatInstructions.ts`), written to the temporary chat
//! space too. The memories live in the chat space's `.pluto/memory.json`
//! (`chatMemory.ts`); chats save and change them with the server's
//! `memory_*` tools, and this page lists them, forgets one or all of them,
//! and turns memory off. Every change is made to the file as it is then
//! (`chat_files`).

use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::chat_files::{
    Change, ChatFile, FileKind, LaggingSpaces, MemoryChange, Unreadable, new_memory_id,
};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::settings::{
    Control, Row, RowAction, Section, card_border, card_fill, relative_time_label,
};
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{self, Toast};
use crate::ui::widgets;

/// Index of the Memory page: past `PAGES` and the Project page.
pub const MEMORY_PAGE: usize = 11;
/// The instruction fields: key, title, description.
const INSTRUCTION_FIELDS: [(&str, &str, &str); 2] = [
    (
        "about",
        "About you",
        "What chats should know about you: your name, your work, what you're into.",
    ),
    (
        "style",
        "How chats should respond",
        "Tone, length, format, language: how you like answers.",
    ),
];
const START_OVER: &str = "Start over";
const START_OVER_HELP: &str =
    "Start over keeps a copy of what the file holds beside it, then makes a new one.";
/// "Delete all"'s confirmation command: handled here, never dispatched.
pub(crate) const CLEAR_COMMAND: &str = "pluto.memory.clear";

/// What is said while a new chat space waits for the instructions.
const NOT_SHARED: &str = "New chats here do not have your custom instructions yet";

/// Whose memory a memory is: the chat space's, or a chat project's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MemoryScope {
    Main,
    Project(String),
}

/// A memory open in the editor: whose, its id, the text, and whether the
/// editor takes the focus.
pub(crate) struct MemoryEdit {
    scope: MemoryScope,
    id: String,
    /// It is not saved yet.
    new: bool,
    text: String,
    focus: bool,
}

/// A memory that could not be saved, as it was written.
struct UnsavedMemory {
    scope: MemoryScope,
    id: String,
    text: String,
}

#[derive(Default)]
pub(crate) struct MemorySettings {
    pub(crate) editing: Option<MemoryEdit>,
    /// Each waits on the page of its memory until it is saved or forgotten,
    /// the newest last.
    unsaved: Vec<UnsavedMemory>,
    /// The instructions (`about`, `style`) that differ from the saved ones,
    /// as edited.
    drafts: [Option<String>; 2],
    lagging: LaggingSpaces,
    /// Chat spaces, by their folder, that wait for the instructions to be
    /// read, to have them too.
    sharing: Vec<String>,
    /// The instructions were read for them: not again on its own, whatever
    /// came of it, before the connection is back.
    shared: bool,
}

/// An instructions file's fields; empty when it lacks them.
fn instructions(file: &Value) -> [String; 2] {
    INSTRUCTION_FIELDS.map(|(key, ..)| file[key].as_str().unwrap_or_default().to_owned())
}

fn note(id: &str, title: &str, description: &str) -> Row {
    Row {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        status: None,
        layers: false,
        reset: false,
        control: Control::None,
    }
}

fn section(title: &str, rows: Vec<Row>) -> Section {
    Section {
        title: title.into(),
        project: None,
        unavailable: None,
        rows,
    }
}

/// What the user asks of a file that could not be read.
pub(crate) enum Repair {
    ReadAgain,
    StartOver,
}

/// A card in place of what could not be read, from its corner `at`: why,
/// "Try again", and "Start over" when the file is damaged. Returns its bottom,
/// and what was clicked.
pub(crate) fn unread_card(
    ui: &mut Ui,
    at: Pos2,
    width: f32,
    title: &str,
    error: &Unreadable,
) -> (f32, Option<Repair>) {
    use crate::ui::action_editor::{Kind, footer_button, footer_rect};
    let explained = match error {
        Unreadable::Damaged(why) => format!("{why} {START_OVER_HELP}"),
        error => error.reason().to_owned(),
    };
    let small = font(12.0, Weight::Regular);
    let color = theme::muted_foreground();
    let why = widgets::galley(ui, &explained, small, color, 16.0, width - 32.0);
    let height = 16.0 + 20.0 + 4.0 + why.size().y + 12.0 + 32.0 + 16.0;
    let card = Rect::from_min_size(at, Vec2::new(width, height));
    ui.painter().rect(
        card,
        CornerRadius::same(14),
        card_fill(),
        Stroke::new(1.0, card_border()),
        StrokeKind::Inside,
    );
    let left = card.left() + 16.0;
    let line = Rect::from_min_size(
        Pos2::new(left, card.top() + 16.0),
        Vec2::new(width - 32.0, 20.0),
    );
    let bold = font(14.0, Weight::Medium);
    widgets::text_in(ui, line, title, bold, theme::foreground());
    ui.painter()
        .galley(Pos2::new(left, line.bottom() + 4.0), why, color);
    // Several cards may be on one page, each with its buttons.
    let ui = ui.new_child(egui::UiBuilder::new().id_salt(title).max_rect(card));
    let top = card.bottom() - 48.0;
    let mut clicked = None;
    let again = footer_rect(&ui, card.right() - 16.0, top, "Try again");
    if footer_button(&ui, again, "Try again", Kind::Outline) {
        clicked = Some(Repair::ReadAgain);
    }
    if matches!(error, Unreadable::Damaged(_)) {
        let over = footer_rect(&ui, again.left() - 8.0, top, START_OVER);
        if footer_button(&ui, over, START_OVER, Kind::Destructive) {
            clicked = Some(Repair::StartOver);
        }
    }
    (card.bottom(), clicked)
}

impl App {
    /// The chat space's file of `kind`, once the space exists.
    fn chats_file(&self, kind: FileKind) -> Option<ChatFile> {
        let chats = self.chats_project()?;
        Some(ChatFile::new(kind, chats.workspace_root))
    }

    /// Reads the chat space's memories and instructions, once it exists.
    pub(crate) fn request_memory(&mut self) {
        for kind in [FileKind::Memory, FileKind::Instructions] {
            if let Some(file) = self.chats_file(kind) {
                self.read_chat_file(&file);
            }
        }
    }

    /// The saved instructions, once read, or why they could not be.
    fn saved_instructions(&self) -> Option<Result<[String; 2], Unreadable>> {
        let file = self.chats_file(FileKind::Instructions)?;
        Some(match self.chat_files.shown(&file)? {
            Ok(held) => Ok(instructions(&held)),
            Err(error) => Err(error.clone()),
        })
    }

    /// Saves the instructions that were edited.
    fn save_instructions(&mut self) {
        let drafts = std::mem::take(&mut self.memory.drafts);
        self.give_instructions(drafts.map(|text| text.map(|text| text.trim().to_owned())));
    }

    /// Writes the texts that were `edited` in every chat space, and in those
    /// that refused the last ones what they lack.
    fn give_instructions(&mut self, edited: [Option<String>; 2]) {
        let roots: Vec<String> = self
            .state
            .projects
            .iter()
            .filter(|p| self.is_chats(p))
            .map(|p| p.workspace_root.clone())
            .collect();
        for (root, change) in self.memory.lagging.changes(roots, edited) {
            self.change_chat_file(&root, change);
        }
    }

    /// Instructions that `file` could not take: those of the chat space are
    /// back in their fields, and Save sends the others what they lack.
    pub(crate) fn instructions_unsaved(&mut self, file: &ChatFile, texts: [Option<String>; 2]) {
        if self.chats_file(FileKind::Instructions).as_ref() == Some(file) {
            for (draft, text) in self.memory.drafts.iter_mut().zip(texts) {
                // What was typed since is newer.
                *draft = draft.take().or(text);
            }
            return;
        }
        self.memory.lagging.refused(&file.root, texts);
    }

    /// Copies the chat space's instructions to another chat space (the
    /// temporary one, a project) whose profile was just written.
    pub(crate) fn share_instructions(&mut self, target: &str) {
        let Some(file) = self.chats_file(FileKind::Instructions) else {
            return;
        };
        if !self.memory.sharing.iter().any(|root| root == target) {
            self.memory.sharing.push(target.to_owned());
        }
        self.memory.shared = self.connected();
        self.read_chat_file(&file);
    }

    /// The connection is gone: the chat spaces that wait for the instructions
    /// have them once it is back.
    pub(crate) fn shared_instructions_lost(&mut self) {
        self.memory.shared = false;
        if !self.memory.sharing.is_empty() {
            let toast = Toast::new(toasts::Kind::Warning, NOT_SHARED);
            let how = "The connection dropped. They will have them once it is back.";
            self.toasts.add_once(toast.description(how));
        }
    }

    /// Reads the instructions again for the chat spaces that still wait for
    /// them, once the connection is back.
    pub(crate) fn poll_shared_instructions(&mut self) {
        if self.memory.sharing.is_empty() || self.memory.shared || !self.connected() {
            return;
        }
        if let Some(file) = self.chats_file(FileKind::Instructions) {
            self.memory.shared = true;
            self.read_chat_file(&file);
        }
    }

    /// The instructions `file` was read or written, or could not be: the chat
    /// spaces that wait for the chat space's have them.
    pub(crate) fn instructions_read(&mut self, file: &ChatFile) {
        if self.memory.sharing.is_empty()
            || self.chats_file(FileKind::Instructions).as_ref() != Some(file)
        {
            return;
        }
        let [about, style] = match self.chat_files.shown(file) {
            None => return,
            Some(Ok(held)) => {
                INSTRUCTION_FIELDS.map(|(key, ..)| held[key].as_str().map(str::to_owned))
            }
            // They wait for the page, whose opening reads the file again.
            Some(Err(error)) => {
                let reason = error.reason();
                let how = format!("{reason} Open Settings, Personalization to try again.");
                let toast = Toast::new(toasts::Kind::Warning, NOT_SHARED);
                self.toasts.add_once(toast.description(how));
                return;
            }
        };
        let sharing = std::mem::take(&mut self.memory.sharing);
        if about.is_none() && style.is_none() {
            return;
        }
        for root in sharing {
            let (about, style) = (about.clone(), style.clone());
            self.change_chat_file(&root, Change::Instructions { about, style });
        }
    }

    /// "Custom instructions": a card with the two instruction fields and
    /// Save, from `top`. Returns where the next section starts.
    pub(crate) fn instructions_card(
        &mut self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        width: f32,
    ) -> f32 {
        let Some(saved) = self.saved_instructions() else {
            return top;
        };
        widgets::text_in(
            ui,
            Rect::from_min_size(Pos2::new(left + 16.0, top), Vec2::new(width - 32.0, 28.0)),
            "Custom instructions",
            font(14.0, Weight::Regular),
            theme::alpha(theme::foreground(), 0.7),
        );
        let saved = match saved {
            Ok(saved) => saved,
            Err(error) => {
                let at = Pos2::new(left, top + 38.0);
                let title = "Could not read your instructions";
                let (bottom, clicked) = unread_card(ui, at, width, title, &error);
                match (clicked, self.chats_file(FileKind::Instructions)) {
                    (Some(Repair::ReadAgain), _) => self.request_memory(),
                    (Some(Repair::StartOver), Some(file)) => self.start_chat_file_over(&file, None),
                    _ => {}
                }
                return bottom + 32.0;
            }
        };
        let field_height = 4.0 * 20.0 + 16.0;
        // A field's title and the lines of its description, then what holds the text.
        let descriptions = INSTRUCTION_FIELDS.map(|(_, _, description)| {
            let small = font(12.0, Weight::Regular);
            let color = theme::muted_foreground();
            widgets::galley(ui, description, small, color, 16.0, width - 32.0)
        });
        let above = descriptions
            .each_ref()
            .map(|d| 20.0 + 2.0 + d.size().y + 8.0);
        let blocks = above.map(|above| above + field_height + 16.0);
        let height = 16.0 + blocks.iter().sum::<f32>() + 32.0 + 16.0;
        let card = Rect::from_min_size(Pos2::new(left, top + 38.0), Vec2::new(width, height));
        ui.painter().rect(
            card,
            CornerRadius::same(14),
            card_fill(),
            Stroke::new(1.0, card_border()),
            StrokeKind::Inside,
        );
        let mut y = card.top() + 16.0;
        for (index, (key, title, _)) in INSTRUCTION_FIELDS.into_iter().enumerate() {
            let x = card.left() + 16.0;
            widgets::text_in(
                ui,
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(width - 32.0, 20.0)),
                title,
                font(14.0, Weight::Medium),
                theme::foreground(),
            );
            ui.painter().galley(
                Pos2::new(x, (y + 21.0).round()),
                descriptions[index].clone(),
                theme::muted_foreground(),
            );
            let field = Rect::from_min_size(
                Pos2::new(x, y + above[index]),
                Vec2::new(width - 32.0, field_height),
            );
            ui.painter().rect(
                field,
                CornerRadius::same(8),
                theme::control_surface(),
                Stroke::new(1.0, theme::input()),
                StrokeKind::Inside,
            );
            let inner = field.shrink2(Vec2::new(10.0, 8.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            child.set_clip_rect(inner.intersect(ui.clip_rect()));
            let draft = &mut self.memory.drafts[index];
            let mut text = draft.take().unwrap_or_else(|| saved[index].clone());
            egui::ScrollArea::vertical()
                .id_salt(("instructions", key))
                .max_height(inner.height())
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .id_salt(("instructions-edit", key))
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .font(font(14.0, Weight::Regular))
                            .text_color(theme::foreground())
                            .desired_width(inner.width())
                            .desired_rows(4),
                    );
                    widgets::name_field(&response, title);
                });
            // Only what differs is the user's: the rest follows the file.
            *draft = (text != saved[index]).then_some(text);
            y += blocks[index];
        }
        // `Button size="sm"`, enabled once something changed.
        let differs = |(draft, saved): (&Option<String>, &String)| {
            draft.as_ref().is_some_and(|text| text.trim() != saved)
        };
        let changed =
            !self.memory.lagging.is_empty() || self.memory.drafts.iter().zip(&saved).any(differs);
        let label = "Save";
        let label_font = font(14.0, Weight::Medium);
        let button_width = widgets::text_width(ui, label, label_font.clone()).ceil() + 24.0;
        let button = Rect::from_min_size(
            Pos2::new(
                card.right() - 16.0 - button_width,
                card.bottom() - 16.0 - 32.0,
            ),
            Vec2::new(button_width, 32.0),
        );
        let response = ui.interact(button, ui.id().with("instructions-save"), Sense::click());
        widgets::name_button(&response, "Save the instructions");
        let fill = if !changed {
            theme::alpha(theme::primary(), 0.5)
        } else if response.hovered() {
            theme::alpha(theme::primary(), 0.9)
        } else {
            theme::primary()
        };
        ui.painter()
            .rect_filled(button, CornerRadius::same(8), fill);
        widgets::text_in(
            ui,
            Rect::from_min_max(button.min + Vec2::new(12.0, 0.0), button.max),
            label,
            label_font,
            theme::primary_foreground(),
        );
        if changed && response.clicked() {
            self.save_instructions();
        }
        self.damaged_spaces_card(ui, Pos2::new(left, card.bottom()), width, saved) + 32.0
    }

    /// Under the instructions, from `at`: the other chat spaces that could not
    /// take them because their copy is damaged. "Start over" gives them what is
    /// `saved`. Returns its bottom, `at` when there are none.
    fn damaged_spaces_card(
        &mut self,
        ui: &mut Ui,
        at: Pos2,
        width: f32,
        saved: [String; 2],
    ) -> f32 {
        let lagging = self.memory.lagging.roots();
        let files = lagging.map(|root| ChatFile::new(FileKind::Instructions, root));
        let damaged: Vec<ChatFile> = files.filter(|file| self.chat_files.damaged(file)).collect();
        let shown = damaged.first().and_then(|file| self.chat_files.shown(file));
        let Some(Err(error)) = shown else {
            return at.y;
        };
        let error = error.clone();
        let title = "Some chats could not take your instructions";
        let (bottom, clicked) = unread_card(ui, at + Vec2::new(0.0, 16.0), width, title, &error);
        match clicked {
            Some(Repair::ReadAgain) => self.give_instructions([None, None]),
            Some(Repair::StartOver) => {
                for file in damaged {
                    self.memory.lagging.caught_up(&file.root);
                    let [about, style] = saved.clone().map(Some);
                    let given = Change::Instructions { about, style };
                    self.start_chat_file_over(&file, Some(given));
                }
            }
            None => {}
        }
        bottom
    }

    /// The page: the memory switch and Delete all, then the saved
    /// memories, newest first.
    pub(crate) fn memory_sections(&self) -> Vec<Section> {
        let file = self.chats_file(FileKind::Memory);
        let shown = file.as_ref().and_then(|file| self.chat_files.shown(file));
        let unsaved: Vec<Row> = self
            .unsaved_memories(&MemoryScope::Main)
            .map(|(id, text)| Row {
                control: Control::OutlineXs {
                    label: "Edit",
                    icon: "pencil",
                },
                ..note(&format!("memory:{id}"), "Not saved", text)
            })
            .collect();
        let memory = match shown {
            None if file.is_none() => {
                return vec![section(
                    "Memory",
                    vec![note(
                        "memory-status",
                        "No chats yet",
                        "Memory belongs to Chat mode: what your chats save about you will appear here.",
                    )],
                )];
            }
            None => {
                return vec![section(
                    "Memory",
                    vec![note(
                        "memory-status",
                        "Loading memories",
                        "Reading the chat space.",
                    )],
                )];
            }
            Some(Err(error)) => {
                let title = "Could not read the memories";
                let mut rows = vec![Row {
                    control: Control::OutlineXs {
                        label: "Try again",
                        icon: "rotate-cw",
                    },
                    ..note("memory-retry", title, error.reason())
                }];
                if matches!(error, Unreadable::Damaged(_)) {
                    rows.push(Row {
                        control: Control::OutlineXs {
                            label: START_OVER,
                            icon: "rotate-ccw",
                        },
                        ..note(
                            "memory-start-over",
                            "Start the memories over",
                            START_OVER_HELP,
                        )
                    });
                }
                let mut sections = vec![section("Memory", rows)];
                if !unsaved.is_empty() {
                    sections.push(section("Waiting to be saved", unsaved));
                }
                return sections;
            }
            Some(Ok(memory)) => memory,
        };
        let entries: Vec<&Value> = memory["memories"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| {
                let id = entry["id"].as_str().unwrap_or_default();
                self.unsaved_memory(&MemoryScope::Main, id).is_none()
            })
            .collect();
        let none = entries.is_empty() && unsaved.is_empty();
        let mut settings = vec![Row {
            id: "memory-enabled".into(),
            title: "Use memory".into(),
            description: "Chats remember what you share about yourself and use it in later \
                          conversations. You can also ask a chat to remember, correct or forget \
                          something."
                .into(),
            status: None,
            layers: false,
            reset: false,
            control: Control::Switch(memory["enabled"] != false),
        }];
        // The server's `ChatMemoryReactor` reads finished chats for memories.
        if memory["enabled"] != false {
            settings.push(Row {
                id: "memory-auto".into(),
                title: "Learn from chats".into(),
                description: "After a chat goes quiet, Pluto updates your memories with what it \
                              taught about you, using your text generation model."
                    .into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Switch(memory["auto"] != false),
            });
            settings.push(Row {
                id: "memory-add".into(),
                title: "Add a memory".into(),
                description: "Write something your chats should know about you.".into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::OutlineXs {
                    label: "Add",
                    icon: "plus",
                },
            });
        }
        if !none {
            settings.push(Row {
                id: "memory-clear".into(),
                title: "Delete all memories".into(),
                description: "Forget everything your chats saved.".into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Destructive {
                    label: "Delete all",
                    icon: "trash-2",
                },
            });
        }
        let saved = if none {
            vec![note(
                "memory-none",
                "No saved memories",
                "Tell a chat to remember something, or share what it should know about you.",
            )]
        } else {
            let saved = entries.iter().rev().map(|entry| {
                let created = entry["createdAt"].as_str().unwrap_or_default();
                let updated = entry["updatedAt"].as_str().unwrap_or(created);
                let verb = if updated == created {
                    "Saved"
                } else {
                    "Updated"
                };
                Row {
                    id: format!("memory:{}", entry["id"].as_str().unwrap_or_default()),
                    title: format!("{verb} {}", relative_time_label(updated, self.now)),
                    description: entry["text"].as_str().unwrap_or_default().to_owned(),
                    status: None,
                    layers: false,
                    reset: false,
                    control: Control::OutlineXs {
                        label: "Edit",
                        icon: "pencil",
                    },
                }
            });
            unsaved.into_iter().chain(saved).collect()
        };
        vec![
            section("Memory", settings),
            section("Saved memories", saved),
        ]
    }

    pub(crate) fn apply_memory(&mut self, id: &str, action: RowAction) {
        match action {
            RowAction::Toggle(on) if id == "memory-enabled" => {
                self.change_memory(&MemoryScope::Main, MemoryChange::Enabled(on));
            }
            RowAction::Toggle(on) if id == "memory-auto" => {
                self.change_memory(&MemoryScope::Main, MemoryChange::Learn(on));
            }
            RowAction::Click if id == "memory-retry" => self.request_memory(),
            RowAction::Click if id == "memory-start-over" => {
                if let Some(file) = self.chats_file(FileKind::Memory) {
                    self.start_chat_file_over(&file, None);
                }
            }
            RowAction::Click if id == "memory-add" => {
                self.edit_memory(MemoryScope::Main, "", "");
            }
            RowAction::Click if id == "memory-clear" => {
                self.confirm = Some(Confirm {
                    title: "Delete all memories?".into(),
                    message: "Your chats will forget everything they saved about you. This \
                              cannot be undone."
                        .into(),
                    confirm_label: "Delete all",
                    command: json!({"type": CLEAR_COMMAND}),
                    more: Vec::new(),
                });
            }
            RowAction::Click => {
                if let Some(memory_id) = id.strip_prefix("memory:") {
                    let Some(text) = self.memory_text(&MemoryScope::Main, memory_id) else {
                        return;
                    };
                    self.edit_memory(MemoryScope::Main, memory_id, &text);
                }
            }
            _ => {}
        }
    }

    /// The memories of `scope` that could not be saved, id and text, the
    /// newest first.
    pub(crate) fn unsaved_memories(
        &self,
        scope: &MemoryScope,
    ) -> impl Iterator<Item = (&str, &str)> {
        let unsaved = self.memory.unsaved.iter().rev();
        unsaved
            .filter(move |memory| memory.scope == *scope)
            .map(|memory| (memory.id.as_str(), memory.text.as_str()))
    }

    /// The text of the memory `id`, if it could not be saved.
    pub(crate) fn unsaved_memory(&self, scope: &MemoryScope, id: &str) -> Option<&str> {
        let mut unsaved = self.unsaved_memories(scope);
        unsaved
            .find(|(other, _)| *other == id)
            .map(|(_, text)| text)
    }

    /// The text of the memory `id`, as it shows.
    fn memory_text(&self, scope: &MemoryScope, id: &str) -> Option<String> {
        if let Some(text) = self.unsaved_memory(scope, id) {
            return Some(text.to_owned());
        }
        let file = self.memory_file(scope)?;
        let memory = self.chat_files.shown(&file)?.ok()?;
        let mut entries = memory["memories"].as_array()?.iter();
        let entry = entries.find(|entry| entry["id"] == id)?;
        Some(entry["text"].as_str().unwrap_or_default().to_owned())
    }

    /// Opens a memory in the editor, a new one without an id.
    pub(crate) fn edit_memory(&mut self, scope: MemoryScope, id: &str, text: &str) {
        let new = id.is_empty();
        self.memory.editing = Some(MemoryEdit {
            scope,
            // Its own from now on: a save that has to be tried again adds it once.
            id: if new { new_memory_id() } else { id.to_owned() },
            new,
            text: text.to_owned(),
            focus: true,
        });
    }

    /// The memory `id` of `file` could not be saved: what was written waits on
    /// its page, which is returned to be named.
    pub(crate) fn memory_unsaved(
        &mut self,
        file: &ChatFile,
        id: String,
        text: String,
    ) -> Option<String> {
        let main = self.chats_project();
        let (scope, page) = if main.is_some_and(|chats| chats.workspace_root == file.root) {
            (MemoryScope::Main, "Settings, Personalization".to_owned())
        } else {
            let mut projects = self.state.projects.iter();
            let project = projects.find(|project| project.workspace_root == file.root)?;
            let page = format!("the project \"{}\"", project.title);
            (MemoryScope::Project(project.id.clone()), page)
        };
        self.forget_unsaved(&scope, &id);
        self.memory.unsaved.push(UnsavedMemory { scope, id, text });
        Some(page)
    }

    fn forget_unsaved(&mut self, scope: &MemoryScope, id: &str) {
        let unsaved = &mut self.memory.unsaved;
        unsaved.retain(|memory| (&memory.scope, memory.id.as_str()) != (scope, id));
    }

    fn memory_file(&self, scope: &MemoryScope) -> Option<ChatFile> {
        match scope {
            MemoryScope::Main => self.chats_file(FileKind::Memory),
            MemoryScope::Project(id) => {
                let project = self.state.project(id)?;
                Some(ChatFile::new(FileKind::Memory, &project.workspace_root))
            }
        }
    }

    pub(crate) fn change_memory(&mut self, scope: &MemoryScope, change: MemoryChange) {
        let Some(file) = self.memory_file(scope) else {
            return;
        };
        // What waited to be saved again is replaced, or not wanted any more.
        match &change {
            MemoryChange::Set { id, .. } | MemoryChange::Forget { id } => {
                self.forget_unsaved(scope, id);
            }
            MemoryChange::Clear => self.memory.unsaved.retain(|memory| memory.scope != *scope),
            MemoryChange::Enabled(_) | MemoryChange::Learn(_) => {}
        }
        self.change_chat_file(&file.root, Change::Memory(change));
    }

    /// The memory editor: the text, Delete, Cancel and Save.
    pub(crate) fn memory_edit_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(edit) = &mut self.memory.editing else {
            return;
        };
        let mut decision: Option<Option<String>> = None;
        let mut close = false;
        let dialog = Rect::from_center_size(screen.center(), Vec2::new(560.0, 290.0));
        let focus = std::mem::take(&mut edit.focus);
        egui::Area::new(ui.id().with("memory-edit-dialog"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                let (backdrop, response) = widgets::dialog_backdrop(ui, screen.size());
                ui.painter().rect_filled(
                    backdrop,
                    0.0,
                    theme::alpha(theme::background(), 200.0 / 255.0),
                );
                if response.clicked() && !ui.rect_contains_pointer(dialog) {
                    close = true;
                }
                ui.painter().rect(
                    dialog,
                    CornerRadius::same(18),
                    theme::shade(12),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                let left = dialog.left() + 25.0;
                widgets::text(
                    ui,
                    Pos2::new(left, dialog.top() + 25.0),
                    if edit.new {
                        "Add memory"
                    } else {
                        "Edit memory"
                    },
                    font(20.0, Weight::SemiBold),
                    theme::foreground(),
                    20.0,
                );
                let field = Rect::from_min_size(
                    Pos2::new(left, dialog.top() + 64.0),
                    Vec2::new(dialog.width() - 50.0, 140.0),
                );
                let response = crate::ui::action_editor::input(
                    ui,
                    field,
                    "memory-edit-text",
                    &mut edit.text,
                    "What to remember",
                    true,
                );
                if focus {
                    response.request_focus();
                }
                use crate::ui::action_editor::{Kind, footer_button, footer_rect};
                let top = dialog.bottom() - 25.0 - 32.0;
                let save = footer_rect(ui, dialog.right() - 25.0, top, "Save");
                let cancel = footer_rect(ui, save.left() - 8.0, top, "Cancel");
                let delete = footer_rect(
                    ui,
                    left + widgets::text_width(ui, "Forget", font(14.0, Weight::Medium)) + 24.0,
                    top,
                    "Forget",
                );
                if footer_button(ui, save, "Save", Kind::Primary) {
                    decision = Some(Some(edit.text.trim().to_owned()));
                }
                if footer_button(ui, cancel, "Cancel", Kind::Outline)
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
                if !edit.new && footer_button(ui, delete, "Forget", Kind::Destructive) {
                    decision = Some(None);
                }
            });
        if close {
            self.memory.editing = None;
            return;
        }
        let Some(decision) = decision else {
            return;
        };
        let Some(edit) = self.memory.editing.take() else {
            return;
        };
        match decision {
            Some(text) if text.is_empty() => {
                self.notify(
                    toasts::Kind::Warning,
                    "A memory needs some text; use Forget to remove it",
                );
                self.memory.editing = Some(edit);
            }
            Some(text) => {
                self.change_memory(&edit.scope, MemoryChange::Set { id: edit.id, text });
            }
            None => self.change_memory(&edit.scope, MemoryChange::Forget { id: edit.id }),
        }
    }

    /// "Delete all", once confirmed.
    pub(crate) fn clear_memories(&mut self) {
        self.change_memory(&MemoryScope::Main, MemoryChange::Clear);
    }
}
