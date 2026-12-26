//! Projects (`#projects`), a project (`#project`, after the desktop's
//! `projects_page.rs`): its threads, its New threads defaults
//! (`projectSettingsOverrides`) with their choice sheets, and its removal
//! (`removeMembers`'s confirmation, `project.delete`).

use pluto_core::notifications::{Status, status};
use serde_json::{Value, json};

use crate::badge::{Badge, badge};
use crate::session::older::OlderThreads;
use crate::session::{Session, last_activity};
use crate::views::asks_user;
use crate::{App, Core, catalog};

use crate::catalog::WORKSPACES;

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ProjectRow {
    pub badge: Badge,
    pub root: String,
    pub threads: u32,
    /// Threads that wait on the user: an approval, an answer, something to do.
    pub waiting: u32,
    pub working: u32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ProjectThread {
    pub id: String,
    pub title: String,
    /// `branch · state`.
    pub line: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ProjectView {
    pub badge: Badge,
    pub root: String,
    pub threads: Vec<ProjectThread>,
    /// Those below, when the list lacks some.
    pub older: Option<OlderThreads>,
    /// The New threads defaults' labels ("Default" when not overridden).
    pub model: String,
    pub model_mark: Option<String>,
    pub access: String,
    pub workspace: String,
}

/// A choice of a default: its value, label and detail.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DefaultOption {
    pub value: String,
    pub label: String,
    pub detail: String,
    pub checked: bool,
}

/// A project's New threads default sheet: Default first, then the
/// options, or the models by provider.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ProjectSettingView {
    /// No override: Default is checked.
    pub default: bool,
    pub options: Vec<DefaultOption>,
    pub groups: Vec<catalog::ModelGroup>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RemoveProjectView {
    pub title: String,
    /// The confirmation's lines, the question first.
    pub lines: Vec<String>,
}

/// A project's `projectSettingsOverrides` entry.
pub fn overrides(settings: &Value, project: &str) -> Value {
    let value = &settings["projectSettingsOverrides"][project];
    if value.is_object() {
        value.clone()
    } else {
        json!({})
    }
}

fn label_of(value: &str) -> &'static str {
    WORKSPACES
        .iter()
        .find(|o| o.0 == value)
        .map(|o| o.1)
        .unwrap_or(WORKSPACES[0].1)
}

/// The code models by provider, `current` checked (`ModelList`).
pub fn model_groups(
    session: &Session,
    current: Option<&pluto_core::model::ModelSelection>,
) -> Vec<catalog::ModelGroup> {
    catalog::model_groups(session.providers(), false, current)
}

/// Writes the project's override `key` (or removes it for Default), at
/// once here and on the server.
fn write_override(session: &mut Session, project: &str, key: &str, value: Option<Value>) {
    let mut entry = overrides(session.settings(), project);
    match value {
        Some(value) => entry[key] = value,
        None => {
            if let Some(map) = entry.as_object_mut() {
                map.remove(key);
            }
        }
    }
    let entry = if entry.as_object().is_some_and(|m| m.is_empty()) {
        Value::Null
    } else {
        entry
    };
    let settings = &mut session.state.config["settings"];
    if !settings.is_object() {
        *settings = json!({});
    }
    if !settings["projectSettingsOverrides"].is_object() {
        settings["projectSettingsOverrides"] = json!({});
    }
    if let Some(all) = settings["projectSettingsOverrides"].as_object_mut() {
        if entry.is_null() {
            all.remove(project);
        } else {
            all.insert(project.to_owned(), entry.clone());
        }
    }
    session.request(
        "settings:projectSettingsOverrides",
        "server.updateSettings",
        json!({"patch": {"projectSettingsOverrides": {project: entry}}}),
    );
}

fn project_view(app: &App, id: &str) -> Option<ProjectView> {
    let s = &app.session;
    let project = s.state.project(id).filter(|p| p.archived_at.is_none())?;
    let now = chrono::Utc::now();
    let threads = s
        .listed(false)
        .into_iter()
        .filter(|t| t.project_id == id)
        .map(|t| {
            let state = match status(&t) {
                Status::Approval => "Approval".to_owned(),
                Status::Input => "Input".to_owned(),
                Status::Working => "Working".to_owned(),
                Status::Waiting => "Waiting".to_owned(),
                Status::Failed | Status::Limited | Status::Ready => {
                    crate::times::relative_time(last_activity(&t), now)
                }
            };
            let branch = t
                .branch
                .clone()
                .map(|b| format!("{b} · "))
                .unwrap_or_default();
            ProjectThread {
                id: t.id.clone(),
                title: t.title.clone(),
                line: format!("{branch}{state}"),
            }
        })
        .collect();
    let entry = overrides(s.settings(), id);
    let (model, model_mark) = catalog::selection(&entry["defaultModelSelection"])
        .map(|m| {
            let (label, driver) = catalog::label(s.providers(), &m);
            (label, catalog::mark(&driver).map(str::to_owned))
        })
        .unwrap_or_else(|| ("Default".into(), None));
    Some(ProjectView {
        badge: badge(project),
        root: project.workspace_root.clone(),
        threads,
        older: s.older_threads(Some(id)),
        model,
        model_mark,
        access: entry["defaultRuntimeMode"]
            .as_str()
            .map(|m| catalog::access(m).1)
            .unwrap_or("Default")
            .into(),
        workspace: entry["defaultThreadEnvMode"]
            .as_str()
            .map(label_of)
            .unwrap_or("Default")
            .into(),
    })
}

/// The threads of `project` that the list leaves out.
fn unlisted(session: &Session, project: &str) -> u32 {
    session.state.count_unlisted(|id| id == project) as u32
}

fn remove_view(app: &App, project: &str) -> RemoveProjectView {
    let s = &app.session;
    let found = s.state.project(project);
    let title = found.map(|p| p.title.clone()).unwrap_or_default();
    let root = found.map(|p| p.workspace_root.clone()).unwrap_or_default();
    let threads = s
        .state
        .threads
        .iter()
        // Those the phone lists (`Session::listed`).
        .filter(|t| t.project_id == project && t.archived_at.is_none() && !t.is_subagent())
        .count() as u32
        + unlisted(s, project);
    let heading = if threads > 0 {
        format!(
            "Remove project \"{title}\" and delete its {threads} thread{}?",
            if threads == 1 { "" } else { "s" }
        )
    } else {
        format!("Remove project \"{title}\"?")
    };
    let mut lines = vec![heading, format!("Path: {root}")];
    if let Some(label) = s.state.config["environment"]["label"].as_str() {
        lines.push(format!("Environment: {label}"));
    }
    lines.push(if threads > 0 {
        "This permanently clears conversation history for those threads and any archived threads."
            .into()
    } else {
        "This permanently clears any archived conversation history.".into()
    });
    lines.push("This removes only the project entries, not the files on disk.".into());
    lines.push("This action cannot be undone.".into());
    RemoveProjectView { title, lines }
}

#[uniffi::export]
impl Core {
    /// Projects: one row per code project with its threads and state.
    pub fn projects(&self) -> Vec<ProjectRow> {
        self.read(|app| {
            let s = &app.session;
            let listed = s.listed(false);
            s.code_projects()
                .into_iter()
                .map(|p| {
                    let threads: Vec<_> = listed.iter().filter(|t| t.project_id == p.id).collect();
                    ProjectRow {
                        badge: badge(p),
                        root: p.workspace_root.clone(),
                        threads: threads.len() as u32 + unlisted(s, &p.id),
                        waiting: threads.iter().filter(|t| asks_user(t)).count() as u32,
                        working: threads
                            .iter()
                            .filter(|t| status(t) == Status::Working)
                            .count() as u32,
                    }
                })
                .collect()
        })
    }

    /// A project's page; `None` once it was removed or archived.
    pub fn project(&self, id: String) -> Option<ProjectView> {
        self.read(|app| project_view(app, &id))
    }

    /// New thread from a project's page: the Code draft in that project,
    /// its workspace and base back to the defaults.
    pub fn project_new_thread(&self, id: String) {
        self.update(|app, _| {
            app.drafts.project = Some(id);
            app.drafts.worktree = None;
            app.drafts.base = None;
            app.session.chat = false;
            app.session.select(None);
            app.session.keep_place(None);
        });
    }

    /// A New threads default's sheet (`model`, `access` or `workspace`).
    pub fn project_setting(&self, project: String, field: String) -> ProjectSettingView {
        self.read(|app| {
            let s = &app.session;
            let entry = overrides(s.settings(), &project);
            match field.as_str() {
                "model" => {
                    let current = catalog::selection(&entry["defaultModelSelection"]);
                    ProjectSettingView {
                        default: current.is_none(),
                        options: Vec::new(),
                        groups: model_groups(s, current.as_ref()),
                    }
                }
                "access" => {
                    let current = entry["defaultRuntimeMode"].as_str();
                    ProjectSettingView {
                        default: current.is_none(),
                        options: catalog::ACCESS
                            .iter()
                            .map(|(value, label, _, detail)| DefaultOption {
                                value: (*value).into(),
                                label: (*label).into(),
                                detail: (*detail).into(),
                                checked: current == Some(*value),
                            })
                            .collect(),
                        groups: Vec::new(),
                    }
                }
                _ => {
                    let current = entry["defaultThreadEnvMode"].as_str();
                    ProjectSettingView {
                        default: current.is_none(),
                        options: WORKSPACES
                            .iter()
                            .map(|(value, label, detail)| DefaultOption {
                                value: (*value).into(),
                                label: (*label).into(),
                                detail: (*detail).into(),
                                checked: current == Some(*value),
                            })
                            .collect(),
                        groups: Vec::new(),
                    }
                }
            }
        })
    }

    /// Sets a project's default `field` to `value` (`access`, `workspace`),
    /// or back to Default with `None`.
    pub fn set_project_setting(&self, project: String, field: String, value: Option<String>) {
        let key = match field.as_str() {
            "model" => "defaultModelSelection",
            "access" => "defaultRuntimeMode",
            _ => "defaultThreadEnvMode",
        };
        self.update(|app, _| {
            write_override(&mut app.session, &project, key, value.map(Value::String));
        });
    }

    /// Sets a project's default model.
    pub fn set_project_model(&self, project: String, instance_id: String, model: String) {
        self.update(|app, _| {
            let selection = pluto_core::model::ModelSelection {
                instance_id,
                model,
                options: None,
            };
            write_override(
                &mut app.session,
                &project,
                "defaultModelSelection",
                Some(catalog::wire(&selection)),
            );
        });
    }

    /// The removal's confirmation. `remove_project` agrees to the threads
    /// that the last one counted.
    pub fn remove_project_view(&self, project: String) -> RemoveProjectView {
        // Nothing changes on screen: no notification.
        let mut app = self.hub.lock();
        let removal = pluto_core::projects::remove(&app.session.state, &project);
        app.session.removal = Some(removal);
        remove_view(&app, &project)
    }

    /// Removes a project and its threads (`project.delete`, forced); the key
    /// to follow (`reply_state`). Refused when the project gained a thread
    /// since its confirmation: it is shown again, with the new count.
    pub fn remove_project(&self, project: String) -> String {
        self.update(|app, _| {
            let session = &mut app.session;
            let removal = session.removal.take();
            let removal = removal
                .filter(|removal| removal["projectId"] == project.as_str())
                .unwrap_or_else(|| pluto_core::projects::remove(&session.state, &project));
            let key = format!("project-removal:{project}");
            session.request(key.clone(), "projects.mutate", removal);
            key
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_the_last_override_clears_the_entry() {
        let mut session = Session::new(crate::prefs::Prefs::load(None));
        write_override(&mut session, "p", "defaultRuntimeMode", Some(json!("auto")));
        assert_eq!(
            session.settings()["projectSettingsOverrides"]["p"]["defaultRuntimeMode"],
            "auto"
        );
        write_override(&mut session, "p", "defaultRuntimeMode", None);
        assert!(session.settings()["projectSettingsOverrides"]["p"].is_null());
        assert_eq!(label_of("worktree"), "New worktree");
        assert_eq!(label_of("nope"), "Local checkout");
    }

    /// Its page closes as that of a removed one: it offers a new thread there.
    #[test]
    fn an_archived_project_has_no_page() {
        struct Silent;
        impl crate::Listener for Silent {
            fn changed(&self) {}
        }
        let core = Core::new(String::new(), true, std::sync::Arc::new(Silent));
        core.update(|app, _| {
            app.session = crate::compose::tests::session_with_an_archived_project();
        });
        let listed = core.projects().into_iter().map(|row| row.badge.project_id);
        assert_eq!(listed.collect::<Vec<_>>(), ["q", "s"]);
        assert!(core.project("q".into()).is_some());
        assert!(core.project("old".into()).is_none());
        let choices = core.project_choices().into_iter();
        let choices: Vec<_> = choices.map(|c| (c.badge.project_id, c.checked)).collect();
        assert_eq!(choices, [("q".into(), false), ("s".into(), true)]);
    }

    #[test]
    fn removing_a_project_counts_its_listed_threads() {
        struct Silent;
        impl crate::Listener for Silent {
            fn changed(&self) {}
        }
        let core = Core::new(String::new(), true, std::sync::Arc::new(Silent));
        core.update(|app, _| {
            let thread = |id: &str, lineage: Value| {
                json!({"id": id, "projectId": "p", "title": id, "lineage": lineage})
            };
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
                "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
                "threads": [
                    thread("main", json!({})),
                    thread("agent", json!({"relationshipToParent": "subagent"})),
                    thread("side", json!({"relationshipToParent": "fork", "sideChat": true})),
                    thread("step", json!({"workflowStep": true}))]}});
            app.session.state.shell(&shell).unwrap();
        });
        let view = core.remove_project_view("p".into());
        assert_eq!(
            view.lines[0],
            "Remove project \"Demo\" and delete its 3 threads?"
        );
    }

    /// A thread that joined between the sheet and the tap was not agreed to: the server refuses,
    /// and the sheet asks again with the new count.
    #[test]
    fn removing_a_project_names_the_threads_its_sheet_counted() {
        use crate::session::fake_server::{core, online};
        let core = core();
        let server = online(&core);
        // Neither server takes a project's command among the threads'.
        let removal = || {
            let mut sent = server.requests();
            assert_eq!(sent.len(), 1, "{sent:?}");
            let (key, method, mut payload) = sent.remove(0);
            assert_eq!(method, "projects.mutate");
            assert!(
                payload
                    .as_object_mut()
                    .unwrap()
                    .remove("commandId")
                    .is_some()
            );
            (key, payload)
        };
        let thread = |id: &str| json!({"id": id, "projectId": "p", "title": id});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 4,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [thread("one"), thread("two")]}});
        let joined = |sequence: u64, id: &str| {
            json!({"kind": "thread.updated", "sequence": sequence, "location": "active",
                "thread": thread(id)})
        };
        core.update(|app, _| app.session.state.shell(&shell).unwrap());
        core.remove_project_view("p".into());
        core.update(|app, _| app.session.state.shell(&joined(5, "three")).unwrap());
        let sent = core.remove_project("p".into());
        let (key, payload) = removal();
        let wanted = json!({"type": "project.delete", "projectId": "p", "force": true,
            "expectedThreadIds": ["one", "two"], "snapshotSequence": 4});
        assert_eq!(payload, wanted);
        let gained =
            "The project has new threads since removal was confirmed. Review them and try again.";
        server.replies(&core, &key, Err(gained));
        assert_eq!(core.reply_state(sent).error.as_deref(), Some(gained));
        // The sheet counts again.
        let view = core.remove_project_view("p".into());
        assert_eq!(
            view.lines[0],
            "Remove project \"Demo\" and delete its 3 threads?"
        );
        core.remove_project("p".into());
        let (_, payload) = removal();
        assert_eq!(payload["expectedThreadIds"], json!(["one", "two", "three"]));
        assert_eq!(payload["snapshotSequence"], 5);
    }

    /// What a project says of a thread is what the list of threads does.
    #[test]
    fn a_projects_thread_says_what_it_waits_for() {
        struct Silent;
        impl crate::Listener for Silent {
            fn changed(&self) {}
        }
        let at = "2026-01-01T00:00:00.000Z";
        let thread = |id: &str, more: Value| {
            let mut row = json!({"id": id, "projectId": "p", "title": id, "createdAt": at,
                "updatedAt": at, "status": "completed", "latestRunId": "r1", "branch": "main",
                "latestRunCompletedAt": at, "latestRunBackgroundWake": false, "lineage": {}});
            for (key, value) in more.as_object().unwrap() {
                row[key] = value.clone();
            }
            row
        };
        let works = |more: Value| {
            let mut row = json!({"status": "running", "activityRunStatus": "running",
                "latestRunCompletedAt": null});
            for (key, value) in more.as_object().unwrap() {
                row[key] = value.clone();
            }
            row
        };
        let core = Core::new(String::new(), true, std::sync::Arc::new(Silent));
        core.update(|app, _| {
            let agent = json!({"parentThreadId": "above", "relationshipToParent": "subagent"});
            let request = json!({"id": "q", "kind": "command", "createdAt": at});
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
                "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
                "threads": [
                    thread("works", works(json!({}))),
                    thread("waits", works(json!({"blockedOnThreadWait": true}))),
                    thread("above", json!({})),
                    thread("agent", works(json!({"lineage": agent,
                        "pendingRuntimeRequest": request})))]}});
            app.session.state.shell(&shell).unwrap();
        });
        let rows = core.project("p".into()).expect("its page").threads;
        let line = |id: &str| rows.iter().find(|row| row.id == id).unwrap().line.as_str();
        assert_eq!(line("works"), "main · Working");
        assert_eq!(line("waits"), "main · Waiting");
        assert_eq!(line("above"), "main · Approval");
        let row = core.projects().remove(0);
        assert_eq!((row.threads, row.waiting, row.working), (3, 1, 1));
    }
}
