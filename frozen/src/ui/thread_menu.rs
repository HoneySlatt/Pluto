//! Per-thread actions (`threadActionMenu.logic.ts`, `useThreadActions.ts`):
//! the sidebar context menu, inline rename and the delete confirmation.
//! Project settings are not ported yet.
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, Galley, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, WidgetType,
};
use pluto_core::thread_groups::{self, ThreadGroup};
use pluto_core::{snooze_presets, thread_tags};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{Project, Thread, command};
use crate::snooze::Preset;
use crate::theme::{self, Weight, font};
use crate::ui::context_menu::{self, Item};
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;

/// A pending destructive confirmation (`dialogs.confirm`).
pub struct Confirm {
    pub title: String,
    pub message: String,
    pub confirm_label: &'static str,
    pub command: Value,
    /// Further commands sent with `command` (bulk actions).
    pub more: Vec<Value>,
}

/// The height of a line of a confirmation's message.
const MESSAGE_LINE: f32 = 20.0;

/// The `message` of a confirmation in `place`, where it scrolls when it is longer, the keys that do
/// nothing else in the dialog included. It starts from its first line each time the dialog opens.
pub(super) fn confirm_message(ui: &mut Ui, place: Rect, message: Arc<Galley>) {
    let (page, whole) = (place.height() - MESSAGE_LINE, message.size().y);
    let moves = [
        (Key::ArrowUp, 2.0 * MESSAGE_LINE),
        (Key::ArrowDown, -2.0 * MESSAGE_LINE),
        (Key::PageUp, page),
        (Key::PageDown, -page),
        (Key::Home, whole),
        (Key::End, -whole),
    ];
    let mut area = egui::ScrollArea::vertical().id_salt("confirm-message");
    let layer = ui.layer_id();
    if !ui.memory(|memory| memory.areas().visible_last_frame(&layer)) {
        area = area.vertical_scroll_offset(0.0);
    }
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
    area.auto_shrink(false).show(&mut ui, |ui| {
        for (key, by) in moves {
            if ui.input(|i| i.key_pressed(key)) {
                let at_once = egui::style::ScrollAnimation::none();
                ui.scroll_with_delta_animation(Vec2::new(0.0, by), at_once);
            }
        }
        let (text, response) = ui.allocate_exact_size(message.size(), Sense::hover());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, message.text())
        });
        ui.painter()
            .galley(text.min, message, theme::muted_foreground());
    });
}

/// An item with an icon of the whole Lucide set, painted as a project's icon is: the interface's
/// own set lacks those of groups and tags.
pub(crate) fn lucide_item(id: &str, label: impl Into<String>, icon: &str) -> Item {
    Item::new(id, label).project(Project {
        project_icon: Some(json!({"kind": "lucide", "name": icon, "color": "gray"})),
        ..Project::default()
    })
}

/// A snooze menu's rows: the options, then the dialog for another time.
pub(crate) fn snooze_items(presets: &[Preset]) -> Vec<Item> {
    let mut items: Vec<Item> = presets
        .iter()
        .map(|preset| {
            let label = match preset.when.as_str() {
                "" => preset.label.clone(),
                when => format!("{} ({when})", preset.label),
            };
            Item::new(format!("snooze:{}", preset.id), label)
        })
        .collect();
    items.push(Item::new("snooze:custom", "Custom…").separated());
    items
}

impl App {
    /// Opens the context menu for `thread` at the pointer.
    pub(crate) fn open_thread_menu(&mut self, thread_id: &str, at: Pos2) {
        self.open_menu = None;
        self.open_snooze_menu();
        self.thread_menu = Some((thread_id.to_owned(), context_menu::State::new(at)));
    }

    pub(crate) fn start_rename(&mut self, thread: &Thread) {
        self.renaming = Some((thread.id.clone(), thread.title.clone()));
        self.rename_focus = true;
    }

    /// Whether the server advertises an environment capability.
    pub(crate) fn capability(&self, name: &str) -> bool {
        self.state.config["environment"]["capabilities"][name] == true
    }

    /// Works out this server's snooze options for the menu that opens. They stay as they are until
    /// another one does: what is chosen is what was read.
    pub(crate) fn open_snooze_menu(&mut self) {
        let now = self.now.with_timezone(&chrono::Local);
        self.organize.snooze_menu = crate::snooze::presets(&self.state.config, now);
    }

    /// Whether `thread` can be snoozed on this server now. One with snooze options also takes a
    /// thread whose question waits; one from before them refuses it.
    pub(crate) fn can_snooze(&self, thread: &Thread) -> bool {
        self.capability("threadSnooze")
            && crate::snooze::can_snooze(thread, self.now)
            && (!thread.has_pending_user_input || snooze_presets::supported(&self.state.config))
    }

    /// `buildGroupMenuItems` and, since T3 has no way to tag a thread, Pluto's own Tags…: for one
    /// thread's menu, or for the selection's.
    pub(crate) fn organize_items(&self, threads: &[Arc<Thread>]) -> Vec<Item> {
        let mut items = Vec::new();
        if thread_groups::enabled(&self.state.config) {
            let grouped = threads.iter().any(|thread| thread.group.is_some());
            let verb = if grouped {
                "Move to group"
            } else {
                "Add to group"
            };
            let groups = self.joinable_groups(threads);
            items.push(if groups.is_empty() {
                lucide_item("group", format!("{verb}…"), "list-tree")
            } else {
                let mut children: Vec<Item> = groups
                    .iter()
                    .map(|group| Item::new(format!("group:{}", group.id), &group.name))
                    .collect();
                children.push(Item::new("group", "New group…").separated());
                Item {
                    children,
                    ..lucide_item("groups", verb, "list-tree")
                }
            });
            if grouped {
                items.push(lucide_item("ungroup", "Remove from group", "ungroup"));
            }
        }
        if thread_tags::supported(&self.state.config) {
            items.push(lucide_item("tags", "Tags…", "tag"));
        }
        items
    }

    /// The groups that `threads` can join: those that do not hold them all already.
    pub(crate) fn joinable_groups(&self, threads: &[Arc<Thread>]) -> Vec<ThreadGroup> {
        let holds_all = |group: &ThreadGroup| {
            let of = |thread: &Arc<Thread>| thread.group.as_ref().map(|group| group.id.clone());
            threads
                .iter()
                .all(|thread| of(thread).as_ref() == Some(&group.id))
        };
        let mut groups = thread_groups::joinable(self.state.threads.iter().map(Arc::as_ref));
        groups.retain(|group| !holds_all(group));
        groups
    }

    /// Runs one of [`Self::organize_items`] on `threads`; false for another menu item.
    pub(crate) fn organize_clicked(&mut self, clicked: &str, threads: &[Arc<Thread>]) -> bool {
        if let Some(id) = clicked.strip_prefix("group:") {
            // Read again: a group can change while the menu is open.
            let groups = self.joinable_groups(threads);
            if let Some(group) = groups.iter().find(|group| group.id == id) {
                self.set_thread_groups(threads, Some(group), false);
            }
            return true;
        }
        match clicked {
            "group" => self.open_group_dialog(threads.to_vec()),
            "ungroup" => {
                let grouped = threads.iter().filter(|thread| thread.group.is_some());
                self.set_thread_groups(&grouped.cloned().collect::<Vec<_>>(), None, false);
            }
            "tags" => self.open_tags_dialog(threads),
            _ => return false,
        }
        true
    }

    /// `buildThreadActionMenuItems` for a sidebar row.
    fn thread_menu_items(&self, thread: &Arc<Thread>) -> Vec<Item> {
        // Pluto: a chat is pinned when any of its versions is.
        let pinned = if self.is_chat_thread(thread) {
            self.chat_pinned(&thread.id)
        } else {
            thread.pinned_at.is_some()
        };
        let settled = thread.settled_override.as_deref() == Some("settled");
        let snoozed = crate::snooze::effective_snoozed(thread, self.now);
        let mut items = Vec::new();
        if let Some(branch) = &thread.branch {
            items.push(
                Item::new("new-thread-on-branch", format!("New thread on {branch}"))
                    .icon("message-square-plus"),
            );
        }
        // Pluto: a design session beside a code thread (`design_home`).
        if !self.is_chat_thread(thread) {
            items.push(Item::new("new-design-session", "New design session").icon("palette"));
        }
        if self.capability("threadPinning") {
            items.push(if pinned {
                Item::new("unpin", "Unpin thread").icon("pin-off")
            } else {
                Item::new("pin", "Pin thread").icon("pin")
            });
        }
        if self.capability("threadSettlement") {
            items.push(if settled {
                Item::new("unsettle", "Un-settle thread").icon("circle-check")
            } else {
                Item::new("settle", "Settle thread").icon("circle-check")
            });
        }
        if self.capability("threadSnooze") {
            items.push(if snoozed {
                Item::new("unsnooze", "Wake thread").icon("clock")
            } else {
                Item {
                    disabled: !self.can_snooze(thread),
                    children: snooze_items(&self.organize.snooze_menu),
                    ..Item::new("snooze", "Snooze").icon("clock")
                }
            });
        }
        // The chats have a list of their own, without groups or tags.
        if !self.is_chat_thread(thread) {
            items.extend(self.organize_items(std::slice::from_ref(thread)));
        }
        items.push(
            Item::new("rename", "Rename thread")
                .icon("pencil")
                .separated(),
        );
        if self.capability("threadTitleRegeneration") {
            // Disabled while the server writes a new one.
            let regenerating = thread.title_regeneration.is_some();
            items.push(Item {
                disabled: regenerating,
                ..Item::new(
                    "regenerate-title",
                    if regenerating {
                        "Regenerating…"
                    } else {
                        "Regenerate title"
                    },
                )
                .icon("refresh-cw")
            });
        }
        items.push(Item::new("mark-unread", "Mark unread").icon("mail-open"));
        // Pluto: a chat can be saved as Markdown (`chat_export`).
        if self.is_chat_thread(thread) {
            items.push(Item::new("export-markdown", "Export as Markdown").icon("download"));
        }
        if self.can_move(thread) {
            items.push(Item {
                disabled: thread.is_running(),
                ..Item::new("move-workspace", "Move to project…").icon("folder")
            });
        }
        if self.can_become_project(thread) {
            items.push(Item {
                disabled: thread.is_running() || self.becomes_project(&thread.id),
                ..Item::new("turn-into-project", "Turn into project").icon("folder-plus")
            });
        }
        // An archived project is no scope.
        if let Some(project) = self
            .state
            .project(&thread.project_id)
            .filter(|p| p.archived_at.is_none())
        {
            let label = if self.project_scope.as_deref() == Some(project.id.as_str()) {
                "Show all projects".to_owned()
            } else {
                format!("Filter by {}", project.title)
            };
            items.push(Item::new("filter-by-project", label).icon("folder-tree"));
        }
        if self.capability("threadAutoSettleOptOut") {
            let enabled = thread.auto_settle_disabled_at.is_none();
            items.push(Item {
                children: vec![
                    Item {
                        checked: Some(enabled),
                        ..Item::new("auto-settle:enabled", "Enabled")
                    },
                    Item {
                        checked: Some(!enabled),
                        ..Item::new("auto-settle:disabled", "Disabled")
                    },
                ],
                ..Item::new("auto-settle", "Auto-settle behavior").icon("timer")
            });
        }
        if self.can_offer_move(thread) {
            items.push(Item {
                disabled: self.move_waits(thread),
                ..Item::new("continue-elsewhere", "Continue on another machine…").icon("monitor")
            });
        }
        let mut copy = vec![Item::new("copy-path", "Path").icon("folder")];
        if thread.branch.is_some() {
            copy.push(Item::new("copy-branch", "Branch").icon("git-branch"));
        }
        copy.push(Item::new("copy-thread-id", "Thread ID").icon("hash"));
        items.push(Item {
            children: copy,
            ..Item::new("copy", "Copy").icon("copy").separated()
        });
        items.push(Item::new("project-settings", "Project settings").icon("settings"));
        items.push(Item {
            // Archive rejects a thread with an active turn.
            disabled: thread.is_running(),
            ..Item::new("archive", "Archive thread")
                .icon("archive")
                .separated()
        });
        items.push(Item {
            destructive: true,
            ..Item::new("delete", "Delete").icon("trash")
        });
        items
    }

    pub(crate) fn thread_menu(&mut self, ui: &mut Ui) {
        self.organize_overlays(ui);
        let Some((thread_id, state)) = self.thread_menu.take() else {
            return;
        };
        let Some(thread) = self
            .state
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .cloned()
        else {
            return;
        };
        let items = self.thread_menu_items(&thread);
        let mut open = Some(state);
        let clicked = context_menu::show(ui, &mut open, &items);
        if let Some(state) = open {
            self.thread_menu = Some((thread_id, state));
        }
        let Some(clicked) = clicked else {
            return;
        };
        let id = thread.id.as_str();
        if let Some(option) = clicked.strip_prefix("snooze:") {
            self.snooze_threads(option, vec![thread.id.clone()]);
            return;
        }
        if self.organize_clicked(&clicked, std::slice::from_ref(&thread)) {
            return;
        }
        match clicked.as_str() {
            // Branch and worktree carry-over is not ported: the draft opens
            // in the thread's project on its current checkout.
            "new-thread-on-branch" => self.start_draft(Some(thread.project_id.clone())),
            "new-design-session" => self.open_linked_design(&thread),
            // Pluto: a chat's versions are pinned together (`chat_versions`).
            "pin" | "unpin" => {
                let pinned = self.chat_family(id).into_iter().filter(|version| {
                    self.state
                        .threads
                        .iter()
                        .any(|t| t.id == *version && t.pinned_at.is_some())
                });
                let action = clicked.as_str();
                let versions: Vec<String> = if action == "pin" {
                    vec![id.to_owned()]
                } else {
                    pinned.collect()
                };
                for version in versions {
                    if action == "pin" {
                        let pin = self.pin_command(&version);
                        self.dispatch_titled(pin, "Failed to pin thread");
                    } else if let Some(thread) =
                        self.state.threads.iter().find(|t| t.id == version).cloned()
                    {
                        self.unpin(&thread);
                    }
                }
            }
            "settle" => self.park(
                id,
                command("thread.settle", id),
                crate::ui::park::Park::Settle,
                &[],
            ),
            "unsettle" => {
                let mut cmd = command("thread.unsettle", id);
                cmd["reason"] = json!("user");
                self.dispatch_titled(cmd, "Failed to un-settle thread");
            }
            "unsnooze" => {
                let mut cmd = command("thread.unsnooze", id);
                cmd["reason"] = json!("user");
                self.dispatch_titled(cmd, "Failed to wake thread");
            }
            "auto-settle:enabled" | "auto-settle:disabled" => {
                let mut cmd = command("thread.auto-settle.set", id);
                cmd["enabled"] = json!(clicked == "auto-settle:enabled");
                self.dispatch(cmd);
            }
            "rename" => self.start_rename(&thread),
            "regenerate-title" => {
                let mut cmd = command("thread.metadata.update", id);
                cmd["regenerateTitle"] = json!(true);
                self.dispatch(cmd);
            }
            "mark-unread" => self.mark_unread(&thread),
            "continue-elsewhere" => self.open_move(id, None, None),
            "move-workspace" => self.ask_to_move(id, false),
            "turn-into-project" => self.become_project(&thread),
            "filter-by-project" => {
                // Picking the scoped project again goes back to all projects.
                let scoped = self.project_scope.as_deref() == Some(&thread.project_id);
                self.filter_by_project((!scoped).then(|| thread.project_id.clone()));
            }
            "copy-path" => {
                let path = thread
                    .worktree_path
                    .clone()
                    .or_else(|| {
                        self.state
                            .project(&thread.project_id)
                            .map(|p| p.workspace_root.clone())
                    })
                    .unwrap_or_default();
                ui.ctx().copy_text(path);
            }
            "copy-branch" => ui
                .ctx()
                .copy_text(thread.branch.clone().unwrap_or_default()),
            "copy-thread-id" => ui.ctx().copy_text(thread.id.clone()),
            "project-settings" => {
                let project = thread.project_id.clone();
                self.open_project_settings(&project);
            }
            // Pluto: a chat goes with all its versions (`chat_versions`).
            "export-markdown" => self.request_chat_export(id),
            "archive" => {
                for version in self.chat_family(id) {
                    self.archive(&version);
                }
            }
            // `confirmThreadDelete` asks first unless it was turned off.
            "delete" if self.client_settings["confirmThreadDelete"] == false => {
                let family = self.chat_family(id);
                let open = self
                    .selected
                    .as_ref()
                    .is_some_and(|selected| family.contains(selected));
                for version in family {
                    self.dispatch(command("thread.delete", &version));
                }
                if open {
                    self.start_draft(None);
                }
            }
            "delete" => {
                let more = self
                    .chat_family(id)
                    .into_iter()
                    .filter(|version| version != id)
                    .map(|version| command("thread.delete", &version))
                    .collect();
                self.confirm = Some(Confirm {
                    title: format!("Delete thread \"{}\"?", thread.title),
                    message: "This permanently clears conversation history for this thread.".into(),
                    confirm_label: "Delete",
                    command: command("thread.delete", id),
                    more,
                });
            }
            _ => {}
        }
    }

    /// Snoozes `threads` by the option picked in the open menu of [`snooze_items`]. False for one
    /// whose time came while the menu was open: nothing is snoozed.
    pub(crate) fn snooze_threads(&mut self, option: &str, threads: Vec<String>) -> bool {
        if option == "custom" {
            self.request_custom_snooze(threads);
            return true;
        }
        let Some(until) = crate::snooze::pick(&self.organize.snooze_menu, option, self.now) else {
            let toast = Toast::new(Kind::Warning, "Could not snooze thread");
            let why = "That snooze time has passed. Choose another time.";
            self.toasts.add(toast.description(why));
            return false;
        };
        for thread in &threads {
            let mut snooze = command("thread.snooze", thread);
            snooze["snoozedUntil"] = json!(until);
            self.park(thread, snooze, crate::ui::park::Park::Snooze, &threads);
        }
        true
    }

    /// Inline title editor for a thread being renamed. Returns true while active.
    pub(crate) fn rename_editor(&mut self, ui: &mut Ui, thread_id: &str, rect: Rect) -> bool {
        let Some((renaming_id, mut title)) = self.renaming.clone() else {
            return false;
        };
        if renaming_id != thread_id {
            return false;
        }
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            theme::card(),
            Stroke::new(1.0, theme::foreground()),
            StrokeKind::Inside,
        );
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(4.0, 0.0))));
        let response = child.add(
            egui::TextEdit::singleline(&mut title)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font(14.0, Weight::Medium))
                .text_color(theme::foreground())
                .desired_width(rect.width() - 8.0)
                .vertical_align(egui::Align::Center),
        );
        if self.rename_focus {
            response.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(title.chars().count()),
                );
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), response.id);
            }
            self.rename_focus = false;
        }
        // Taken: behind it, the key would clear the selection or close the sidebar's sheet.
        let escape = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if escape {
            self.renaming = None;
        } else if enter || response.lost_focus() {
            self.renaming = None;
            let original = self
                .state
                .threads
                .iter()
                .find(|t| t.id == thread_id)
                .map(|t| t.title.clone())
                .unwrap_or_default();
            let trimmed = title.trim();
            if !trimmed.is_empty() && trimmed != original {
                // Pluto: a chat's versions share its title.
                for version in self.chat_family(thread_id) {
                    let mut cmd = command("thread.metadata.update", &version);
                    cmd["title"] = json!(trimmed);
                    self.dispatch(cmd);
                }
            }
        } else {
            self.renaming = Some((renaming_id, title));
        }
        true
    }

    /// Modal confirmation over the whole window.
    pub(crate) fn confirm_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        self.close_outdated_force_stop();
        self.move_dialog(ui, screen);
        let Some(confirm) = &self.confirm else {
            return;
        };
        // An answer can lead to another question (`restart_confirmed`).
        widgets::fresh_answers(ui.ctx(), egui::Id::new("confirm-keys"), &confirm.message);
        let mut decision = None;
        egui::Area::new(ui.id().with("confirm-dialog"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                // The backdrop swallows clicks so the app behind stays inert.
                let (backdrop, _) = widgets::dialog_backdrop(ui, screen.size());
                ui.painter()
                    .rect_filled(backdrop, 0.0, Color32::from_black_alpha(140));
                let width = 400.0_f32.min(screen.width() - 32.0);
                let message = widgets::galley(
                    ui,
                    &confirm.message,
                    font(14.0, Weight::Regular),
                    theme::muted_foreground(),
                    MESSAGE_LINE,
                    width - 48.0,
                );
                let title = widgets::galley(
                    ui,
                    &confirm.title,
                    font(16.0, Weight::SemiBold),
                    theme::foreground(),
                    24.0,
                    width - 48.0,
                );
                // All that is asked is in the window, and so are its buttons: the message scrolls.
                let around = 24.0 + title.size().y + 8.0 + 24.0 + 32.0 + 24.0;
                let room = (screen.height() - 32.0 - around).max(MESSAGE_LINE);
                let shown = message.size().y.min(room);
                let height = around + shown;
                let dialog = Rect::from_center_size(backdrop.center(), Vec2::new(width, height));
                ui.painter().rect(
                    dialog,
                    CornerRadius::same(14),
                    theme::card(),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                let title_height = title.size().y;
                ui.painter().galley(
                    dialog.min + Vec2::new(24.0, 24.0),
                    title,
                    theme::foreground(),
                );
                // Its bar is in the margin, beside the text.
                let place = Rect::from_min_size(
                    dialog.min + Vec2::new(24.0, 24.0 + title_height + 8.0),
                    Vec2::new(width - 36.0, shown),
                );
                confirm_message(ui, place, message);
                let confirm_width =
                    (widgets::text_width(ui, confirm.confirm_label, font(14.0, Weight::Medium))
                        + 24.0)
                        .ceil();
                let confirm_rect = Rect::from_min_size(
                    Pos2::new(
                        dialog.right() - 24.0 - confirm_width,
                        dialog.bottom() - 24.0 - 32.0,
                    ),
                    Vec2::new(confirm_width, 32.0),
                );
                let confirm_response =
                    ui.interact(confirm_rect, ui.id().with("confirm-ok"), Sense::click());
                let destructive = Color32::from_rgb(251, 65, 74);
                ui.painter().rect_filled(
                    confirm_rect,
                    CornerRadius::same(8),
                    if confirm_response.hovered() {
                        destructive
                    } else {
                        theme::alpha(destructive, 0.9)
                    },
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(confirm_rect.min + Vec2::new(12.0, 0.0), confirm_rect.max),
                    confirm.confirm_label,
                    font(14.0, Weight::Medium),
                    Color32::WHITE,
                );
                let cancel_width =
                    (widgets::text_width(ui, "Cancel", font(14.0, Weight::Medium)) + 24.0).ceil();
                let cancel_rect = Rect::from_min_size(
                    Pos2::new(confirm_rect.left() - 8.0 - cancel_width, confirm_rect.top()),
                    Vec2::new(cancel_width, 32.0),
                );
                let cancel_response =
                    ui.interact(cancel_rect, ui.id().with("confirm-cancel"), Sense::click());
                ui.painter().rect(
                    cancel_rect,
                    CornerRadius::same(8),
                    if cancel_response.hovered() {
                        theme::overlay(0.06)
                    } else {
                        theme::control_surface()
                    },
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(cancel_rect.min + Vec2::new(12.0, 0.0), cancel_rect.max),
                    "Cancel",
                    font(14.0, Weight::Medium),
                    theme::foreground(),
                );
                for (button, rect, name) in [
                    (&confirm_response, confirm_rect, confirm.confirm_label),
                    (&cancel_response, cancel_rect, "Cancel"),
                ] {
                    button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
                    if button.has_focus() {
                        crate::ui::settings_parts::ring(ui, rect, 8);
                    }
                }
                if confirm_response.clicked() || widgets::enter_answers(ui) {
                    decision = Some(true);
                } else if cancel_response.clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    decision = Some(false);
                }
            });
        if decision.is_some() {
            // What was under it has the keyboard back in the next frames.
            ui.ctx().request_repaint();
        }
        match decision {
            Some(true) => {
                if let Some(confirm) = self.confirm.take() {
                    if confirm.command["type"]
                        == crate::ui::terminal_surface::CLOSE_TERMINALS_COMMAND
                    {
                        self.close_confirmed_terminals(&confirm.command);
                        return;
                    }
                    if confirm.command["type"] == crate::ui::force_stop::COMMAND {
                        self.force_stop(&confirm.command);
                        return;
                    }
                    if confirm.command["type"] == crate::ui::side_chat::DELETE_COMMAND {
                        self.delete_side_chat(&confirm.command, true);
                        return;
                    }
                    if confirm.command["type"] == crate::ui::session_restart::COMMAND {
                        self.restart_confirmed(&confirm);
                        return;
                    }
                    if confirm.command["type"] == crate::ui::memory_settings::CLEAR_COMMAND {
                        self.clear_memories();
                        return;
                    }
                    if confirm.command["type"] == crate::ui::chat_projects::CLEAR_MEMORY_COMMAND {
                        let project = confirm.command["projectId"].as_str().unwrap_or_default();
                        self.clear_project_memory(project);
                        return;
                    }
                    if confirm.command["type"] == crate::ui::server_browser::profile::CLEAR {
                        self.clear_browser_profile();
                        return;
                    }
                    for command in std::iter::once(&confirm.command).chain(&confirm.more) {
                        self.deletion_confirmed(command);
                    }
                    // Pluto: deleting the open chat project leaves for a new chat.
                    if confirm.command["type"] == "project.delete"
                        && self
                            .open_chat_project()
                            .is_some_and(|p| confirm.command["projectId"] == p.id.as_str())
                    {
                        self.dispatch(confirm.command);
                        self.new_chat();
                        return;
                    }
                    let deleted = confirm.command["type"] == "thread.delete";
                    let thread_id = confirm.command["threadId"].as_str().map(str::to_owned);
                    let deleted_selected = deleted
                        && confirm
                            .more
                            .iter()
                            .any(|c| c["threadId"].as_str() == self.selected.as_deref());
                    self.dispatch(confirm.command);
                    for more in confirm.more {
                        self.dispatch(more);
                    }
                    if deleted_selected {
                        self.start_draft(None);
                    }
                    if deleted && thread_id == self.selected {
                        self.start_draft(None);
                    }
                    if self.settings_page == Some(crate::ui::settings::ARCHIVE_PAGE) {
                        self.request_archived();
                    }
                }
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }
}
