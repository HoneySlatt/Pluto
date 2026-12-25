//! The dialog that creates and edits a task (`ScheduledTaskEditorDialog`).

use std::collections::BTreeSet;

use eframe::egui::{Id, Rect, Ui};
use serde_json::json;

use super::parts::{
    CONTROL, Dialog, Field, GAP, Said, label, labeled, line, note, pair, select, switch_line,
    text_area, toggles, trigger,
};
use super::webhook::{self, Live};
use super::{Draft, HOLD, Mode, Rotation, WEEKDAY_ORDER, WEEKDAY_SHORT};
use crate::app::App;
use crate::theme;
use crate::ui::settings_parts;

/// `DEFAULT_WEBHOOK_PROMPT`.
const DEFAULT_WEBHOOK_PROMPT: &str = "Handle this webhook:\n{{body}}";
const SECRET_LOST: &str = "The connection dropped, and took the secret you typed. Type it again \
    before you save.";
const MODEL_MENU: &str = "scheduled-model";
const WORKSPACES: [(&str, &str); 3] = [
    ("worktree", "Create a new worktree"),
    ("root", "Use the project checkout"),
    ("existing_worktree", "Use a specific checkout"),
];

/// What the form chooses among, as this frame finds it.
struct Choices {
    /// Their ids and titles.
    projects: Vec<(String, String)>,
    /// The model chosen, and its agent's icon.
    model: Option<(String, Option<&'static str>)>,
    offers_once: bool,
}

impl App {
    /// The editor, the confirmation it may ask for, and what they decide.
    pub(super) fn scheduled_editor_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut draft) = self.scheduled.editor.take() else {
            return;
        };
        let task = draft.editing.as_ref();
        if let Some(task) = task.and_then(|id| self.scheduled.task(id)) {
            draft.follow(task);
        }
        let live = self.scheduled_task_live(&draft);
        let choices = self.scheduled_choices(&draft, &live);
        let mut open = self.open_menu.take();
        let mut asked = draft.rotation == Some(Rotation::Asked);
        if asked && (!live.rotates() || live.refused(&draft)) {
            // There is nothing left to replace, or no way to.
            draft.rotation = None;
            asked = false;
        }
        let menu = open.as_deref().is_some_and(|menu| menu != HOLD);
        let editing = draft.editing.is_some();
        let busy = draft.saving.is_some();
        let words = match (busy, editing) {
            (true, _) => "Saving\u{2026}",
            (false, true) => "Save task",
            (false, false) => "Create task",
        };
        let error = draft.error.take();
        let lacks_secret = draft.lacks_secret();
        let saves = !busy && live.stopped.is_none() && !live.refused(&draft) && !lacks_secret;
        let mut notices = Vec::new();
        if let Some(clash) = clash(&draft) {
            notices.push(clash);
        }
        if lacks_secret {
            notices.push(SECRET_LOST.into());
        }
        let notice = notices.join("\n");
        let dialog = Dialog {
            id: "scheduled-task-editor",
            page: "form",
            title: if editing { "Edit task" } else { "New task" },
            about: "Run a prompt automatically on an interval, at a fixed time, once at a set \
                    date, or when a webhook is called.",
            width: 576.0,
            closes: !busy,
            covered: menu || asked,
            notice: Some(notice.as_str()).filter(|notice| !notice.is_empty()),
            problem: error.as_deref().or(live.stopped),
            buttons: [("Cancel", !busy), (words, saves)],
        };
        let mut models = None;
        let said = dialog.show(ui, screen, |ui| {
            if busy {
                // What was typed now would go with the form once it is saved.
                ui.disable();
            }
            Some(form(
                ui,
                &mut draft,
                &live,
                &choices,
                &mut open,
                &mut models,
            ))
        });
        draft.error = error;
        self.open_menu = open;
        if let Some(anchor) = models {
            self.scheduled_model_picker(ui, anchor, &mut draft);
        }
        if asked {
            let about = "The current URL stops working at once. Whatever calls it needs the new \
                         one.";
            let title = "Rotate this webhook URL?";
            let said = settings_parts::confirm(ui, screen, title, about, "Rotate");
            if said.is_some() {
                draft.rotation = None;
            }
            if said == Some(settings_parts::Said::Go) {
                self.rotate_webhook(&mut draft);
            }
        }
        match said {
            Some(Said::Close | Said::Button(0)) => return,
            Some(Said::Button(_)) => self.save_scheduled_task(&mut draft, &live),
            None => {}
        }
        self.scheduled.editor = Some(draft);
    }

    fn scheduled_choices(&self, draft: &Draft, live: &Live) -> Choices {
        // The project chosen, and the task's own, stay listed after they are archived.
        let saved = live.task.as_ref().map(|task| &task["projectId"]);
        let kept = self.state.projects.iter().filter(|project| {
            let own = saved.is_some_and(|id| *id == project.id);
            project.archived_at.is_some() && (own || project.id == draft.project_id)
        });
        let scope = self.settings_project_ref();
        let projects = self
            .pickable_projects()
            .into_iter()
            .chain(kept)
            .filter(|project| scope.is_none_or(|scope| scope.id == project.id))
            .map(|project| (project.id.clone(), project.title.clone()))
            .collect();
        Choices {
            projects,
            model: draft.model.as_ref().map(|model| self.model_label(model)),
            offers_once: self.capability("oneTimeSchedules"),
        }
    }

    fn scheduled_model_picker(&mut self, ui: &mut Ui, anchor: Rect, draft: &mut Draft) {
        let selection = draft.model.clone().unwrap_or_default();
        let chosen = self.model_picker_popup(ui, anchor, MODEL_MENU, selection, true, false, None);
        if let Some(chosen) = chosen {
            draft.model = Some(chosen);
        }
    }

    /// `submit`: checks the draft, then `scheduledTasks.upsert`.
    fn save_scheduled_task(&mut self, draft: &mut Draft, live: &Live) {
        draft.trim();
        let project_known = self.state.projects.iter().any(|p| p.id == draft.project_id);
        let Some(model) = draft
            .model
            .clone()
            .filter(|_| !draft.title.is_empty() && !draft.prompt.is_empty() && project_known)
        else {
            draft.error = Some("Add a title, prompt, project, and model.".into());
            return;
        };
        let schedule = match draft.schedule_to_send(live) {
            Ok(schedule) => schedule,
            Err(error) => {
                draft.error = Some(error);
                return;
            }
        };
        let place = &draft.place;
        if place.kind == "existing_worktree" && place.path.is_empty() {
            draft.error = Some("Enter the path of the checkout to run in.".into());
            return;
        }
        let workspace = match place.kind {
            "root" => json!({"type": "root"}),
            "existing_worktree" => {
                json!({"type": "existing_worktree", "worktreePath": place.path})
            }
            _ => json!({"type": "worktree", "baseRef": place.base_ref,
                "startFromOrigin": place.from_origin}),
        };
        let mut input = json!({
            "title": draft.title,
            "prompt": draft.prompt,
            "enabled": draft.enabled,
            "schedule": schedule,
            "projectId": draft.project_id,
            "threadId": draft.thread_id,
            "workspaceStrategy": workspace,
            "modelSelection": model,
            "runtimeMode": draft.runtime_mode,
            "interactionMode": draft.interaction_mode,
            "creationSource": "web",
        });
        if let Some(id) = &draft.editing {
            input["id"] = json!(id);
            input["requireExisting"] = json!(true);
        }
        let request = self.scheduled.next_request();
        draft.error = None;
        draft.saving = Some(request);
        self.send_request(
            format!("scheduled-upsert:{request}"),
            "scheduledTasks.upsert",
            input,
        );
    }
}

/// What a save would write over a change made elsewhere since the form opened, in words.
fn clash(draft: &Draft) -> Option<String> {
    let names = draft.clashes();
    let (last, others) = names.split_last()?;
    let names = if others.is_empty() {
        (*last).to_owned()
    } else {
        format!("{} and {last}", others.join(", "))
    };
    Some(format!(
        "This task changed on the server while the form was open. Saving replaces its {names} with \
         yours."
    ))
}

/// The fields, from the top down. Returns the first, where the keyboard begins; `models` is where
/// the model picker opens.
fn form(
    ui: &mut Ui,
    draft: &mut Draft,
    live: &Live,
    choices: &Choices,
    open: &mut Option<String>,
    models: &mut Option<Rect>,
) -> Id {
    let title = Field {
        id: Id::new("scheduled-task-title"),
        name: "Name",
        example: "e.g. Check for Sentry issues",
        secret: false,
    };
    labeled(ui, title.name, "", &title, &mut draft.title);
    ui.add_space(GAP);
    place(ui, draft, choices, open);
    ui.add_space(GAP);
    label(ui, "Prompt", "");
    let example = "What should the agent do each time this runs?";
    let prompt = Id::new("scheduled-task-prompt");
    text_area(ui, prompt, "Prompt", example, 128.0, &mut draft.prompt);
    ui.add_space(GAP);
    label(ui, "Model", "");
    let rect = line(ui, CONTROL);
    let (model, icon) = match &choices.model {
        Some((model, icon)) => (model.as_str(), *icon),
        None => ("Select a model", None),
    };
    if trigger(ui, rect, Id::new(MODEL_MENU), "Model", model, icon) {
        *open = Some(MODEL_MENU.into());
    }
    *models = Some(rect);
    ui.add_space(GAP);
    schedule(ui, draft, live, choices);
    if draft.timing.mode == Mode::Webhook && !live.refused(draft) {
        ui.add_space(12.0);
        webhook::fields(ui, draft, live, open);
    }
    ui.add_space(GAP);
    switch_line(
        ui,
        "scheduled-enabled",
        "Enabled",
        "Disabled tasks stay saved but do not run.",
        &mut draft.enabled,
    );
    title.id
}

/// The project, and what of it a run works in.
fn place(ui: &mut Ui, draft: &mut Draft, choices: &Choices, open: &mut Option<String>) {
    pair(ui, |ui, index| match index {
        0 => {
            label(ui, "Project", "");
            let rect = line(ui, CONTROL);
            let projects = choices.projects.iter();
            let projects: Vec<_> = projects
                .map(|(id, title)| (title.as_str(), *id == draft.project_id))
                .collect();
            let chosen = projects.iter().find(|(_, chosen)| *chosen);
            let chosen = chosen.map_or("Select a project", |(title, _)| title);
            let menu = "scheduled-project";
            let picked = select(ui, rect, open, menu, "Project", chosen, &projects);
            if let Some(picked) = picked {
                draft.project_id.clone_from(&choices.projects[picked].0);
            }
        }
        _ => {
            label(ui, "Workspace", "");
            let rect = line(ui, CONTROL);
            let modes = WORKSPACES.map(|(kind, words)| (words, kind == draft.place.kind));
            let chosen = modes.iter().find(|(_, chosen)| *chosen);
            let chosen = chosen.map_or("", |(words, _)| words);
            let menu = "scheduled-workspace";
            if let Some(picked) = select(ui, rect, open, menu, "Workspace", chosen, &modes) {
                draft.place.kind = WORKSPACES[picked].0;
            }
        }
    });
    let place = &mut draft.place;
    match place.kind {
        "worktree" => {
            ui.add_space(GAP);
            let field = Field {
                id: Id::new("scheduled-task-base-ref"),
                name: "Base branch",
                example: "main",
                secret: false,
            };
            labeled(ui, field.name, "", &field, &mut place.base_ref);
            ui.add_space(12.0);
            let origin = &mut place.from_origin;
            switch_line(ui, "scheduled-origin", "Start from origin", "", origin);
        }
        "existing_worktree" => {
            ui.add_space(GAP);
            let field = Field {
                id: Id::new("scheduled-task-checkout"),
                name: "Checkout path",
                example: "/path/to/checkout",
                secret: false,
            };
            labeled(ui, field.name, "", &field, &mut place.path);
        }
        _ => {}
    }
}

/// The kind of schedule, and the fields of the kinds that have a time.
fn schedule(ui: &mut Ui, draft: &mut Draft, live: &Live, choices: &Choices) {
    let muted = theme::muted_foreground();
    label(ui, "Schedule", "");
    let timing = &mut draft.timing;
    let mut kinds = vec![(Mode::Fixed, "At a time")];
    // Older servers refuse one-time schedules.
    if choices.offers_once || timing.mode == Mode::Once {
        kinds.push((Mode::Once, "Once"));
    }
    kinds.extend([
        (Mode::Interval, "Every interval"),
        (Mode::Webhook, "On webhook"),
    ]);
    let texts = kinds.iter().map(|(mode, words)| {
        let refused = *mode == Mode::Webhook && live.denied.is_some();
        let on = timing.mode == *mode;
        (*words, on, !refused || on)
    });
    let texts: Vec<_> = texts.collect();
    if let Some(chosen) = toggles(ui, "scheduled-mode", 10.0, &texts) {
        timing.mode = kinds[chosen].0;
        if timing.mode == Mode::Webhook && draft.prompt.trim().is_empty() {
            draft.prompt = DEFAULT_WEBHOOK_PROMPT.into();
        }
        if timing.mode == Mode::Once && timing.run_at.is_empty() {
            let next = chrono::Local::now() + chrono::Duration::hours(1);
            timing.run_at = next.format("%Y-%m-%d %H:00").to_string();
        }
    }
    let hook = timing.mode == Mode::Webhook;
    if let Some(denied) = &live.denied {
        ui.add_space(12.0);
        let more = " Switch this task to a time or an interval, or turn it off, to save it.";
        let text = format!("{denied}{}", if hook { more } else { "" });
        note(ui, &text, 12.0, theme::warning_foreground());
    }
    if !hook && live.listens() {
        ui.add_space(12.0);
        webhook::leaving(ui);
    }
    if !hook {
        ui.add_space(12.0);
    }
    match timing.mode {
        Mode::Fixed => {
            let field = Field {
                id: Id::new("scheduled-task-time"),
                name: "Run at",
                example: "09:00",
                secret: false,
            };
            pair(ui, |ui, index| match index {
                0 => labeled(ui, field.name, "", &field, &mut timing.time_of_day),
                _ => {
                    label(ui, "On", "");
                    weekdays(ui, &mut timing.weekdays);
                }
            });
        }
        Mode::Once => {
            let field = Field {
                id: Id::new("scheduled-task-run-at"),
                name: "Run at",
                example: "2027-01-31 09:00",
                secret: false,
            };
            labeled(ui, field.name, "", &field, &mut timing.run_at);
        }
        Mode::Interval => {
            let field = Field {
                id: Id::new("scheduled-task-interval"),
                name: "Run every",
                example: "15",
                secret: false,
            };
            let minutes = &mut timing.interval_minutes;
            labeled(ui, field.name, "minutes", &field, minutes);
        }
        Mode::Unknown => {
            let text = "Pluto does not know this schedule. Saving keeps it as it is.";
            note(ui, text, 12.0, muted);
        }
        Mode::Webhook => {}
    }
}

/// The days a task runs on. One at least stays.
fn weekdays(ui: &mut Ui, chosen: &mut BTreeSet<u64>) {
    let days = WEEKDAY_ORDER.map(|day| {
        let on = chosen.contains(&day);
        (WEEKDAY_SHORT[day as usize], on, true)
    });
    let Some(clicked) = toggles(ui, "scheduled-day", 6.0, &days) else {
        return;
    };
    let day = WEEKDAY_ORDER[clicked];
    if chosen.insert(day) {
        return;
    }
    if chosen.len() > 1 {
        chosen.remove(&day);
    }
}
