//! One commit of the branch (`DiffPanel.tsx`'s "Commits" menu and `selectedCommitSha`): the scope
//! menu lists the branch's commits (`review.getBranchCommits`), asked for each time it opens, and
//! the one picked shows its own diff (`review.getDiffPreview` with its `commitSha`).
use std::collections::HashMap;

use eframe::egui::{CursorIcon, FontId, Rect, Sense, Stroke, Ui};
use serde_json::{Value, json};

use super::DiffScope;
use crate::app::App;
use crate::theme;
use crate::ui::context_menu::Item;
use crate::ui::settings::relative_time_label;
use crate::ui::widgets;

const KEY: &str = "branch-commits:";
/// What the diff of a commit is asked under, for `App::rpc_result` to read as a preview.
const PREVIEW: &str = "preview:commit:";
/// How the client words a refusal without a reason: the answer to a method the server does not
/// know (T3 before v0.1.17), which no capability announces.
const REFUSED: &str = "The server rejected the request";

/// `ReviewBranchCommit`.
struct Commit {
    sha: String,
    subject: String,
    committed_at: String,
}

/// `ReviewBranchCommitsResult`. An entry without a sha names no commit to show.
struct CommitList {
    commits: Vec<Commit>,
    truncated: bool,
}

impl CommitList {
    fn read(value: &Value) -> Self {
        let text = |commit: &Value, key: &str| commit[key].as_str().unwrap_or_default().to_owned();
        let commits = value["commits"].as_array().into_iter().flatten();
        Self {
            commits: commits
                .map(|commit| Commit {
                    sha: text(commit, "sha"),
                    subject: text(commit, "subject"),
                    committed_at: text(commit, "committedAt"),
                })
                .filter(|commit| !commit.sha.is_empty())
                .collect(),
            truncated: value["truncated"] == true,
        }
    }
}

/// What the open menu asked for, and the answer once it came.
struct Asked {
    key: String,
    thread_id: String,
    payload: Value,
    answer: Option<Result<CommitList, String>>,
}

#[derive(Default)]
pub(crate) struct Commits {
    /// `None` while the scope menu is closed: an answer that comes then is dropped, and the next
    /// opening asks again.
    asked: Option<Asked>,
    /// Numbers the requests, to tell an opening's answer from an earlier one's.
    requests: u64,
    /// The version of the server that does not know the method.
    refused_by: Option<Value>,
    /// The subjects of the loaded commits, by their diff's key.
    subjects: HashMap<String, String>,
}

impl Commits {
    pub(super) fn menu_closed(&mut self) {
        self.asked = None;
    }

    pub(super) fn subject(&self, key: &str) -> Option<&str> {
        self.subjects.get(key).map(String::as_str)
    }
}

/// A commit's diff by the request that asks for it; the sha comes last, no Git name holds a ":".
pub(super) fn preview_key(cwd: &str, ignore_whitespace: bool, base: &str, sha: &str) -> String {
    format!("{PREVIEW}{cwd}:{ignore_whitespace}:{base}:{sha}")
}

pub(super) fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// `projectCommitUrl`: the commit's page on the project's host. Azure DevOps and TanStack write a
/// repository's address in ways of their own: they have a link only where the server gives theirs.
pub(super) fn commit_url(identity: &Value, sha: &str) -> Option<String> {
    let provider = identity["provider"].as_str()?;
    let web_url = identity["webUrl"].as_str().filter(|url| !url.is_empty());
    let route = match provider {
        "github" | "gitcafe" | "forgejo" => "commit",
        "azure-devops" | "tanstack-source" if web_url.is_some() => "commit",
        "bitbucket" => "commits",
        "gitlab" => "-/commit",
        _ => return None,
    };
    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (host, repository) = identity["canonicalKey"].as_str()?.split_once('/')?;
    let host = match (provider, host) {
        ("gitlab", "altssh.gitlab.com") => "gitlab.com",
        _ => host,
    };
    let mut page = match web_url {
        Some(web_url) => url::Url::parse(web_url).ok()?,
        None => {
            // `remoteWebOrigin`: an HTTP remote gives the server's port; an SSH one does not.
            let mut origin = identity["locator"]["remoteUrl"]
                .as_str()
                .and_then(|remote| url::Url::parse(remote.trim()).ok())
                .filter(|remote| matches!(remote.scheme(), "http" | "https"))
                .filter(|remote| {
                    remote
                        .host_str()
                        .is_some_and(|h| h.eq_ignore_ascii_case(host))
                })
                .or_else(|| url::Url::parse(&format!("https://{host}")).ok())?;
            origin.set_path(repository);
            origin
        }
    };
    if !matches!(page.scheme(), "http" | "https") {
        return None;
    }
    let path = page.path().trim_end_matches('/').to_owned();
    if path.is_empty() {
        return None;
    }
    page.set_path(&format!("{path}/{route}/{}", sha.to_ascii_lowercase()));
    page.set_query(None);
    page.set_fragment(None);
    page.set_username("").ok()?;
    page.set_password(None).ok()?;
    Some(page.into())
}

/// The short sha beside the scope, a link to the commit's page where it has one.
pub(super) fn sha_label(ui: &mut Ui, rect: Rect, sha: &str, url: Option<&str>) {
    let mono = FontId::monospace(12.0);
    let mut color = theme::muted_foreground();
    if let Some(url) = url {
        let link = ui
            .interact(rect, ui.id().with("diff-commit-link"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(url);
        if link.hovered() {
            color = theme::foreground();
        }
        let y = rect.center().y + 8.0;
        ui.painter().hline(
            rect.x_range(),
            y,
            Stroke::new(1.0, theme::alpha(color, 0.5)),
        );
        if link.clicked() {
            widgets::open_external(url);
        }
    }
    widgets::text_in(ui, rect, short_sha(sha), mono, color);
}

impl App {
    /// The scope menu's "Commits" entry, whose list is asked for on the first frame the menu
    /// shows. `None` where there is no history to list, or a server that cannot.
    pub(super) fn commits_entry(
        &mut self,
        thread_id: &str,
        cwd: Option<&str>,
        scope: &DiffScope,
    ) -> Option<Item> {
        let version = &self.state.config["environment"]["serverVersion"];
        if self.diff_commits.refused_by.as_ref() == Some(version) {
            return None;
        }
        let mut payload = json!({"cwd": cwd?});
        if let Some(base) = self.diff_base_refs.get(thread_id) {
            payload["baseRef"] = json!(base);
        }
        let current = |asked: &Asked| asked.thread_id == thread_id && asked.payload == payload;
        if !self.diff_commits.asked.as_ref().is_some_and(current) {
            self.diff_commits.requests += 1;
            let key = format!("{KEY}{}", self.diff_commits.requests);
            self.diff_commits.asked = Some(Asked {
                key: key.clone(),
                thread_id: thread_id.to_owned(),
                payload: payload.clone(),
                answer: None,
            });
            self.send_request(key, "review.getBranchCommits", payload);
        }
        let answer = self.diff_commits.asked.as_ref()?.answer.as_ref();
        let mut children = Vec::new();
        let mut note = |text: String| {
            children.push(Item {
                disabled: true,
                ..Item::new("commits-note", text)
            });
        };
        match answer {
            None => note("Loading commits...".into()),
            Some(Err(error)) => note(error.clone()),
            Some(Ok(list)) if list.commits.is_empty() => note("No commits on this branch.".into()),
            Some(Ok(list)) => {
                if list.truncated {
                    note(format!("Showing latest {} commits", list.commits.len()));
                }
                let rows = list.commits.iter().map(|commit| {
                    let ago = relative_time_label(&commit.committed_at, self.now);
                    let detail = format!("{ago}  {}", short_sha(&commit.sha));
                    Item {
                        selected: matches!(scope, DiffScope::Commit(sha) if *sha == commit.sha),
                        detail: Some(detail.trim_start().to_owned()),
                        ..Item::new(format!("commit:{}", commit.sha), &commit.subject)
                    }
                });
                // The note comes last, below the oldest commit shown.
                children.splice(0..0, rows);
            }
        }
        Some(Item {
            children,
            ..Item::new("commits", "Commits")
        })
    }

    /// Takes the open menu's list. Of a commit's diff it keeps the subject, and leaves the rest to
    /// what reads every preview; true when nothing else is to read `key`.
    pub(crate) fn commit_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if key.starts_with(PREVIEW) {
            if !self.diffs.contains_key(key) {
                // Another commit was picked meanwhile.
                return true;
            }
            self.keep_subject(key, result);
            return false;
        }
        if !key.starts_with(KEY) {
            return false;
        }
        let Some(asked) = self.diff_commits.asked.as_mut().filter(|a| a.key == key) else {
            return true;
        };
        if matches!(result, Err(error) if error == REFUSED) {
            let version = self.state.config["environment"]["serverVersion"].clone();
            self.diff_commits.refused_by = Some(version);
        }
        asked.answer = Some(match result {
            Ok(value) => Ok(CommitList::read(value)),
            Err(error) => Err(error.clone()),
        });
        true
    }

    fn keep_subject(&mut self, key: &str, result: &Result<Value, String>) {
        let sha = key.rsplit(':').next().unwrap_or_default();
        let subject = result
            .as_ref()
            .ok()
            .and_then(|value| value["sources"].as_array())
            .and_then(|sources| sources.iter().find(|source| source["kind"] == "commit"))
            .filter(|source| source["headRef"] == sha)
            .and_then(|source| source["commitSubject"].as_str());
        match subject {
            Some(subject) => {
                let subjects = &mut self.diff_commits.subjects;
                subjects.insert(key.to_owned(), subject.to_owned());
            }
            None => {
                self.diff_commits.subjects.remove(key);
            }
        }
    }

    /// A branch may hold hundreds of commits: only the one being picked stays in memory.
    pub(super) fn forget_commit_diffs(&mut self) {
        let kept = |key: &str| {
            let key = key
                .strip_prefix("diff-file:")
                .or(key.strip_prefix("diff-contents:"))
                .unwrap_or(key);
            !key.starts_with(PREVIEW)
        };
        self.diffs.retain(|key, _| kept(key));
        self.diff_lazy.retain(|key| kept(key));
        self.diff_branch_refs.retain(|key, _| kept(key));
        self.diff_file_patches.retain(|key, _| kept(key));
        self.diff_contents.retain(|key, _| kept(key));
        self.diff_expanded.retain(|(key, _), _| kept(key));
        self.diff_open_files.retain(|key| kept(key));
        self.workspace_refreshes
            .retain(|resource, _| resource.strip_prefix("diff:").is_none_or(kept));
        self.diff_commits.subjects.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "ABC1234def5678abc1234def5678abc1234def56";

    #[test]
    fn a_commit_links_to_the_projects_host() {
        let url = |identity: Value| commit_url(&identity, SHA);
        let lower = SHA.to_ascii_lowercase();
        for (provider, key, remote, page) in [
            (
                "github",
                "github.com/acme/app",
                "git@github.com:acme/app.git",
                "https://github.com/acme/app/commit/",
            ),
            (
                "gitlab",
                "altssh.gitlab.com/a/b/c",
                "ssh://git@altssh.gitlab.com:443/a/b/c.git",
                "https://gitlab.com/a/b/c/-/commit/",
            ),
            (
                "bitbucket",
                "bitbucket.org/acme/app",
                "",
                "https://bitbucket.org/acme/app/commits/",
            ),
            (
                "forgejo",
                "git.example/acme/app",
                "http://user:secret@git.example:3000/acme/app.git",
                "http://git.example:3000/acme/app/commit/",
            ),
        ] {
            let identity = json!({"provider": provider, "canonicalKey": key,
                "locator": {"remoteUrl": remote}});
            assert_eq!(url(identity), Some(format!("{page}{lower}")), "{provider}");
        }
        let given = json!({"provider": "azure-devops", "canonicalKey": "dev.azure.com/o/p/_git/r",
            "webUrl": "https://me@dev.azure.com/o/p/_git/r/?x=1#y"});
        let page = format!("https://dev.azure.com/o/p/_git/r/commit/{lower}");
        assert_eq!(url(given), Some(page));
    }

    #[test]
    fn a_commit_without_a_known_page_has_no_link() {
        let github = json!({"provider": "github", "canonicalKey": "github.com/acme/app"});
        assert!(commit_url(&github, SHA).is_some());
        assert_eq!(commit_url(&github, "abc1234"), None);
        for identity in [
            Value::Null,
            json!({"canonicalKey": "github.com/acme/app"}),
            json!({"provider": "github"}),
            json!({"provider": "github", "canonicalKey": "github.com"}),
            json!({"provider": "some-new-host", "canonicalKey": "a.example/acme/app"}),
            json!({"provider": "azure-devops", "canonicalKey": "dev.azure.com/o/p/_git/r"}),
            json!({"provider": "github", "canonicalKey": "github.com/acme/app",
                "webUrl": "javascript:alert(1)"}),
        ] {
            assert_eq!(commit_url(&identity, SHA), None, "{identity}");
        }
    }
}
