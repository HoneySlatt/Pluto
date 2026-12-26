//! Adding, moving and keeping projects: what the server is asked, and what it answers (T3's
//! `operations/projects.ts`, `state/projects.ts`, `path.ts`, `ThreadWorkspaceDialog.tsx`).
//!
//! The folders are the server's, on a Unix system: the client knows none of them but by its
//! answers.

use serde_json::{Value, json};

use crate::clone_address::{CloneAddress, without_logins};
use crate::model::State;
use crate::repositories::Named;

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `project.create`: the folder `path` becomes a project. When it is missing, the server makes it
/// if `make` says so, and refuses otherwise.
pub fn create(project_id: &str, path: &str, make: bool) -> Value {
    json!({
        "type": "project.create",
        "commandId": new_id(),
        "projectId": project_id,
        "title": title_of(path),
        "workspaceRoot": path,
        "createWorkspaceRootIfMissing": make,
        "defaultModelSelection": null,
    })
}

/// `project.update` that pins the project, or lets it go.
pub fn pin(project_id: &str, pinned: bool) -> Value {
    update(project_id, "pinned", pinned)
}

/// `project.update` that archives the project, or brings it back. Its threads and files stay.
pub fn archive(project_id: &str, archived: bool) -> Value {
    update(project_id, "archived", archived)
}

/// `project.update` that has its new threads start with `model`, as the server writes one.
pub fn set_model(project_id: &str, model: Value) -> Value {
    update(project_id, "defaultModelSelection", model)
}

/// `project.delete` with all its threads, for the question that is asked now: it names those that
/// `state` holds, subagents and side chats included, and where in the server's history they were
/// read (`planProjectRemoval`). The server refuses when another came since. An older one takes no
/// notice.
pub fn remove(state: &State, project_id: &str) -> Value {
    let mut command = json!({
        "type": "project.delete",
        "commandId": new_id(),
        "projectId": project_id,
        "force": true,
    });
    if let Some(sequence) = state.list_sequence() {
        let threads = state.threads.of_project(project_id);
        let threads: Vec<&str> = threads.map(|thread| thread.id.as_str()).collect();
        command["expectedThreadIds"] = json!(threads);
        command["snapshotSequence"] = json!(sequence);
    }
    command
}

/// Whether a removal was refused for a thread that the project gained since the question
/// (`ProjectService.ts`): the question is to be asked again.
pub fn gained_threads(refusal: &str) -> bool {
    refusal.contains("new threads since removal was confirmed")
}

/// `project.update` that adds `folder` to the project. It goes alone, never with the list that
/// this client knows: another client may have changed it.
pub fn track_folder(project_id: &str, folder: &Named) -> Value {
    let folder = json!({"path": folder.path, "name": folder.name});
    update(project_id, "trackFolders", json!([folder]))
}

/// `project.update` that takes the folder `path` out of the project. Its files stay.
pub fn untrack_folder(project_id: &str, path: &str) -> Value {
    update(project_id, "untrackFolders", json!([path]))
}

fn update(project_id: &str, field: &str, value: impl Into<Value>) -> Value {
    json!({
        "type": "project.update",
        "commandId": new_id(),
        "projectId": project_id,
        field: value.into(),
    })
}

/// `projectClone.start`'s input: `address` is cloned into `path`, which becomes a project at once.
/// It holds the address whole: it goes to the server alone.
pub fn start_clone(address: &CloneAddress, path: &str) -> Value {
    json!({
        "projectId": new_id(),
        "title": title_of(path),
        "createdAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "remoteUrl": address.whole(),
        "destinationPath": path,
    })
}

/// Where a thread goes (`ThreadWorkspaceMoveTarget`).
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// The root of a project, by its id.
    Project(String),
    /// An empty folder, without a project.
    Scratch,
    /// A folder that exists, for this thread alone.
    Folder(String),
    /// The folder of the thread's whole project, whose own is gone.
    ProjectFolder(String),
}

/// `threads.moveWorkspace`'s input.
pub fn move_thread(thread_id: &str, place: &Place) -> Value {
    let target = match place {
        Place::Project(id) => json!({"type": "project", "projectId": id}),
        Place::Scratch => json!({"type": "scratch"}),
        Place::Folder(path) => json!({"type": "directory", "path": path}),
        Place::ProjectFolder(path) => json!({"type": "project-directory", "path": path}),
    };
    json!({"threadId": thread_id, "target": target})
}

/// `missingWorkspacePath`: the folder that a run did not find, by the error it ended with.
pub fn missing_folder(error: &str) -> Option<&str> {
    let path = error
        .strip_prefix("This thread's workspace folder no longer exists or is not a directory: ")?;
    let older = ". Restore the folder at this path before retrying.";
    Some(path.strip_suffix(older).unwrap_or(path)).filter(|path| !path.is_empty())
}

/// What stands at a path of the server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Standing {
    Folder,
    /// A file, or a kind of entry this version does not know.
    Other,
    /// Nothing, or nothing the server can read.
    Nothing,
}

/// What `filesystem.getMetadata` says of the only path it was asked about. `None` for an answer
/// that says nothing of it.
pub fn standing(answer: &Value) -> Option<Standing> {
    let entry = answer["entries"].as_array()?.first()?;
    Some(match entry["kind"].as_str() {
        _ if entry.is_null() => Standing::Nothing,
        Some("directory") => Standing::Folder,
        _ => Standing::Other,
    })
}

/// `buildAddProjectRemoteSourceReadiness` for GitHub: why the server cannot look a repository up
/// there, by its answer to `server.discoverSourceControl`.
pub fn github_blocked(discovery: Option<&Value>) -> Option<String> {
    let providers = discovery.and_then(|found| found["sourceControlProviders"].as_array());
    let github = providers
        .into_iter()
        .flatten()
        .find(|provider| provider["kind"] == "github");
    let Some(github) = github else {
        return Some(
            "Provider status unavailable. Open Source Control settings and rescan.".into(),
        );
    };
    if github["status"] != "available" {
        let hint = github["installHint"].as_str().unwrap_or_default();
        return Some(hint.to_owned());
    }
    // One whose state is not known may well work.
    (github["auth"]["status"] == "unauthenticated").then(|| {
        let detail = &github["auth"]["detail"];
        // An optional text, as Effect writes it, or as it is.
        let detail = detail["value"].as_str().or(detail.as_str());
        detail.map(str::to_owned).unwrap_or_else(|| {
            let label = github["label"].as_str().unwrap_or("GitHub");
            format!(
                "{label} is not authenticated. Open Source Control settings for setup guidance."
            )
        })
    })
}

/// The snapshots of `subscribeProjectClones`, as the interface shows them: without what an address
/// in them may hold of a login, and `Stalled` in place of a progress that is no longer current.
/// The rest stays as the server sent it.
pub fn clones(mut answer: Value) -> Value {
    let snapshots = match &mut answer {
        Value::Array(snapshots) => Some(snapshots),
        answer => answer.get_mut("clones").and_then(Value::as_array_mut),
    };
    for snapshot in snapshots.into_iter().flatten() {
        let address = snapshot["remoteUrl"].as_str().map(CloneAddress::known);
        if let Some(address) = &address {
            snapshot["remoteUrl"] = address.shown().into();
        }
        for key in ["detail", "error"] {
            if let Some(Value::String(text)) = snapshot.get_mut(key) {
                *text = match &address {
                    Some(address) => address.scrub(text),
                    None => without_logins(text),
                };
            }
        }
        if snapshot["stalled"] == true && snapshot["phase"] == "running" {
            snapshot["detail"] = "Stalled".into();
        }
    }
    answer
}

/// Whether `text` can only be a path: anything else typed for a folder is not sent.
fn is_path(text: &str) -> bool {
    text.starts_with('/') || text == "~" || text.starts_with("~/") || is_relative(text)
}

fn is_relative(text: &str) -> bool {
    matches!(text, "." | "..") || text.starts_with("./") || text.starts_with("../")
}

/// `resolveProjectPathForDispatch`: the path typed, without its `.` and `..`, from the folder of
/// the `current` project when it is relative. The server knows where `~` is.
pub fn resolve_path(typed: &str, current: Option<&str>) -> Result<String, &'static str> {
    let typed = typed.trim();
    if !is_path(typed) {
        return Err("Enter a folder's path, such as ~/projects/my-app.");
    }
    let whole = if is_relative(typed) {
        let current = current.ok_or("Relative paths require an active project.")?;
        format!("{current}/{typed}")
    } else {
        typed.to_owned()
    };
    let (root, rest) = match whole.strip_prefix('~') {
        Some(rest) => ("~", rest),
        None => ("", whole.as_str()),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            // The home folder's parent is the server's to find.
            ".." if root == "~" && parts.last().is_none_or(|last| *last == "..") => {
                parts.push(part);
            }
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Ok(if root.is_empty() { "/" } else { root }.to_owned());
    }
    Ok(format!("{root}/{}", parts.join("/")))
}

/// `inferProjectTitleFromPath`: the last folder of `path`.
pub fn title_of(path: &str) -> &str {
    path.rsplit('/')
        .find(|part| !part.trim().is_empty())
        .unwrap_or(path)
}

/// A typed path in two: the folder to list, up to its last slash, and the start of a name in it.
pub fn split_path(path: &str) -> (&str, &str) {
    path.split_at(path.rfind('/').map_or(0, |at| at + 1))
}

/// `getBrowseParentPath`: the folder that holds `folder`, both ending with a slash.
pub fn parent_of(folder: &str) -> Option<&str> {
    let inner = folder.strip_suffix('/')?;
    let (parent, name) = split_path(inner);
    // Above the home folder, only the server knows.
    (!parent.is_empty() && !matches!(name, ".." | ".")).then_some(parent)
}

/// `path` without the slashes at its end, but for the root.
pub fn trimmed(path: &str) -> &str {
    match path.trim_end_matches('/') {
        "" if path.starts_with('/') => "/",
        trimmed => trimmed,
    }
}

/// `path` as a folder that something goes into: with a slash at its end.
pub fn as_folder(path: &str) -> String {
    let path = path.trim();
    let end = if path.ends_with('/') { "" } else { "/" };
    format!("{path}{end}")
}

/// `getAddProjectInitialQuery`: where a folder is first looked for, by the setting
/// `addProjectBaseDirectory`.
pub fn base_folder(setting: Option<&str>) -> String {
    match setting.map(str::trim).unwrap_or_default() {
        "" => "~/".to_owned(),
        path if is_path(path) => as_folder(path),
        // `Desktop/dev` is a folder of the home.
        path => as_folder(&format!("~/{path}")),
    }
}

/// `getNewProjectPathPreview`: the folder the server makes for a new project of this name. `None`
/// for a name in letters that it folds in ways not known here.
pub fn new_folder(root: &str, name: &str) -> Option<String> {
    if !name.is_ascii() {
        return None;
    }
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(64);
    let slug = slug.trim_end_matches('-');
    let numbered = |prefix: &str| {
        let number = slug.strip_prefix(prefix);
        number.is_some_and(|n| n.len() == 1 && n.bytes().all(|b| (b'1'..=b'9').contains(&b)))
    };
    let reserved = matches!(slug, "con" | "prn" | "aux" | "nul");
    let folder = match slug {
        "" => "project".to_owned(),
        slug if reserved || numbered("com") || numbered("lpt") => format!("{slug}-project"),
        slug => slug.to_owned(),
    };
    Some(format!("{}{folder}", as_folder(root)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `value` without the ids made for it, which must be there.
    fn without_ids(mut value: Value, ids: &[&str]) -> Value {
        for id in ids {
            let made = value.as_object_mut().and_then(|map| map.remove(*id));
            let made = made.unwrap_or_else(|| panic!("no {id}: {value}"));
            assert_eq!(made.as_str().map(str::len), Some(36), "{id}: {made}");
        }
        value
    }

    #[test]
    fn a_removal_names_every_thread_it_takes() {
        let mut state = State::default();
        let bare = json!({"type": "project.delete", "projectId": "p", "force": true});
        // Without a list there is nothing to vouch for.
        assert_eq!(without_ids(remove(&state, "p"), &["commandId"]), bare);
        let thread = |id: &str, project: &str, more: Value| {
            let mut thread = json!({"id": id, "projectId": project, "title": id});
            let fields = thread.as_object_mut().unwrap();
            fields.extend(more.as_object().unwrap().clone());
            thread
        };
        let snapshot = json!({"snapshotSequence": 7,
        "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/w"}],
        "threads": [
            thread("main", "p", json!({})),
            thread("elsewhere", "q", json!({})),
            thread("agent", "p", json!({"lineage": {"relationshipToParent": "subagent"}})),
            thread("old", "p", json!({"archivedAt": "2026-12-01T00:00:00.000Z"})),
        ]});
        let shell = json!({"kind": "snapshot", "snapshot": snapshot});
        state.shell(&shell).unwrap();
        let sent = without_ids(remove(&state, "p"), &["commandId"]);
        assert_eq!(sent["expectedThreadIds"], json!(["main", "agent", "old"]));
        assert_eq!(sent["snapshotSequence"], 7);
        let refusal =
            "The project has new threads since removal was confirmed. Review them and try again.";
        assert!(gained_threads(refusal));
        assert!(!gained_threads("The disk is full."));
    }

    #[test]
    fn each_request_is_the_one_the_server_reads() {
        assert_eq!(
            without_ids(create("p", "~/work/my app", true), &["commandId"]),
            json!({"type": "project.create", "projectId": "p", "title": "my app",
                "workspaceRoot": "~/work/my app", "createWorkspaceRootIfMissing": true,
                "defaultModelSelection": null})
        );
        let known = create("p", "/w", false);
        assert_eq!(known["createWorkspaceRootIfMissing"], false);
        assert_eq!(
            without_ids(pin("p", true), &["commandId"]),
            json!({"type": "project.update", "projectId": "p", "pinned": true})
        );
        assert_eq!(
            without_ids(archive("p", false), &["commandId"]),
            json!({"type": "project.update", "projectId": "p", "archived": false})
        );
        let folder = Named {
            path: "/work/shared lib".into(),
            name: "shared lib".into(),
        };
        assert_eq!(
            without_ids(track_folder("p", &folder), &["commandId"]),
            json!({"type": "project.update", "projectId": "p",
                "trackFolders": [{"path": "/work/shared lib", "name": "shared lib"}]})
        );
        assert_eq!(
            without_ids(untrack_folder("p", "/work/shared lib"), &["commandId"]),
            json!({"type": "project.update", "projectId": "p",
                "untrackFolders": ["/work/shared lib"]})
        );
        let address = CloneAddress::typed("https://u:tok@example.com/a/b.git");
        let mut clone = start_clone(&address.expect("an address"), "~/src/b");
        let at = clone["createdAt"].take();
        let at = at.as_str().expect("a date");
        assert!(at.ends_with('Z') && chrono::DateTime::parse_from_rfc3339(at).is_ok());
        assert_eq!(
            without_ids(clone, &["projectId"]),
            json!({"title": "b", "createdAt": null, "destinationPath": "~/src/b",
                "remoteUrl": "https://u:tok@example.com/a/b.git"})
        );
        for (place, target) in [
            (
                Place::Project("p".into()),
                json!({"type": "project", "projectId": "p"}),
            ),
            (Place::Scratch, json!({"type": "scratch"})),
            (
                Place::Folder("/w".into()),
                json!({"type": "directory", "path": "/w"}),
            ),
            (
                Place::ProjectFolder("/w".into()),
                json!({"type": "project-directory", "path": "/w"}),
            ),
        ] {
            let sent = move_thread("t", &place);
            assert_eq!(sent, json!({"threadId": "t", "target": target}));
        }
    }

    #[test]
    fn a_missing_folder_is_read_in_the_error() {
        let now = "This thread's workspace folder no longer exists or is not a directory: /w/a. b";
        assert_eq!(missing_folder(now), Some("/w/a. b"));
        let older = format!("{now}. Restore the folder at this path before retrying.");
        assert_eq!(missing_folder(&older), Some("/w/a. b"));
        assert_eq!(missing_folder("The provider stopped: /w/a"), None);
        assert_eq!(missing_folder(""), None);
        assert_eq!(missing_folder(&now[..now.len() - "/w/a. b".len()]), None);
    }

    #[test]
    fn a_folder_is_one_only_when_the_server_says_so() {
        let answer = |entry: Value| standing(&json!({"entries": [entry]}));
        assert_eq!(answer(json!({"kind": "directory"})), Some(Standing::Folder));
        assert_eq!(answer(json!({"kind": "file"})), Some(Standing::Other));
        assert_eq!(answer(json!({"kind": "portal"})), Some(Standing::Other));
        assert_eq!(answer(json!({"kind": 4})), Some(Standing::Other));
        assert_eq!(answer(Value::Null), Some(Standing::Nothing));
        for malformed in [
            json!(null),
            json!({}),
            json!({"entries": []}),
            json!({"entries": 3}),
        ] {
            assert_eq!(standing(&malformed), None, "{malformed}");
        }
    }

    #[test]
    fn github_is_offered_once_the_server_can_use_it() {
        let found = |github: Value| {
            let answer = json!({"sourceControlProviders": [{"kind": "gitlab"}, github]});
            github_blocked(Some(&answer))
        };
        let ready = json!({"kind": "github", "status": "available",
            "auth": {"status": "authenticated"}});
        assert_eq!(found(ready), None);
        let unsure = json!({"kind": "github", "status": "available", "auth": {"status": "new"}});
        assert_eq!(found(unsure), None);
        let missing = json!({"kind": "github", "status": "missing", "installHint": "Get gh."});
        assert_eq!(found(missing).as_deref(), Some("Get gh."));
        for (detail, hint) in [
            (json!("Run gh auth login"), "Run gh auth login"),
            (json!({"_tag": "Some", "value": "Expired"}), "Expired"),
            (
                json!({"_tag": "None"}),
                "GitHub is not authenticated. Open Source Control settings for setup guidance.",
            ),
        ] {
            let signed_out = json!({"kind": "github", "status": "available",
                "auth": {"status": "unauthenticated", "detail": detail}});
            assert_eq!(found(signed_out).as_deref(), Some(hint));
        }
        let unknown = "Provider status unavailable. Open Source Control settings and rescan.";
        for answer in [
            None,
            Some(json!(null)),
            Some(json!({"sourceControlProviders": 1})),
        ] {
            assert_eq!(github_blocked(answer.as_ref()).as_deref(), Some(unknown));
        }
    }

    #[test]
    fn a_clone_shows_neither_a_login_nor_an_old_progress() {
        let clone = json!({"projectId": "p", "phase": "running", "stage": "receiving",
            "remoteUrl": "https://u:tok@example.com/a.git", "detail": "2 MiB", "stalled": true,
            "error": null, "sequence": 4, "later": {"kept": true}});
        let shown = json!({"projectId": "p", "phase": "running", "stage": "receiving",
            "remoteUrl": "https://example.com/a.git", "detail": "Stalled", "stalled": true,
            "error": null, "sequence": 4, "later": {"kept": true}});
        assert_eq!(clones(json!([clone])), json!([shown]));
        assert_eq!(
            clones(json!({"clones": [clone]})),
            json!({"clones": [shown]})
        );
        let failed = json!([{"phase": "failed", "stalled": true, "detail": "2 MiB",
            "error": "could not read https://u:tok@example.com/a.git"}, 7, "x"]);
        let shown = json!([{"phase": "failed", "stalled": true, "detail": "2 MiB",
            "error": "could not read https://example.com/a.git"}, 7, "x"]);
        assert_eq!(clones(failed), shown);
        // One that the server would not clean.
        let nested = json!([{"remoteUrl": "https://mirror/https://u:tok@example.com/a.git",
            "error": "nothing for tok at https:/u:tok@example.com"}]);
        let shown = json!([{"remoteUrl": "https://\u{2022}\u{2022}\u{2022}@example.com/a.git",
            "error": "nothing for \u{2022}\u{2022}\u{2022} at \u{2022}\u{2022}\u{2022}@example.com"}]);
        assert_eq!(clones(nested), shown);
        assert_eq!(clones(json!(null)), json!(null));
    }

    #[test]
    fn a_path_is_resolved_like_upstream() {
        let current = Some("/w/app/");
        for (typed, path) in [
            (" /srv/demo/ ", "/srv/demo"),
            ("/", "/"),
            ("/a/./b/../c", "/a/c"),
            ("/../a", "/a"),
            ("~", "~"),
            ("~/", "~"),
            ("~/a/..", "~"),
            ("~/../other", "~/../other"),
            ("~/a//b", "~/a/b"),
            ("./sub", "/w/app/sub"),
            ("../other/", "/w/other"),
            ("..", "/w"),
        ] {
            assert_eq!(resolve_path(typed, current).as_deref(), Ok(path), "{typed}");
        }
        assert_eq!(
            resolve_path("./sub", None),
            Err("Relative paths require an active project.")
        );
        for other in ["", "demo", "https://u:p@h/x", "C:\\demo", "~other/x"] {
            assert!(resolve_path(other, current).is_err(), "{other}");
        }
    }

    #[test]
    fn folders_are_walked_by_their_paths() {
        assert_eq!(split_path("~/work/ap"), ("~/work/", "ap"));
        assert_eq!(split_path("~/work/"), ("~/work/", ""));
        assert_eq!(split_path("work"), ("", "work"));
        assert_eq!(parent_of("~/work/app/"), Some("~/work/"));
        assert_eq!(parent_of("/work/"), Some("/"));
        for top in ["/", "~/", "", "~/work", "~/../", "./"] {
            assert_eq!(parent_of(top), None, "{top}");
        }
        assert_eq!(trimmed("/w/app//"), "/w/app");
        assert_eq!((trimmed("//"), trimmed("/"), trimmed("")), ("/", "/", ""));
        assert_eq!(title_of("/w/my app/"), "my app");
        assert_eq!(title_of("/"), "/");
        assert_eq!(base_folder(None), "~/");
        assert_eq!(base_folder(Some(" ")), "~/");
        assert_eq!(base_folder(Some("/srv")), "/srv/");
        assert_eq!(base_folder(Some("Desktop/dev")), "~/Desktop/dev/");
    }

    #[test]
    fn a_new_projects_folder_is_named_like_the_server_does() {
        for (name, folder) in [
            ("My App", "/p/my-app"),
            ("  --My__App!! ", "/p/my-app"),
            ("...", "/p/project"),
            ("COM1", "/p/com1-project"),
            ("com10", "/p/com10"),
        ] {
            assert_eq!(new_folder("/p", name).as_deref(), Some(folder), "{name}");
        }
        let long = format!("{} b", "a".repeat(63));
        assert_eq!(
            new_folder("/p/", &long),
            Some(format!("/p/{}", "a".repeat(63)))
        );
        assert_eq!(new_folder("/p", "\u{c9}tude"), None);
    }
}
