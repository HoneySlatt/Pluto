//! The Project settings page for the scoped project
//! (`components/settings/ProjectsSettings.tsx`, `ProjectSettingsPanel.tsx`):
//! the scope hint, name and icon, its pin and its archive, the project's
//! new-thread defaults (`ProjectDefaultsSettings category="project"`), its
//! actions, and removal. Without one, the projects to choose from.
//!
//! "Choose icon" opens `icon_picker`, "Choose file" the palette's favicon
//! mode; the desktop app's "Open in <file manager>" image picker is not
//! ported.

use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Align, CornerRadius, Galley, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetType,
};
use pluto_core::projects;
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Project;
use crate::theme::{self, Weight, font};
use crate::ui::palette::View;
use crate::ui::settings::{
    Control, Flow, Row, RowAction, TEXT_MIN, card_border, card_fill, row_divider, row_height,
};
use crate::ui::settings_parts::told;
use crate::ui::thread_menu::Confirm;
use crate::ui::{project_icon, widgets};

/// The page index, after the entries of `PAGES`.
pub const PROJECT_PAGE: usize = 10;

/// A `ProjectActionsList` row in the width that it is drawn in, its places from the row's corner.
struct ActionLayout {
    script: Value,
    name: Arc<Galley>,
    badges: Vec<(&'static str, Rect)>,
    shortcut: Option<Arc<Galley>>,
    /// The top of the command's line, and where it ends.
    command: Pos2,
    /// The row's, but for the divider above it.
    height: f32,
}

/// A project to choose.
const ITEM: f32 = 45.0;

/// `renderChoices` of `SettingsScopeNotice.tsx`, for a project.
fn project_item(ui: &mut Ui, row: Rect, project: &Project) -> Response {
    let response = ui.interact(
        row,
        ui.id().with(("choose-project", &project.id)),
        Sense::click(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &project.title));
    if response.hovered() {
        let fill = theme::alpha(theme::accent(), 0.5);
        ui.painter().rect_filled(
            row.shrink2(Vec2::new(0.0, 1.0)),
            CornerRadius::same(12),
            fill,
        );
    }
    let icon =
        |left: f32| Rect::from_min_size(Pos2::new(left, row.center().y - 8.0), Vec2::splat(16.0));
    project_icon::paint(ui, icon(row.left() + 16.0), project);
    let muted = theme::muted_foreground();
    let end = icon(row.right() - 32.0);
    theme::paint_icon(ui, "chevron-right", end, 16.0, muted);
    let mut text = Rect::from_min_max(
        Pos2::new(row.left() + 44.0, row.top()),
        Pos2::new(end.left() - 12.0, row.bottom()),
    );
    let medium = font(14.0, Weight::Medium);
    let color = theme::foreground();
    let id = ui.id().with(("choose-project-name", &project.id));
    let title = told(ui, text, id, &project.title, medium, color, None);
    text.min.x += title + 8.0;
    let root = &project.workspace_root;
    let place = match &project.archived_at {
        Some(_) => format!("Archived · {root}"),
        None => root.clone(),
    };
    if text.width() > 24.0 {
        widgets::text_in(ui, text, &place, font(12.0, Weight::Regular), muted);
    }
    response.on_hover_text(place)
}

/// The icon row's description: the chosen icon, the favicon path, or "Automatic".
fn icon_description(project: &Project) -> String {
    let icon = project.project_icon.as_ref();
    let text = |key: &str| {
        icon.and_then(|i| i[key].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    // The lucide wire shape with `monogramText` decodes to a monogram.
    let monogram = icon
        .and_then(|i| i["monogramText"].as_str().or(i["monogram"].as_str()))
        .map(str::to_owned);
    if let Some(monogram) = monogram {
        return format!("{monogram} · {}", text("color"));
    }
    match icon.and_then(|i| i["kind"].as_str()) {
        Some("lucide") => format!("{} · {}", text("name"), text("color")),
        Some("monogram") => format!("{} · {}", text("text"), text("color")),
        Some("emoji") => text("emoji"),
        _ => project
            .favicon_path
            .clone()
            .unwrap_or_else(|| "Automatic".into()),
    }
}

/// A `ProjectActionsList` row: icon, name and badges, the command in mono, the shortcut, and the
/// edit gear (shown on hover); returns whether the gear was clicked.
fn action_row(ui: &mut Ui, rect: Rect, row: &Row, action: &ActionLayout, divided: bool) -> bool {
    let origin = rect.min + Vec2::new(0.0, if divided { 1.0 } else { 0.0 });
    let top = origin.y + 8.0;
    let left = origin.x + 16.0;
    let muted = theme::muted_foreground();
    let icon = action.script["icon"].as_str().unwrap_or("play");
    theme::paint_icon(
        ui,
        crate::ui::action_editor::script_icon(icon),
        Rect::from_min_size(Pos2::new(left, top + 2.0), Vec2::splat(16.0)),
        16.0,
        muted,
    );
    ui.painter().galley(
        Pos2::new(left + 24.0, top),
        action.name.clone(),
        theme::foreground(),
    );
    for (badge, place) in &action.badges {
        let chip = place.translate(origin.to_vec2());
        ui.painter().rect_stroke(
            chip,
            CornerRadius::same(4),
            Stroke::new(1.0, theme::alpha(theme::border(), 0.6)),
            StrokeKind::Inside,
        );
        widgets::text(
            ui,
            Pos2::new(chip.left() + 6.0, chip.top() + 0.5),
            badge,
            font(11.0, Weight::Regular),
            muted,
            16.0,
        );
    }
    let end = origin + action.command.to_vec2();
    told(
        ui,
        Rect::from_min_max(Pos2::new(left, end.y), end + Vec2::new(0.0, 18.0)),
        ui.id().with(("action-command", &row.id)),
        &row.description,
        theme::mono(12.0),
        theme::alpha(muted, 0.8),
        None,
    );
    let right = rect.right() - 16.0;
    let center = rect.center().y + if divided { 0.5 } else { 0.0 };
    let gear = Rect::from_min_size(Pos2::new(right - 24.0, center - 12.0), Vec2::splat(24.0));
    let hovered = ui.rect_contains_pointer(rect);
    let (id, name) = (("action-edit", &row.id), format!("Edit {}", row.title));
    let clicked =
        widgets::icon_button_while(hovered, ui, gear, id, "settings", 14.0, &name).clicked();
    if let Some(label) = action.shortcut.clone() {
        let at = Pos2::new(gear.left() - 8.0 - label.size().x, center - 8.0);
        ui.painter().galley(at, label, muted);
    }
    clicked
}

impl App {
    /// Opens the Project page for `project_id` (`/projects/$projectKey`).
    pub(crate) fn open_project_settings(&mut self, project_id: &str) {
        self.settings_scope.project = Some(project_id.to_owned());
        self.open_settings_page(PROJECT_PAGE);
    }

    /// The page body from `top`; returns its bottom.
    pub(crate) fn projects_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        let Some(project) = self.settings_project() else {
            // A removed project leaves for the app (`navigate({ to: "/" })`).
            if self.settings_scope.project.take().is_some() {
                self.settings_page = None;
                return top;
            }
            return self.choose_project(ui, left, top, width);
        };
        // `Alert variant="info"`.
        let hint = widgets::galley(
            ui,
            "Can't find a setting? Keep this project picked above and hop to any other settings page.",
            font(14.0, Weight::Regular),
            theme::muted_foreground(),
            20.0,
            width - 39.0 - 15.0,
        );
        let alert =
            Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, 26.0 + hint.size().y));
        ui.painter().rect(
            alert,
            CornerRadius::same(14),
            theme::alpha(theme::primary(), 0.04),
            Stroke::new(1.0, theme::alpha(theme::primary(), 0.32)),
            StrokeKind::Inside,
        );
        theme::paint_icon(
            ui,
            "info",
            Rect::from_min_size(
                Pos2::new(alert.left() + 15.0, alert.center().y - 8.0),
                Vec2::splat(16.0),
            ),
            16.0,
            theme::primary(),
        );
        ui.painter().galley(
            Pos2::new(alert.left() + 39.0, (alert.top() + 13.0).round()),
            hint,
            theme::muted_foreground(),
        );
        let mut y = alert.bottom() + 24.0;
        let mut actions: Vec<(String, RowAction)> = Vec::new();

        // Name, icon and place (`SettingsSection hideTitle`).
        let mut overview = vec![
            Row {
                id: "project-name".into(),
                title: "Name".into(),
                description:
                    "The shared name for this project group in the sidebar and thread lists.".into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Field {
                    value: project.title.clone(),
                    placeholder: String::new(),
                    width: 256.0,
                },
            },
            Row {
                id: "project-icon".into(),
                title: "Project icon".into(),
                description: icon_description(&project),
                status: None,
                layers: false,
                reset: project.project_icon.is_some() || project.favicon_path.is_some(),
                control: Control::ProjectIcon(Box::new(project.clone())),
            },
        ];
        // An older server drops both.
        if self.capability("projectOrganization") {
            let row = |id: &str, title: &str, about: &str, control| Row {
                id: id.into(),
                title: title.into(),
                description: about.into(),
                status: None,
                layers: false,
                reset: false,
                control,
            };
            let archived = project.archived_at.is_some();
            let (about, label) = if archived {
                (
                    "Hidden from project pickers. Threads and files are kept.",
                    "Unarchive",
                )
            } else {
                (
                    "Hides the project from project pickers. Threads and files are kept.",
                    "Archive",
                )
            };
            overview.push(row(
                "project-pin",
                "Pin",
                "Pinned projects come first in project pickers.",
                Control::Switch(project.pinned_at.is_some()),
            ));
            overview.push(row(
                "project-archive",
                "Archive",
                about,
                Control::Button(label),
            ));
        }
        y = self.project_card(ui, (left, width), y, None, &overview, &mut actions) + 24.0;

        // `ProjectDefaultsSettings category="project"`: model and workspace.
        let defaults: Vec<Row> = self
            .general_rows()
            .into_iter()
            .filter(|row| row.id == "default-model" || row.id == "default-workspace")
            .collect();
        y = self.project_card(
            ui,
            (left, width),
            y,
            Some("New threads"),
            &defaults,
            &mut actions,
        ) + 24.0;

        // `ProjectActionsSettings`: the project's actions (read-only here).
        let scripts: Vec<Value> = self.scoped_settings()["defaultProjectScripts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut rows = vec![Row {
            id: "project-actions".into(),
            title: "Actions".into(),
            description: "Commands that run in this project's checkout or its worktree, with optional shortcuts.".into(),
            status: None,
            layers: true,
            reset: false,
            control: Control::OutlineXs { label: "Add action", icon: "plus" },
        }];
        if scripts.is_empty() {
            rows.push(Row {
                id: "project-actions-empty".into(),
                title: String::new(),
                description: String::new(),
                status: None,
                layers: false,
                reset: false,
                control: Control::None,
            });
        }
        for script in &scripts {
            rows.push(Row {
                id: format!(
                    "project-action:{}",
                    script["id"].as_str().unwrap_or_default()
                ),
                title: script["name"].as_str().unwrap_or_default().to_owned(),
                description: script["command"].as_str().unwrap_or_default().to_owned(),
                status: None,
                layers: false,
                reset: false,
                control: Control::None,
            });
        }
        y = self.project_card(ui, (left, width), y, Some("Actions"), &rows, &mut actions) + 24.0;

        // An older server has neither, and most projects have no command of their own.
        for section in [App::repositories_section, App::worktree_layout_section] {
            let bottom = section(self, ui, &project, (left, width), y);
            y = if bottom > y { bottom + 24.0 } else { y };
        }

        // Danger.
        let danger = vec![Row {
            id: "remove-project".into(),
            title: "Remove project".into(),
            description:
                "Deletes the project entry and its threads. Files on disk are not touched.".into(),
            status: None,
            layers: false,
            reset: false,
            control: Control::Destructive {
                label: "Remove project",
                icon: "trash-2",
            },
        }];
        y = self.project_card(ui, (left, width), y, Some("Danger"), &danger, &mut actions);

        for (id, action) in actions {
            self.apply_project(&project, &id, action);
        }
        y
    }

    /// The page without a project (`ProjectsSettings`): one to add, or one of those there are,
    /// where an archived one is found again.
    fn choose_project(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        let (strong, muted) = (theme::foreground(), theme::muted_foreground());
        let title = font(18.0, Weight::SemiBold);
        let regular = font(14.0, Weight::Regular);
        let lines = [
            ("Choose a project", title, strong, 24.0),
            (
                "Choose a project to manage its name, icon, checkouts and actions.",
                regular.clone(),
                muted,
                20.0,
            ),
        ];
        let mut y = top + 24.0;
        for (text, font, color, height) in lines {
            let format = widgets::format(font, color, height);
            let mut job = LayoutJob::single_section(text.to_owned(), format);
            job.wrap.max_width = width - 32.0;
            job.halign = Align::Center;
            let line = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let at = Pos2::new(left + width / 2.0, y);
            y += line.size().y + 8.0;
            ui.painter().galley(at, line, color);
        }
        let label = "Add project";
        let button = widgets::outline_button_width(ui, true, label);
        let add = Rect::from_min_size(
            Pos2::new(left + (width - button) / 2.0, y + 8.0),
            Vec2::new(button, 24.0),
        );
        let icon = Some(("folder-plus", muted));
        let round = CornerRadius::same(8);
        if widgets::outline_button(ui, add, "projects-add", icon, label, round).clicked() {
            self.toggle_palette(View::AddProject);
        }
        y = add.bottom() + 32.0;

        let mut projects: Vec<Project> = self.pickable_projects().into_iter().cloned().collect();
        let archived = self.state.projects.iter();
        projects.extend(archived.filter(|p| p.archived_at.is_some()).cloned());
        projects.retain(|project| !self.is_scratch(project) && !self.is_chats(project));
        if projects.is_empty() {
            return y;
        }
        let heading = Rect::from_min_size(Pos2::new(left + 16.0, y), Vec2::new(width - 32.0, 28.0));
        let color = theme::alpha(strong, 0.7);
        widgets::text_in(ui, heading, "Your projects", regular, color);
        y = heading.bottom() + 10.0;
        let height = 2.0 + ITEM * projects.len() as f32;
        let card = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, height));
        ui.painter().rect(
            card,
            CornerRadius::same(14),
            card_fill(),
            Stroke::new(1.0, card_border()),
            StrokeKind::Inside,
        );
        for (index, project) in projects.iter().enumerate() {
            let row = Rect::from_min_size(
                card.min + Vec2::new(1.0, 1.0 + ITEM * index as f32),
                Vec2::new(width - 2.0, ITEM),
            );
            if index > 0 {
                let line = Rect::from_min_size(row.min, Vec2::new(row.width(), 1.0));
                ui.painter().rect_filled(line, 0.0, row_divider());
            }
            if project_item(ui, row, project).clicked() {
                self.open_project_settings(&project.id);
            }
        }
        card.bottom()
    }

    /// `useProjectPin`.
    pub(crate) fn pin_project(&mut self, project_id: &str, pinned: bool) {
        let failure = if pinned {
            "Failed to pin project"
        } else {
            "Failed to unpin project"
        };
        self.dispatch_titled(projects::pin(project_id, pinned), failure);
    }

    /// A settings section on this page: optional title, then its card.
    fn project_card(
        &mut self,
        ui: &mut Ui,
        (left, width): (f32, f32),
        mut y: f32,
        title: Option<&str>,
        rows: &[Row],
        actions: &mut Vec<(String, RowAction)>,
    ) -> f32 {
        if let Some(title) = title {
            widgets::text_in(
                ui,
                Rect::from_min_size(Pos2::new(left + 16.0, y), Vec2::new(width - 32.0, 28.0)),
                title,
                font(14.0, Weight::Regular),
                theme::alpha(theme::foreground(), 0.7),
            );
            y += 28.0 + 10.0;
        }
        let laid: Vec<Option<ActionLayout>> = rows
            .iter()
            .map(|row| self.action_layout(ui, row, width - 2.0))
            .collect();
        let heights: Vec<f32> = rows
            .iter()
            .zip(&laid)
            .enumerate()
            .map(|(i, (row, action))| {
                let base = if row.id == "project-actions-empty" {
                    37.0
                } else if let Some(action) = action {
                    action.height + 1.0
                } else {
                    row_height(ui, row, width)
                };
                base - if i == 0 { 1.0 } else { 0.0 }
            })
            .collect();
        let card = Rect::from_min_size(
            Pos2::new(left, y),
            Vec2::new(width, heights.iter().sum::<f32>() + 2.0),
        );
        ui.painter().rect(
            card,
            CornerRadius::same(14),
            card_fill(),
            Stroke::new(1.0, card_border()),
            StrokeKind::Inside,
        );
        let mut row_top = card.top() + 1.0;
        for (index, ((row, height), action)) in rows.iter().zip(&heights).zip(&laid).enumerate() {
            let rect = Rect::from_min_size(
                Pos2::new(card.left() + 1.0, row_top),
                Vec2::new(width - 2.0, *height),
            );
            if index > 0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), 1.0)),
                    0.0,
                    row_divider(),
                );
            }
            if row.id == "project-actions-empty" {
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(rect.left() + 16.0, rect.top() + 1.0), rect.max),
                    "No actions configured.",
                    font(14.0, Weight::Regular),
                    theme::muted_foreground(),
                );
            } else if let Some(action) = action {
                if action_row(ui, rect, row, action, index > 0) {
                    actions.push((row.id.clone(), RowAction::Click));
                }
            } else {
                if let Some(action) = self.settings_row(ui, rect, row, index > 0) {
                    actions.push((row.id.clone(), action));
                }
            }
            row_top += height;
        }
        card.bottom()
    }

    /// The row of a project's action; none for another row.
    fn action_layout(&self, ui: &Ui, row: &Row, width: f32) -> Option<ActionLayout> {
        let script_id = row.id.strip_prefix("project-action:")?;
        let project = self.settings_project()?;
        let scripts = self.project_scripts(&project.id);
        let script = scripts.into_iter().find(|s| s["id"] == script_id)?;
        let shortcut = crate::ui::action_editor::script_command(script_id).and_then(|command| {
            let keybindings = &self.state.config["keybindings"];
            crate::ui::action_editor::shortcut_label_for(keybindings, &command)
        });
        let muted = theme::muted_foreground();
        let shortcut = shortcut.map(|label| {
            let small = font(12.0, Weight::Regular);
            widgets::galley(ui, &label, small, muted, 16.0, f32::INFINITY)
        });
        // The gear, the shortcut, then the text, which keeps clear of a usual shortcut where that
        // leaves it a line.
        let shortcut_width = shortcut.as_ref().map_or(0.0, |label| label.size().x);
        let left = 16.0 + 24.0;
        let taken = 24.0 + 8.0 + shortcut_width + 12.0;
        let usual = width - 16.0 - taken.max(120.0);
        let end = if usual - left < TEXT_MIN {
            width - 16.0 - taken
        } else {
            usual
        };

        let name = widgets::galley(
            ui,
            &row.title,
            font(14.0, Weight::Medium),
            theme::foreground(),
            20.0,
            end - left,
        );
        // The badges follow the last line of the name.
        let last_line = name.rows.last().map_or(0.0, |line| line.size.x);
        let last_top = 8.0 + name.size().y - 20.0;
        let mut flow = Flow::new(Pos2::new(left, last_top), end, 20.0);
        flow.place(last_line, 8.0);
        let setup = (script["runOnWorktreeCreate"] == true).then_some("setup");
        let preview = script["previewUrl"].is_string();
        let preview = preview.then_some("preview · desktop only");
        let badges = setup.into_iter().chain(preview).map(|badge| {
            let width = widgets::text_width(ui, badge, font(11.0, Weight::Regular)) + 12.0;
            let at = flow.place(width, 8.0) + Vec2::new(0.0, 1.5);
            (badge, Rect::from_min_size(at, Vec2::new(width, 17.0)))
        });
        let badges = badges.collect();
        let command = Pos2::new(end, flow.top() + 24.0);
        Some(ActionLayout {
            script,
            name,
            badges,
            shortcut,
            command,
            height: command.y + 18.0 + 8.0,
        })
    }

    fn apply_project(&mut self, project: &Project, id: &str, action: RowAction) {
        match (id, action) {
            // `renameGroup`: a trimmed, non-empty, changed title.
            ("project-name", RowAction::Text(title)) => {
                let title = title.trim().to_owned();
                if title.is_empty() {
                    self.notify(
                        crate::ui::toasts::Kind::Warning,
                        "Project title cannot be empty",
                    );
                } else if title != project.title {
                    self.dispatch(json!({
                        "type": "project.update",
                        "commandId": uuid::Uuid::new_v4().to_string(),
                        "projectId": project.id,
                        "title": title,
                    }));
                }
            }
            ("project-icon", RowAction::Reset) => self.dispatch(json!({
                "type": "project.update",
                "commandId": uuid::Uuid::new_v4().to_string(),
                "projectId": project.id,
                "faviconPath": null,
                "projectIcon": null,
            })),
            ("project-icon", RowAction::Select(button)) if button == "Choose icon" => {
                self.open_icon_picker(project);
            }
            ("project-icon", RowAction::Select(_)) => {
                self.toggle_palette(View::Favicon(project.id.clone()));
            }
            ("project-pin", RowAction::Toggle(pinned)) => self.pin_project(&project.id, pinned),
            ("project-archive", RowAction::Click) => {
                let archived = project.archived_at.is_none();
                let failure = if archived {
                    "Failed to archive project"
                } else {
                    "Failed to unarchive project"
                };
                self.dispatch_titled(projects::archive(&project.id, archived), failure);
            }
            ("project-actions", RowAction::Click) => self.open_action_editor(&project.id, None),
            (id, RowAction::Click) if id.starts_with("project-action:") => {
                let script_id = &id["project-action:".len()..];
                let script = self
                    .project_scripts(&project.id)
                    .into_iter()
                    .find(|s| s["id"] == script_id);
                if let Some(script) = script {
                    self.open_action_editor(&project.id, Some(&script));
                }
            }
            ("remove-project", RowAction::Click) => {
                // `removeMembers` for the whole (single-member) project.
                let threads = self
                    .state
                    .threads
                    .iter()
                    .filter(|t| {
                        t.project_id == project.id && t.archived_at.is_none() && t.is_listed()
                    })
                    .count();
                let title = if threads > 0 {
                    format!(
                        "Remove project \"{}\" and delete its {threads} thread{}?",
                        project.title,
                        if threads == 1 { "" } else { "s" }
                    )
                } else {
                    format!("Remove project \"{}\"?", project.title)
                };
                let mut lines = vec![format!("Path: {}", project.workspace_root)];
                if let Some(label) = self.state.config["environment"]["label"].as_str() {
                    lines.push(format!("Environment: {label}"));
                }
                lines.push(if threads > 0 {
                    "This permanently clears conversation history for those threads and any archived threads.".into()
                } else {
                    "This permanently clears any archived conversation history.".into()
                });
                lines.push("This removes only the project entries, not the files on disk.".into());
                lines.push("This action cannot be undone.".into());
                self.confirm = Some(Confirm {
                    title,
                    message: lines.join("\n"),
                    confirm_label: "Remove",
                    command: json!({
                        "type": "project.delete",
                        "commandId": uuid::Uuid::new_v4().to_string(),
                        "projectId": project.id,
                        "force": true,
                    }),
                    more: Vec::new(),
                });
            }
            (id, action) => self.apply_general(id, action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_descriptions_follow_upstream() {
        let mut project = Project::default();
        assert_eq!(icon_description(&project), "Automatic");
        project.favicon_path = Some("public/icon.svg".into());
        assert_eq!(icon_description(&project), "public/icon.svg");
        project.project_icon = Some(json!({"kind": "monogram", "text": "T3", "color": "indigo"}));
        assert_eq!(icon_description(&project), "T3 · indigo");
        project.project_icon = Some(
            json!({"kind": "lucide", "name": "folder-code", "color": "pink", "monogramText": "DX"}),
        );
        assert_eq!(icon_description(&project), "DX · pink");
    }
}
