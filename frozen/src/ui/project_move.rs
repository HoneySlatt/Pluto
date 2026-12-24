//! Where a thread works: moved to another project, to none, or to a folder
//! (`ThreadWorkspaceDialog.tsx`), and a thread without a project that becomes one
//! (`useThreadActions.ts`). None of it moves a file.
//!
//! "Another folder…" is Pluto's: T3 offers a folder only to a thread whose own is gone.

use std::sync::Arc;

use eframe::egui::{
    self, CornerRadius, FontId, Galley, Key, Modifiers, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use pluto_core::projects::{self, Place};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::ui::project_requests::Asked;
use crate::ui::providers::add_instance::{Kind as ButtonKind, dialog_button_enabled};
use crate::ui::snooze_dialog::field;
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;

const WIDTH: f32 = 512.0;
const MAX_HEIGHT: f32 = 576.0;
const PAD: f32 = 25.0;
const GAP: f32 = 8.0;
const FAILED: &str = "Could not change the workspace.";
const SEARCH: &str = "move-dialog-search";

/// The dialog that asks where a thread goes.
pub(crate) struct MoveDialog {
    thread: String,
    /// It leaves its project: there is nothing to choose.
    leaves: bool,
    search: String,
    choice: Option<Choice>,
    pending: Option<u64>,
    error: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Choice {
    Place(Place),
    /// "Another folder…", which the server's folders are opened for.
    Folder,
}

/// A place the dialog offers.
struct Destination {
    choice: Choice,
    title: String,
    /// The project's folder.
    path: Option<String>,
}

/// `path` in full, broken where a line ends.
pub(crate) fn path_lines(ui: &Ui, path: &str, width: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    let color = theme::muted_foreground();
    job.append(path, 0.0, widgets::format(theme::mono(12.0), color, 16.0));
    job.wrap.max_width = width;
    job.wrap.break_anywhere = true;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn lines(ui: &Ui, text: &str, font: FontId, color: egui::Color32, width: f32) -> Arc<Galley> {
    let height = widgets::line_height_for(font.size);
    widgets::galley(ui, text, font, color, height, width)
}

impl App {
    /// `canMoveThreadWorkspace`. Pluto: a chat stays in its space.
    pub(crate) fn can_move(&self, thread: &Thread) -> bool {
        self.capability("threadWorkspaceMoves")
            && !thread.is_subagent()
            && !self.is_chat_thread(thread)
    }

    /// Whether `thread` works in a folder of its own, without a project, which can become one.
    pub(crate) fn can_become_project(&self, thread: &Thread) -> bool {
        let project = self.state.project(&thread.project_id);
        self.capability("threadProjectFromScratch")
            && !thread.is_subagent()
            && thread.worktree_path.is_some()
            && project.is_some_and(|project| self.is_scratch(project))
    }

    /// Asks where `thread` goes, or whether it goes on without a project when `leaves` is true.
    pub(crate) fn ask_to_move(&mut self, thread: &str, leaves: bool) {
        self.projects.moving = Some(MoveDialog {
            thread: thread.to_owned(),
            leaves,
            search: String::new(),
            choice: None,
            pending: None,
            error: None,
        });
    }

    pub(crate) fn become_project(&mut self, thread: &Thread) {
        let payload = json!({"threadId": thread.id});
        let asked = Asked::Promotion {
            thread: thread.id.clone(),
            title: thread.title.clone(),
        };
        self.ask_project(asked, "projects.createFromThread", payload);
    }

    /// Sends the move, whose end `thread_moved` is told by the number returned.
    pub(crate) fn move_thread(&mut self, thread: &str, place: Place) -> u64 {
        let payload = projects::move_thread(thread, &place);
        self.ask_project(Asked::Move(place), "threads.moveWorkspace", payload)
    }

    pub(crate) fn thread_moved(
        &mut self,
        number: u64,
        place: &Place,
        result: &Result<Value, String>,
    ) {
        let refusal = result.as_ref().err().map(|error| match error.trim() {
            "" => FAILED,
            error => error,
        });
        let mut waited = self.thread_folder_moved(number, refusal);
        if let Some(dialog) = &mut self.projects.moving
            && dialog.pending == Some(number)
        {
            waited = true;
            dialog.pending = None;
            dialog.error = refusal.map(str::to_owned);
            if refusal.is_none() {
                self.projects.moving = None;
            }
        }
        match refusal {
            None => {
                let title = match place {
                    Place::ProjectFolder(_) => "Project folder updated",
                    _ => "Thread workspace updated",
                };
                self.toasts.add(Toast::new(Kind::Success, title));
            }
            // What asked for the move is no longer there to say it.
            Some(error) if !waited => {
                self.toasts
                    .add(Toast::new(Kind::Error, FAILED).description(error));
            }
            Some(_) => {}
        }
    }

    /// Where `thread` can go, among what `search` finds.
    fn destinations(&self, thread: &Thread, search: &str) -> Vec<Destination> {
        let query = search.trim().to_lowercase();
        let found = |text: &str| text.to_lowercase().contains(&query);
        let mut places: Vec<Destination> = self
            .pickable_projects()
            .into_iter()
            .filter(|project| !self.is_scratch(project) && !self.is_chats(project))
            // Back in its own project from a worktree of it.
            .filter(|project| project.id != thread.project_id || thread.worktree_path.is_some())
            .filter(|project| found(&project.title) || found(&project.workspace_root))
            .map(|project| Destination {
                choice: Choice::Place(Place::Project(project.id.clone())),
                title: project.title.clone(),
                path: Some(project.workspace_root.clone()),
            })
            .collect();
        let project = self.state.project(&thread.project_id);
        let scratch = project.is_some_and(|project| self.is_scratch(project));
        if query.is_empty() && !scratch && self.scratch_root().is_some() {
            places.push(Destination {
                choice: Choice::Place(Place::Scratch),
                title: "No project".into(),
                path: None,
            });
        }
        if query.is_empty() {
            places.push(Destination {
                choice: Choice::Folder,
                title: "Another folder…".into(),
                path: None,
            });
        }
        places
    }

    pub(crate) fn move_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut dialog) = self.projects.moving.take() else {
            return;
        };
        let thread = self.state.threads.iter().find(|t| t.id == dialog.thread);
        let Some(thread) = thread.cloned() else {
            return;
        };
        let pending = dialog.pending.is_some();
        let places = if dialog.leaves {
            Vec::new()
        } else {
            self.destinations(&thread, &dialog.search)
        };
        widgets::fresh_answers(ui.ctx(), egui::Id::new("move-dialog-keys"), pending);
        // Past the search, Enter presses what Tab went to.
        let focused = ui.memory(egui::Memory::focused);
        let searching = focused.is_none_or(|id| id == egui::Id::new(SEARCH));
        let (up, down, enter, escape) = ui.input_mut(|i| {
            let mut key = |key| searching && i.consume_key(Modifiers::NONE, key);
            (
                key(Key::ArrowUp),
                key(Key::ArrowDown),
                key(Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        let mut chosen = places
            .iter()
            .position(|place| dialog.choice.as_ref() == Some(&place.choice));
        let keyed = (up || down) && !pending && !places.is_empty();
        if keyed {
            let last = places.len() - 1;
            chosen = Some(match chosen {
                Some(at) if down => (at + 1) % places.len(),
                Some(at) => at.checked_sub(1).unwrap_or(last),
                None if down => 0,
                None => last,
            });
        }

        let width = WIDTH.min(screen.width() - 16.0);
        let inner = width - 2.0 * PAD;
        let (title, about) = if dialog.leaves {
            (
                "Continue without project",
                "This thread will continue in an empty folder. Its conversation stays here.",
            )
        } else {
            (
                "Move thread to project",
                "The conversation stays with the thread. Files stay in their current folder.",
            )
        };
        let (strong, muted) = (theme::foreground(), theme::muted_foreground());
        let regular = font(14.0, Weight::Regular);
        let title = lines(
            ui,
            title,
            font(18.0, Weight::SemiBold),
            strong,
            inner - 28.0,
        );
        let about = lines(ui, about, regular.clone(), muted, inner);
        let error = dialog.error.as_deref();
        let error = error.map(|text| lines(ui, text, regular, theme::error_foreground(), inner));

        // The folder it leaves, then the places.
        let source = thread.worktree_path.clone().or_else(|| {
            let project = self.state.project(&thread.project_id)?;
            Some(project.workspace_root.clone())
        });
        let source = source.filter(|_| !dialog.leaves);
        let source = source.map(|path| path_lines(ui, &path, inner));
        let source_height = source
            .as_ref()
            .map_or(0.0, |path| 24.0 + path.size().y + 16.0);
        let rows: Vec<(&Destination, Option<Arc<Galley>>, f32)> = places
            .iter()
            .map(|place| {
                let path = place.path.as_ref();
                let path = path.map(|path| path_lines(ui, path, inner - 52.0));
                let height = 44.0 + path.as_ref().map_or(0.0, |path| path.size().y);
                (place, path, height)
            })
            .collect();
        let none = !dialog.leaves && rows.is_empty();
        let mut content = source_height + rows.iter().map(|row| row.2 + GAP).sum::<f32>();
        if none {
            content += 44.0;
        }
        let search_height = if dialog.leaves { 0.0 } else { 48.0 };
        let header = PAD + title.size().y + 4.0 + about.size().y + search_height + 16.0;
        let error_height = error.as_ref().map_or(0.0, |error| error.size().y + 16.0);
        let footer = error_height + 32.0 + PAD;
        let gap = if dialog.leaves { 8.0 } else { 16.0 };
        let max = MAX_HEIGHT.min(screen.height() * 0.8);
        let shown = content.min((max - header - footer - gap).max(80.0));
        let size = Vec2::new(width, header + shown + gap + footer);
        let frame = Rect::from_center_size(screen.center(), size);
        let frame = Rect::from_min_size(frame.min.round(), size);

        let mut clicked = None;
        let mut submit = enter;
        let mut close = false;
        egui::Area::new(ui.id().with("move-dialog"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                let (backdrop, response) = widgets::dialog_backdrop(ui, screen.size());
                let veil = theme::alpha(theme::background(), 200.0 / 255.0);
                ui.painter().rect_filled(backdrop, 0.0, veil);
                close = response.clicked() && !ui.rect_contains_pointer(frame);
                ui.painter().rect(
                    frame,
                    CornerRadius::same(18),
                    theme::shade(12),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                // A still cursor: nothing is redrawn at rest.
                ui.visuals_mut().text_cursor.blink = false;
                if !pending {
                    let cross = Rect::from_min_size(
                        Pos2::new(frame.right() - 41.0, frame.top() + 9.0),
                        Vec2::splat(32.0),
                    );
                    let cross =
                        widgets::icon_button(ui, cross, "move-close", "x", 16.0, muted, "Close");
                    close |= cross.clicked();
                }
                let left = frame.left() + PAD;
                let mut top = frame.top() + PAD;
                for line in [title, about] {
                    let height = line.size().y;
                    ui.painter().galley(Pos2::new(left, top), line, strong);
                    top += height + 4.0;
                }
                if !dialog.leaves {
                    let rect =
                        Rect::from_min_size(Pos2::new(left, top + 12.0), Vec2::new(inner, 32.0));
                    let field = search_field(ui, rect, &mut dialog.search, !pending);
                    if !pending && focused.is_none() {
                        field.request_focus();
                    }
                }

                let list = Rect::from_min_size(
                    Pos2::new(left, frame.top() + header),
                    // The scroll bar stands in the padding.
                    Vec2::new(inner + PAD - 6.0, shown),
                );
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
                egui::ScrollArea::vertical()
                    .id_salt("move-dialog-list")
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        if let Some(source) = source {
                            let size = Vec2::new(inner, source_height);
                            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                            let medium = font(14.0, Weight::Medium);
                            widgets::text(ui, rect.min, "Current folder", medium, strong, 20.0);
                            let at = rect.min + Vec2::new(0.0, 24.0);
                            ui.painter().galley(at, source, muted);
                        }
                        for (index, (place, path, height)) in rows.into_iter().enumerate() {
                            let on = chosen == Some(index);
                            let size = Vec2::new(inner, height);
                            let row = destination_row(ui, size, place, path, on, !pending);
                            if row.clicked() {
                                clicked = Some(index);
                            }
                            if on && keyed {
                                row.scroll_to_me(None);
                            }
                            ui.add_space(GAP);
                        }
                        if none {
                            let text = "No matching projects.";
                            let regular = font(14.0, Weight::Regular);
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(inner, 44.0), Sense::hover());
                            widgets::text(ui, rect.min, text, regular, muted, 20.0);
                        }
                    });

                let mut top = list.bottom() + gap;
                if let Some(error) = error {
                    ui.painter().galley(Pos2::new(left, top), error, strong);
                    top += error_height;
                }
                let folder = chosen.is_some_and(|at| places[at].choice == Choice::Folder);
                let label = match dialog.leaves {
                    _ if pending => "Saving…",
                    true => "Continue",
                    false if folder => "Choose folder",
                    false => "Move thread",
                };
                let ready = !pending && (dialog.leaves || chosen.is_some());
                let place = |ui: &Ui, right: f32, label: &str| {
                    let width = widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 24.0;
                    let width = width.ceil();
                    Rect::from_min_size(Pos2::new(right - width, top), Vec2::new(width, 32.0))
                };
                let go = place(ui, frame.right() - PAD, label);
                submit |= dialog_button_enabled(ui, go, label, None, ButtonKind::Primary, ready);
                let cancel = place(ui, go.left() - 8.0, "Cancel");
                close |= dialog_button_enabled(
                    ui,
                    cancel,
                    "Cancel",
                    None,
                    ButtonKind::Outline,
                    !pending,
                );
            });

        let index = clicked.or(chosen);
        // A place that the search hides is not chosen any more, but comes back with it.
        let choice = index.and_then(|index| places.get(index));
        let choice = choice.map(|place| place.choice.clone());
        if pending {
            self.projects.moving = Some(dialog);
            return;
        }
        if choice == Some(Choice::Folder) && (submit || clicked.is_some()) {
            self.choose_thread_folder(&thread.id, false);
            return;
        }
        if choice.is_some() {
            dialog.choice.clone_from(&choice);
        }
        if escape && !dialog.search.is_empty() {
            dialog.search.clear();
        } else if escape || close {
            return;
        }
        let target = match choice {
            _ if dialog.leaves => Some(Place::Scratch),
            Some(Choice::Place(place)) => Some(place),
            _ => None,
        };
        if submit && let Some(place) = target {
            dialog.error = None;
            dialog.pending = Some(self.move_thread(&thread.id, place));
        }
        self.projects.moving = Some(dialog);
    }
}

fn search_field(ui: &mut Ui, rect: Rect, search: &mut String, enabled: bool) -> Response {
    field(ui, rect, 8);
    let icon = Rect::from_min_size(rect.min + Vec2::new(12.0, 0.0), Vec2::new(16.0, 32.0));
    theme::paint_icon(ui, "search", icon, 16.0, theme::muted_foreground());
    let inside = Rect::from_min_max(
        Pos2::new(rect.left() + 36.0, rect.top() + 6.0),
        Pos2::new(rect.right() - 12.0, rect.bottom() - 6.0),
    );
    let regular = font(14.0, Weight::Regular);
    let hint = egui::RichText::new("Search projects").font(regular.clone());
    let edit = egui::TextEdit::singleline(search)
        .id(egui::Id::new(SEARCH))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(regular)
        .text_color(theme::foreground())
        .hint_text(hint.color(theme::muted_foreground()))
        .desired_width(inside.width());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    child.add_enabled(enabled, edit)
}

/// The frame of a row that can be clicked.
fn row_frame(ui: &mut Ui, size: Vec2, on: bool, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let fill = if on || (enabled && response.hovered()) {
        theme::overlay(0.04)
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = match response.has_focus() {
        true => Stroke::new(2.0, theme::primary()),
        false if on => Stroke::new(1.0, theme::primary()),
        false => Stroke::new(1.0, theme::input()),
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    response
}

fn destination_row(
    ui: &mut Ui,
    size: Vec2,
    place: &Destination,
    path: Option<Arc<Galley>>,
    on: bool,
    enabled: bool,
) -> Response {
    let response = row_frame(ui, size, on, enabled);
    if place.choice == Choice::Folder {
        paint_folder_row(ui, &response, &place.title, enabled);
        return response;
    }
    response.widget_info(|| {
        let kind = egui::WidgetType::RadioButton;
        egui::WidgetInfo::selected(kind, enabled, on, &place.title)
    });
    let rect = response.rect;
    let dot = Pos2::new(rect.left() + 20.0, rect.center().y);
    if on {
        ui.painter().circle_filled(dot, 8.0, theme::primary());
        ui.painter()
            .circle_filled(dot, 3.0, theme::primary_foreground());
    } else {
        let stroke = Stroke::new(1.0, theme::input());
        ui.painter()
            .circle(dot, 7.5, theme::control_surface(), stroke);
    }
    let title = Rect::from_min_max(
        rect.min + Vec2::new(40.0, 12.0),
        Pos2::new(rect.right() - 12.0, rect.top() + 32.0),
    );
    let medium = font(14.0, Weight::Medium);
    widgets::text_in(ui, title, &place.title, medium, theme::foreground());
    if let Some(path) = path {
        let at = Pos2::new(title.left(), title.bottom());
        ui.painter().galley(at, path, theme::muted_foreground());
    }
    response
}

fn paint_folder_row(ui: &Ui, response: &Response, label: &str, enabled: bool) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let rect = response.rect;
    let icon = |x: f32| Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::splat(16.0));
    let muted = theme::muted_foreground();
    theme::paint_icon(ui, "folder", icon(rect.left() + 20.0), 16.0, muted);
    theme::paint_icon(ui, "chevron-right", icon(rect.right() - 20.0), 16.0, muted);
    let text = Rect::from_min_max(rect.min + Vec2::new(40.0, 0.0), rect.max);
    let medium = font(14.0, Weight::Medium);
    widgets::text_in(ui, text, label, medium, theme::foreground());
}
