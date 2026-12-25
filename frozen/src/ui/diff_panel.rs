//! Right panel with the diff (`RightPanelTabs.tsx`, `DiffPanel.tsx`), rendered
//! like `@pierre/diffs` with the app's diff surface colors. Git previews
//! expand unchanged context on demand (`review.getDiffFileContents`, Pierre's
//! `expandHunk` with 100-line steps), and the branch scope picks its base
//! ref (`vcs.listRefs`).
use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Ui, Vec2, text::LayoutJob};
use serde_json::{Value, json};

use crate::app::App;
use crate::diff::{self, Block, FileDiff, FileStatus, Gap, LineKind, gaps};
use crate::highlight::Highlighter;
use crate::theme::{self, Weight, font};
use crate::timeline::repository_file_path;
use crate::ui::context_menu::{self, Item};
use crate::ui::widgets;

mod commits;
mod find;
#[cfg(test)]
mod panel_tests;
mod repositories;
mod toolbar;

pub(crate) use commits::Commits;
pub(crate) use find::DiffFind;
pub(crate) use repositories::Repositories;

use find::{Mark, Spot};
use repositories::{FilesIn, GitFolder, Section, SectionRepository};
use toolbar::{LAYOUT_TOGGLE, PICKER, PICKER_MAX, PICKER_MIN, Picker, Pickers};

/// Where a git preview's full files come from (`createGitDiffFileContentsLoader`).
pub struct ContentsSource {
    key: String,
    cwd: String,
    kind: &'static str,
    base: Option<String>,
    head: Option<String>,
    /// The commit shown, for the `commit` kind.
    commit: Option<String>,
}

impl ContentsSource {
    /// A file's full contents by the request that asks for them.
    fn contents_key(&self, file: &LoadedFile) -> String {
        format!(
            "diff-contents:{}\0{}\0{:x}",
            self.key, file.diff.path, file.hash
        )
    }
}

/// One file of a diff, shared with the search that reads it beside the interface.
pub struct LoadedFile {
    pub(crate) diff: FileDiff,
    /// The patch's hash keys the full files, like Pierre's `cacheKey`: a changed file loads again.
    hash: u64,
}

impl LoadedFile {
    pub(crate) fn new(diff: FileDiff) -> Arc<Self> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for line in diff.hunks.iter().flat_map(|h| h.lines()) {
            line.text.hash(&mut hasher);
            line.new.hash(&mut hasher);
        }
        let hash = hasher.finish();
        Arc::new(Self { diff, hash })
    }
}

/// A diff as it was loaded.
#[derive(Default)]
pub struct Loaded {
    pub(crate) files: Vec<Arc<LoadedFile>>,
    /// The thread's folder and each repository a turn changed; empty when it changed no repository
    /// besides the thread's folder.
    sections: Vec<Section>,
}

impl Loaded {
    fn of(files: Vec<FileDiff>) -> Self {
        Self {
            files: files.into_iter().map(LoadedFile::new).collect(),
            sections: Vec::new(),
        }
    }
}

/// A drawn file's place in the panel's list, and where its full contents come from.
#[derive(Clone, Copy)]
pub(crate) struct Listed<'a> {
    index: usize,
    file: &'a LoadedFile,
    source: Option<&'a ContentsSource>,
}

const BASE_REF_MENU: &str = "diff-base-ref";

/// One base-ref row: its label, the ref it picks (`None`: Automatic), the
/// local/remote pair its switch toggles, and whether it exists remotely only.
struct BaseRefItem {
    label: String,
    value: Option<String>,
    pair: Option<(String, String)>,
    remote_only: bool,
}

/// `buildBaseRefChoices`: local branches paired with their remote (origin
/// first), then remote-only branches. Returns (label, local, remote) names.
fn base_ref_choices(
    local: &[Value],
    remote: &[Value],
) -> Vec<(String, Option<String>, Option<String>)> {
    let remote_branch = |r: &Value| -> String {
        let name = r["name"].as_str().unwrap_or_default();
        match r["remoteName"].as_str() {
            Some(remote) if name.starts_with(&format!("{remote}/")) => {
                name[remote.len() + 1..].to_owned()
            }
            _ => name.to_owned(),
        }
    };
    let mut unused: Vec<bool> = vec![true; remote.len()];
    let mut choices = Vec::new();
    for l in local {
        let name = l["name"].as_str().unwrap_or_default().to_owned();
        let matches: Vec<usize> = (0..remote.len())
            .filter(|&i| unused[i] && remote_branch(&remote[i]) == name)
            .collect();
        let pick = matches
            .iter()
            .copied()
            .find(|&i| remote[i]["remoteName"] == "origin")
            .or(matches.first().copied());
        if let Some(i) = pick {
            unused[i] = false;
        }
        choices.push((
            name.clone(),
            Some(name),
            pick.and_then(|i| remote[i]["name"].as_str().map(str::to_owned)),
        ));
    }
    for (i, r) in remote.iter().enumerate() {
        if unused[i]
            && let Some(name) = r["name"].as_str()
        {
            choices.push((name.to_owned(), None, Some(name.to_owned())));
        }
    }
    choices
}

/// Pierre's `expansionLineCount`.
const EXPANSION: u32 = 100;

pub enum DiffLoad {
    Loading,
    Loaded(Loaded),
    Failed(String),
}

impl DiffLoad {
    /// A turn's diff: the patch of the thread's folder, then one for each repository the turn
    /// changed, whose files are named from the thread's folder (`getRenderablePatchSections`).
    pub fn from_result(result: Result<Value, String>) -> Self {
        let value = match result {
            Ok(value) => value,
            Err(message) => return DiffLoad::Failed(message),
        };
        let patch = |section: &Value| diff::parse(section["diff"].as_str().unwrap_or_default());
        // `turnDiffSections`: a side without changes has no entry in the filter.
        let changed = |section: &Value| {
            let patch = section["diff"].as_str().unwrap_or_default();
            !patch.trim().is_empty()
        };
        let mut files = patch(&value);
        let mut sections = Vec::new();
        if changed(&value) {
            sections.push(Section {
                repository: None,
                files: 0..files.len(),
            });
        }
        for repository in value["repositories"].as_array().into_iter().flatten() {
            let folder = repository["relativePath"]
                .as_str()
                .or(repository["name"].as_str())
                .unwrap_or_default();
            let first = files.len();
            files.extend(patch(repository).into_iter().map(|file| FileDiff {
                path: repository_file_path(folder, &file.path),
                old_path: file.old_path.map(|old| repository_file_path(folder, &old)),
                ..file
            }));
            if changed(repository) {
                sections.push(Section {
                    repository: Some(SectionRepository::read(repository)),
                    files: first..files.len(),
                });
            }
        }
        if sections.iter().all(|section| section.repository.is_none()) {
            sections.clear();
        }
        DiffLoad::Loaded(Loaded {
            sections,
            ..Loaded::of(files)
        })
    }

    /// The `kind` source ("working-tree", "branch-range" or "commit") of a
    /// `review.getDiffPreview` result, and whether its patch was cut: then
    /// the files come from its complete statistics, sorted by path, their
    /// patches loading one by one (`useReviewFilePatches`).
    pub fn from_preview(result: Result<Value, String>, kind: &str) -> (Self, bool) {
        match result {
            Ok(value) => {
                let source = value["sources"]
                    .as_array()
                    .and_then(|sources| sources.iter().find(|s| s["kind"] == kind));
                if let Some(source) = source
                    && source["truncated"] == true
                    && let Some(stats) = source["files"].as_array()
                {
                    let mut files: Vec<FileDiff> = stats
                        .iter()
                        .map(|stat| {
                            let old_path = stat["previousPath"].as_str().map(str::to_owned);
                            FileDiff {
                                path: stat["path"].as_str().unwrap_or_default().to_owned(),
                                status: if old_path.is_some() {
                                    FileStatus::Renamed
                                } else {
                                    FileStatus::Modified
                                },
                                old_path,
                                hunks: Vec::new(),
                                additions: stat["additions"].as_u64().unwrap_or(0) as u32,
                                deletions: stat["deletions"].as_u64().unwrap_or(0) as u32,
                                binary: false,
                            }
                        })
                        .collect();
                    files.sort_by_key(|f| f.path.to_lowercase());
                    return (DiffLoad::Loaded(Loaded::of(files)), true);
                }
                // A server that ignores `commitSha` answers with the branch: not that commit's
                // changes, nor the absence of any.
                if source.is_none() && kind == "commit" {
                    return (DiffLoad::Failed(String::new()), false);
                }
                let patch = source.and_then(|s| s["diff"].as_str()).unwrap_or_default();
                (DiffLoad::Loaded(Loaded::of(diff::parse(patch))), false)
            }
            Err(message) => (DiffLoad::Failed(message), false),
        }
    }
}

/// What the diff panel shows (`DiffPanelSelection`): the branch against its
/// base (the default), the uncommitted working tree, one commit of the branch,
/// or one turn's checkpoint diff.
#[derive(Clone, Debug, PartialEq)]
pub enum DiffScope {
    WorkingTree,
    Branch,
    /// A commit's sha.
    Commit(String),
    /// A checkpoint turn count.
    Turn(u64),
}

impl DiffScope {
    /// The kind of the source a Git scope shows in a `review.getDiffPreview` result.
    fn source_kind(&self) -> &'static str {
        match self {
            DiffScope::WorkingTree => "working-tree",
            DiffScope::Commit(_) => "commit",
            DiffScope::Branch | DiffScope::Turn(_) => "branch-range",
        }
    }
}

const HEADER: f32 = 52.0;
const TOOLBAR: f32 = 28.0;
pub(crate) const FILE_HEADER: f32 = 32.0;
/// The code line (20px at the default code size).
pub(crate) fn code_line_height() -> f32 {
    theme::code_line(20.0)
}
pub(crate) const SEPARATOR: f32 = 24.0;
const MODIFIED: Color32 = Color32::from_rgb(0, 159, 255); // --diffs-modified-base
/// Pierre's addition and deletion bases, or the Diff colors override
/// (`--diffs-addition-color-override`).
fn added() -> Color32 {
    if theme::blue_orange_diffs() {
        theme::diff_addition()
    } else {
        Color32::from_rgb(7, 196, 128)
    }
}
fn deleted() -> Color32 {
    if theme::blue_orange_diffs() {
        theme::diff_deletion()
    } else {
        Color32::from_rgb(255, 45, 62)
    }
}
/// A row tint: the base over the canvas.
fn tint(base: Color32, amount: f32) -> Color32 {
    theme::mix(theme::background(), base, amount)
}
fn deletion_row() -> Color32 {
    tint(deleted(), 0.08)
}
fn addition_row() -> Color32 {
    tint(added(), 0.08)
}
fn deletion_emphasis() -> Color32 {
    tint(deleted(), 0.25)
}
fn addition_emphasis() -> Color32 {
    tint(added(), 0.25)
}
fn context_number() -> Color32 {
    theme::muted_foreground()
}

impl App {
    /// Turn counts with checkpoints, newest first: the runs' checkpoints by
    /// their app run ordinal (`deriveThreadCheckpointSummaries`).
    fn diff_turns(&self) -> Vec<(u64, String)> {
        let mut turns: Vec<(u64, String)> = self
            .current_detail()
            .map(|d| {
                d.checkpoints
                    .iter()
                    // A rewind keeps the checkpoints of the turns it discarded, marked stale.
                    .filter(|c| c.run_id.is_some() && c.status != "stale")
                    .filter_map(|c| Some((c.app_run_ordinal?, c.captured_at.clone())))
                    .collect()
            })
            .unwrap_or_default();
        turns.sort_by_key(|t| std::cmp::Reverse(t.0));
        // A run has a checkpoint in each repository it changed.
        turns.dedup_by_key(|t| t.0);
        turns
    }

    fn diff_key(&self, thread_id: &str, turn: u64) -> String {
        format!(
            "diff:{thread_id}:{}:{turn}:{}",
            turn.saturating_sub(1),
            self.diff_ignore_whitespace
        )
    }

    pub(crate) fn diff_panel(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, theme::background());
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(1.0, rect.height())),
            0.0,
            theme::border(),
        );
        if !self.panel().maximized {
            self.resize_handle(ui, rect);
        }
        let inner = Rect::from_min_max(Pos2::new(rect.left() + 1.0, rect.top()), rect.max);

        // No surface open: the launcher fills the panel.
        let panel = self.panel();
        let Some(active) = panel.active_tab().cloned() else {
            self.panel_controls(ui, rect.right());
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.surface_launcher(ui, body, HEADER);
            return;
        };
        self.launcher_focused = false;
        self.panel_tab_bar(ui, inner);
        self.panel_controls(ui, rect.right());
        if let crate::app::PanelTab::Terminal { .. } = &active {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.terminal_surface(ui, body, &active);
            return;
        }
        if let crate::app::PanelTab::Browser { id } = active {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.browser_surface(ui, body, id);
            return;
        }
        if active == crate::app::PanelTab::Design {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.design_surface(ui, body);
            return;
        }
        if active == crate::app::PanelTab::PullRequests {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.linked_pull_requests_panel(ui, body);
            return;
        }
        if let crate::app::PanelTab::PullRequest(opened) = &active {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.pull_request_surface(ui, body, opened, false);
            return;
        }
        if let crate::app::PanelTab::Issue(opened) = &active {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.issue_surface(ui, body, opened, false);
            return;
        }
        if active == crate::app::PanelTab::Subagents {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.subagents_surface(ui, body);
            return;
        }
        if let crate::app::PanelTab::Thread { id } = &active {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.thread_surface(ui, body, id);
            return;
        }
        if let crate::app::PanelTab::Files { file } = active {
            let body = Rect::from_min_max(Pos2::new(inner.left(), HEADER), inner.max);
            self.files_surface(ui, body, file);
            return;
        }

        let Some(thread) = self.current_thread() else {
            return;
        };
        self.diff_find_keys(ui);
        let turns = self.diff_turns();
        let latest = turns.first().map(|t| t.0);
        let scope = self
            .diff_scopes
            .get(&thread.id)
            .cloned()
            .unwrap_or(DiffScope::Branch);
        // A selected turn that no longer exists falls back to the latest.
        let selected_turn = match scope {
            DiffScope::Turn(count) => turns
                .iter()
                .find(|(c, _)| *c == count)
                .or(turns.first())
                .map(|t| t.0),
            _ => None,
        };
        let turn_scope = matches!(scope, DiffScope::Turn(_));

        // Load the selection: a turn's checkpoint diff or a git preview source.
        let (repositories, folder) = self.diff_git_folder(&thread);
        let cwd = match &folder {
            GitFolder::Thread => self.workspace_cwd(),
            GitFolder::Repository(repository) => Some(repository.cwd.clone()),
            GitFolder::Resolving => None,
        };
        // The base a Git scope compares with: a commit's is the branch it is listed from.
        let base = self
            .diff_base_refs
            .get(&thread.id)
            .filter(|_| scope != DiffScope::WorkingTree)
            .cloned();
        let key = match (&scope, selected_turn) {
            (DiffScope::Turn(_), turn) => turn.map(|turn| self.diff_key(&thread.id, turn)),
            (scope, _) => cwd.as_ref().map(|cwd| {
                let base = base.as_deref().unwrap_or_default();
                let ignore_whitespace = self.diff_ignore_whitespace;
                match scope {
                    DiffScope::Commit(sha) => {
                        commits::preview_key(cwd, ignore_whitespace, base, sha)
                    }
                    _ => format!(
                        "preview:{}:{cwd}:{ignore_whitespace}:{base}",
                        scope.source_kind()
                    ),
                }
            }),
        };
        // Git previews load again after the workspace changes, keeping the
        // shown diff until then.
        let preview = key.as_ref().filter(|k| k.starts_with("preview:"));
        let refresh = preview.is_some_and(|key| self.workspace_changed(format!("diff:{key}")));
        if let Some(key) = &key
            && (!self.diffs.contains_key(key) || refresh)
        {
            self.diffs.entry(key.clone()).or_insert(DiffLoad::Loading);
            if let Some(turn) = selected_turn.filter(|_| turn_scope) {
                let mut payload = json!({"threadId": thread.id, "fromTurnCount": turn.saturating_sub(1), "toTurnCount": turn});
                if self.diff_ignore_whitespace {
                    payload["ignoreWhitespace"] = json!(true);
                }
                self.send_request(key.clone(), "orchestration.getTurnDiff", payload);
            } else if let Some(cwd) = &cwd {
                let mut payload =
                    json!({"cwd": cwd, "ignoreWhitespace": self.diff_ignore_whitespace});
                if let Some(base) = &base {
                    payload["baseRef"] = json!(base);
                }
                if let DiffScope::Commit(sha) = &scope {
                    payload["commitSha"] = json!(sha);
                }
                self.send_request(key.clone(), "review.getDiffPreview", payload);
            }
        }
        let (mut files, sections) = match key.as_ref().and_then(|k| self.diffs.get(k)) {
            Some(DiffLoad::Loaded(loaded)) => (loaded.files.clone(), loaded.sections.clone()),
            _ => Default::default(),
        };
        if let Some(section) = self.diff_repositories.section(&thread.id, &sections) {
            files = files[section.files.clone()].to_vec();
        }
        let has_files = !files.is_empty();
        let repository_menu = if turn_scope {
            self.turn_repository_menu(&thread, &sections)
        } else {
            self.git_repository_menu(&thread, &repositories, &folder)
        };

        // Toolbar. Inline panels keep its bottom border transparent.
        let bar = Rect::from_min_size(
            Pos2::new(inner.left(), HEADER),
            Vec2::new(inner.width(), TOOLBAR),
        );
        // The pickers on the left: the scope and its commit, the repository, then the refs compared.
        let label_font = font(12.0, Weight::Medium);
        let refs_font = font(12.0, Weight::Regular);
        let width_of = |text: &str, font: &egui::FontId| -> f32 {
            widgets::text_width(ui, text, font.clone()).ceil()
        };
        let commit_title = key.as_ref().and_then(|k| self.diff_commits.subject(k));
        let commit_title = commit_title.map(str::to_owned);
        let scope_label = match &scope {
            DiffScope::WorkingTree => "Uncommitted".to_owned(),
            DiffScope::Branch => "Changes".to_owned(),
            DiffScope::Commit(_) => commit_title.clone().unwrap_or("Commit".into()),
            DiffScope::Turn(_) if selected_turn == latest => "Latest turn".to_owned(),
            DiffScope::Turn(_) => format!("Turn {}", selected_turn.unwrap_or_default()),
        };
        let refs = match (&scope, &key) {
            (DiffScope::Branch, Some(key)) => self.diff_branch_refs.get(key).cloned(),
            _ => None,
        };
        let scope_width = width_of(&scope_label, &label_font) + 30.0;
        let sha_width = match &scope {
            DiffScope::Commit(sha) => {
                width_of(commits::short_sha(sha), &egui::FontId::monospace(12.0))
            }
            _ => 0.0,
        };
        let (scope_picker, sha_room) = match &scope {
            // The counts may follow the sha: as text, they need more than an icon's own margin.
            DiffScope::Commit(_) => (
                Picker::cut(scope_width),
                toolbar::GAP + sha_width + toolbar::GAP - 5.0,
            ),
            _ => (Picker::whole(scope_width), 0.0),
        };
        let pickers = Pickers {
            scope: scope_picker,
            sha: sha_room,
            repository: repository_menu.as_ref().map(|menu| {
                let width = width_of(&menu.label, &label_font) + PICKER;
                Picker::cut(width.clamp(PICKER_MIN, PICKER_MAX))
            }),
            base: refs.as_ref().map(|(_, base)| {
                let width = width_of(base, &label_font) + PICKER;
                Picker::cut(width.min(PICKER_MAX))
            }),
            versus: width_of("vs", &refs_font) + 8.0,
        };

        // The statistics, and what the other controls leave.
        let additions: u32 = files.iter().map(|f| f.diff.additions).sum();
        let deletions: u32 = files.iter().map(|f| f.diff.deletions).sum();
        let counts = [format!("+{additions}"), format!("-{deletions}")];
        let mono = egui::FontId::monospace(11.0);
        let [additions_width, deletions_width] = counts.each_ref().map(|n| width_of(n, &mono));
        let buttons = 2 + 2 * usize::from(has_files) + usize::from(!turn_scope);
        let room = bar.width() - 16.0 - 5.0 - 32.0 * buttons as f32;
        let counts_width = if has_files {
            additions_width + deletions_width + 8.0
        } else {
            0.0
        };
        let arranged = pickers.arrange(bar.width(), room, counts_width);

        // Right-hand controls, drawn right to left: file tree, whitespace,
        // wrap, layout, collapse-all, refresh, stats.
        let mut x = bar.right() - 8.0;
        let mut toggle = |ui: &mut Ui, icon: &str, active: bool, tip: &str, id: &str| -> bool {
            let button = Rect::from_min_size(Pos2::new(x - 28.0, bar.top()), Vec2::splat(28.0));
            x = button.left() - 4.0;
            let response = ui.interact(button, ui.id().with(id), Sense::click());
            if active || response.hovered() {
                ui.painter()
                    .rect_filled(button, CornerRadius::same(10), theme::accent());
            }
            theme::paint_icon(ui, icon, button, 14.0, theme::foreground());
            response.on_hover_text(tip).clicked()
        };
        if has_files {
            let tip = if self.diff_tree_open {
                "Hide file tree"
            } else {
                "Show file tree"
            };
            if toggle(ui, "folder-tree", self.diff_tree_open, tip, "diff-tree") {
                self.diff_tree_open = !self.diff_tree_open;
            }
        }
        let tip = if self.diff_ignore_whitespace {
            "Show whitespace changes"
        } else {
            "Hide whitespace changes"
        };
        if toggle(ui, "pilcrow", self.diff_ignore_whitespace, tip, "diff-ws") {
            self.diff_ignore_whitespace = !self.diff_ignore_whitespace;
        }
        let tip = if self.diff_wrap {
            "Disable line wrapping"
        } else {
            "Enable line wrapping"
        };
        if toggle(ui, "text-wrap", self.diff_wrap, tip, "diff-wrap") {
            self.diff_wrap = !self.diff_wrap;
        }
        if arranged.layout {
            self.diff_layout_toggle(ui, Pos2::new(x - LAYOUT_TOGGLE, bar.top()));
            x -= LAYOUT_TOGGLE + 4.0;
        }
        if has_files && let Some(key) = &key {
            // `allDiffFilesCollapsed` picks the icon and the action.
            let all_collapsed = files
                .iter()
                .all(|f| !self.diff_open_files.contains(&file_key(key, &f.diff.path)));
            let all_open = !all_collapsed;
            let collapse = Rect::from_min_size(Pos2::new(x - 28.0, bar.top()), Vec2::splat(28.0));
            if widgets::icon_button(
                ui,
                collapse,
                "diff-collapse",
                if all_open {
                    "chevrons-down-up"
                } else {
                    "chevrons-up-down"
                },
                14.0,
                theme::muted_foreground(),
                if all_open {
                    "Collapse all files"
                } else {
                    "Expand all files"
                },
            )
            .clicked()
            {
                for file in &files {
                    let file_key = file_key(key, &file.diff.path);
                    if all_open {
                        self.diff_open_files.remove(&file_key);
                    } else {
                        self.diff_open_files.insert(file_key);
                    }
                }
            }
            x = collapse.left() - 4.0;
        }
        if !turn_scope {
            let refresh = Rect::from_min_size(Pos2::new(x - 28.0, bar.top()), Vec2::splat(28.0));
            if widgets::icon_button(
                ui,
                refresh,
                "diff-refresh",
                "refresh-cw",
                14.0,
                theme::muted_foreground(),
                "Refresh diff",
            )
            .clicked()
                && let Some(key) = &key
            {
                self.diffs.remove(key);
            }
            x = refresh.left() - 4.0;
        }
        if has_files && arranged.statistics {
            // `mr-1` on the stat label.
            let del_x = x - 4.0 - deletions_width;
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(del_x, bar.top()), Pos2::new(x, bar.bottom())),
                &counts[1],
                mono.clone(),
                theme::diff_deletion(),
            );
            x = del_x - 4.0 - additions_width;
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x, bar.top()), Pos2::new(del_x, bar.bottom())),
                &counts[0],
                mono,
                theme::diff_addition(),
            );
        }

        let left = bar.left() + 8.0;
        let second_row = bar.translate(Vec2::new(0.0, TOOLBAR + 4.0));
        // Where the repository and the refs are, and where they end.
        let (row, end) = if arranged.second_row {
            (second_row, bar.right() - 8.0)
        } else {
            (bar, x - 5.0)
        };
        let [scope_width, repository_width, base_width] =
            pickers.widths(x - 5.0 - left, arranged.second_row.then_some(end - left));
        let scope_button = Rect::from_min_size(
            Pos2::new(left, bar.top() + 2.0),
            Vec2::new(scope_width, 24.0),
        );
        self.diff_scope_button(ui, scope_button, &scope_label);
        // A plain folder has no commits to list.
        let history = cwd
            .as_deref()
            .filter(|_| folder != GitFolder::Thread || self.workspace_is_repo())
            .map(str::to_owned);
        if let Some(picked) =
            self.diff_scope_dropdown(ui, &thread.id, &scope, selected_turn, &turns, history)
        {
            self.select_diff_scope(&thread.id, &scope, picked, &folder);
        }
        let mut start = scope_button.right() + toolbar::GAP;
        if let DiffScope::Commit(sha) = &scope {
            let place = Rect::from_min_size(
                Pos2::new(start, scope_button.top()),
                Vec2::new(sha_width, 24.0),
            );
            // The project's remote is the thread folder's: another repository's commits are not
            // on it.
            let project = self.state.project(&thread.project_id);
            let url = project
                .filter(|_| folder == GitFolder::Thread)
                .and_then(|project| project.repository_identity.as_ref())
                .and_then(|identity| commits::commit_url(identity, sha));
            commits::sha_label(ui, place, sha, url.as_deref());
            start = place.right() + toolbar::GAP;
        }
        if arranged.second_row {
            // The head's text starts below the scope's.
            start = left + if repository_menu.is_none() { 8.0 } else { 0.0 };
        }
        if let Some(menu) = &repository_menu {
            let button = Rect::from_min_size(
                Pos2::new(start, row.top() + 2.0),
                Vec2::new(repository_width, 24.0),
            );
            self.repository_picker(ui, button, &thread.id, &scope, menu);
            start = button.right() + toolbar::GAP;
        }

        // Branch scope: "head → base", the base a ref picker, shrinking the
        // head first when the controls leave little room.
        if let Some((head, base)) = refs {
            let head_full = widgets::text_width(ui, &head, refs_font.clone()).min(192.0);
            let head_width = head_full.min((end - start - 8.0 - 14.0 - 8.0 - base_width).max(0.0));
            // Too narrow for both, the base stays readable: the head is the thread's own branch.
            let dropped = head_width < head_full.min(48.0);
            let (named, named_width) = if dropped {
                ("vs", pickers.versus - 8.0)
            } else {
                (head.as_str(), head_width)
            };
            let named_rect = Rect::from_min_max(
                Pos2::new(start, row.top()),
                Pos2::new(start + named_width, row.bottom()),
            );
            widgets::text_in(ui, named_rect, named, refs_font, theme::muted_foreground());
            let mut base_x = start + named_width + 8.0;
            if dropped {
                ui.interact(named_rect, ui.id().with("diff-refs"), Sense::hover())
                    .on_hover_text(format!("{head} → {base}"));
            } else {
                theme::paint_icon(
                    ui,
                    "arrow-right",
                    Rect::from_min_size(
                        Pos2::new(base_x, row.top()),
                        Vec2::new(14.0, row.height()),
                    ),
                    14.0,
                    theme::alpha(theme::muted_foreground(), 0.7),
                );
                base_x += 22.0;
            }
            let button = Rect::from_min_size(
                Pos2::new(base_x, row.center().y - 12.0),
                Vec2::new(base_width, 24.0),
            );
            let open = self.open_menu.as_deref() == Some(BASE_REF_MENU);
            let response = picker_button(ui, button, "diff-base-ref", &base, open);
            if response.clicked() {
                self.open_menu = (!open).then(|| BASE_REF_MENU.to_owned());
                self.base_ref_query.clear();
            }
            if let Some(cwd) = &cwd
                && self.open_menu.as_deref() == Some(BASE_REF_MENU)
            {
                self.base_ref_popup(ui, button, &thread.id, cwd, &head);
            }
        }

        // Body: a message, or the files beside an optional file tree.
        let body = Rect::from_min_max(Pos2::new(inner.left(), row.bottom() + 12.0), inner.max);
        let source = match (&key, &cwd) {
            (Some(key), Some(cwd)) if !turn_scope => {
                let refs = self.diff_branch_refs.get(key).cloned();
                let commit = match &scope {
                    DiffScope::Commit(sha) => Some(sha.clone()),
                    _ => None,
                };
                Some(ContentsSource {
                    key: key.clone(),
                    cwd: cwd.clone(),
                    kind: scope.source_kind(),
                    head: refs.as_ref().map(|(head, _)| head.clone()),
                    base: refs.map(|(_, base)| base),
                    commit,
                })
            }
            _ => None,
        };
        // `reviewSectionId` / `reviewSectionTitle` for review comments.
        let section = match (&scope, selected_turn) {
            (DiffScope::Turn(_), Some(turn)) => (format!("turn:{turn}"), format!("Turn {turn}")),
            (DiffScope::Commit(sha), _) => {
                let title =
                    commit_title.unwrap_or_else(|| format!("Commit {}", commits::short_sha(sha)));
                (format!("commit:{sha}"), title)
            }
            (DiffScope::WorkingTree, _) => ("unstaged".into(), "Uncommitted".into()),
            _ => ("branch".into(), "Changes".into()),
        };
        let section = match &folder {
            // T3 names no repository: two of them may hold the same path.
            GitFolder::Repository(repository) if !turn_scope => repository.review_section(section),
            _ => section,
        };
        let shown = match key.as_ref().map(|k| (k, self.diffs.get(k))) {
            Some((key, Some(DiffLoad::Loaded(_)))) => Some(find::Shown {
                key,
                files: &files,
                source: source.as_ref(),
            }),
            _ => None,
        };
        let body = self.diff_find_bar(ui, body, (&thread.id, &section.0), shown.as_ref());
        if turn_scope && turns.is_empty() {
            centered_note(ui, body, "No completed turns yet.");
            return;
        }
        let loading = match &scope {
            DiffScope::Turn(_) => "Loading checkpoint diff...",
            DiffScope::WorkingTree => "Loading uncommitted changes...",
            DiffScope::Commit(_) => "Loading commit...",
            DiffScope::Branch => "Loading changes...",
        };
        let Some(key) = key else {
            let resolving = !turn_scope && folder == GitFolder::Resolving;
            let note = if resolving {
                loading
            } else {
                "No patch available for this selection."
            };
            centered_note(ui, body, note);
            return;
        };
        match self.diffs.get(&key) {
            Some(DiffLoad::Loaded(_)) if has_files => {}
            Some(DiffLoad::Loaded(_)) => {
                centered_note(ui, body, "No net changes in this selection.");
                return;
            }
            Some(DiffLoad::Failed(message)) => {
                let message = if message.is_empty() {
                    "Failed to load diff".to_owned()
                } else {
                    message.clone()
                };
                widgets::text(
                    ui,
                    Pos2::new(inner.left() + 12.0, body.top()),
                    &message,
                    font(11.0, Weight::Regular),
                    theme::diff_deletion(),
                    16.0,
                );
                centered_note(ui, body, "No patch available for this selection.");
                return;
            }
            _ => {
                centered_note(ui, body, loading);
                return;
            }
        }

        if let Some(path) = self.diff_reveal.take() {
            self.diff_open_files.insert(file_key(&key, &path));
        }

        // The file tree takes `min(16rem, 40%)` (at least 10rem) on the right.
        let tree_width = if self.diff_tree_open {
            (inner.width() * 0.4).clamp(160.0, 256.0)
        } else {
            0.0
        };
        let list = Rect::from_min_max(
            body.min,
            Pos2::new(inner.right() - tree_width, inner.bottom()),
        );
        if self.diff_tree_open {
            let tree = Rect::from_min_max(Pos2::new(list.right(), body.top()), inner.max);
            let files: Vec<&FileDiff> = files.iter().map(|file| &file.diff).collect();
            self.diff_file_tree(ui, tree, &files, &key);
        }
        self.review.section = Some(section);
        self.diff_repositories.files_in = match folder {
            _ if turn_scope => FilesIn::of_turn(&sections, &repositories),
            GitFolder::Repository(repository) => FilesIn::Repository(repository.cwd),
            _ => FilesIn::Thread,
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let output = egui::ScrollArea::vertical()
            .id_salt(("diff-files", &key))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_width(list.width());
                for (index, file) in files.iter().enumerate() {
                    let open_key = file_key(&key, &file.diff.path);
                    let open = self.diff_open_files.contains(&open_key);
                    let header = Vec2::new(list.width(), FILE_HEADER);
                    if ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, header)) {
                        self.diff_find.in_view(Spot::header(index));
                    }
                    if self.diff_file_header(ui, &file.diff, open, list.width()) {
                        if open {
                            self.diff_open_files.remove(&open_key);
                        } else {
                            self.diff_open_files.insert(open_key);
                        }
                    }
                    let listed = Listed {
                        index,
                        file,
                        source: source.as_ref(),
                    };
                    if open && self.diff_lazy.contains(&key) {
                        self.lazy_file_body(ui, &key, list.width(), listed);
                        ui.add_space(8.0);
                    } else if open {
                        self.diff_file_body(ui, &file.diff, list.width(), Some(listed));
                        ui.add_space(8.0);
                    }
                }
                ui.add_space(12.0);
            });
        self.review.section = None;
        self.diff_repositories.files_in = FilesIn::Thread;
        self.leave_escape_to_comment(ui.ctx());
        // Rows leave the scrollbar's strip clear only while the list scrolls.
        self.diff_list_overflows = output.content_size.y > output.inner_rect.height() + 0.5;
    }

    fn diff_layout_toggle(&mut self, ui: &mut Ui, at: Pos2) {
        if let Some(split) = layout_toggle(ui, at, self.diff_split) {
            self.set_diff_layout(split);
        }
    }

    /// The toolbar's toggle changes the `diffLayout` setting too.
    pub(crate) fn set_diff_layout(&mut self, split: bool) {
        self.update_setting(
            crate::ui::settings::Store::Client,
            "diffLayout",
            json!(if split { "split" } else { "stacked" }),
        );
    }

    /// The scope menu's button.
    fn diff_scope_button(&mut self, ui: &mut Ui, rect: Rect, label: &str) {
        let response = ui.interact(rect, ui.id().with("diff-scope"), Sense::click());
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            if response.hovered() {
                theme::overlay(0.05)
            } else {
                theme::muted()
            },
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(
                rect.min + Vec2::new(8.0, 0.0),
                Pos2::new(rect.right() - 20.0, rect.bottom()),
            ),
            label,
            font(12.0, Weight::Medium),
            theme::foreground(),
        );
        theme::paint_icon(
            ui,
            "chevron-down",
            Rect::from_min_size(
                Pos2::new(rect.right() - 20.0, rect.top()),
                Vec2::new(14.0, 24.0),
            ),
            14.0,
            theme::alpha(theme::foreground(), 0.7),
        );
        toggle_menu(
            ui,
            &response,
            &mut self.diff_scope_menu,
            &mut self.diff_scope_menu_suppress,
        );
    }

    /// The scope dropdown: Changes, Uncommitted, Latest turn, a Turn submenu
    /// listing every turn with its completion time, and a Commits one for the
    /// folder whose `history` it is. Returns the scope picked.
    fn diff_scope_dropdown(
        &mut self,
        ui: &mut Ui,
        thread_id: &str,
        scope: &DiffScope,
        selected_turn: Option<u64>,
        turns: &[(u64, String)],
        history: Option<String>,
    ) -> Option<DiffScope> {
        if self.diff_scope_menu.is_none() {
            self.diff_commits.menu_closed();
            return None;
        }
        let latest = turns.first().map(|t| t.0);
        let commits = self.commits_entry(thread_id, history.as_deref(), scope);
        let now = self.now;
        let turn_items: Vec<Item> = turns
            .iter()
            .map(|(count, completed_at)| Item {
                selected: matches!(scope, DiffScope::Turn(_)) && selected_turn == Some(*count),
                detail: Some(widgets::clock_time(completed_at, now)),
                ..Item::new(format!("turn:{count}"), format!("Turn {count}"))
            })
            .collect();
        let mut items = vec![
            Item {
                selected: *scope == DiffScope::Branch,
                ..Item::new("branch", "Changes")
            },
            Item {
                selected: *scope == DiffScope::WorkingTree,
                ..Item::new("unstaged", "Uncommitted")
            },
            Item {
                selected: matches!(scope, DiffScope::Turn(_)) && selected_turn == latest,
                ..Item::new("latest", "Latest turn")
            },
            Item {
                children: turn_items,
                ..Item::new("turn", "Turn")
            },
        ];
        items.extend(commits);
        match context_menu::show(ui, &mut self.diff_scope_menu, &items)?.as_str() {
            "unstaged" => Some(DiffScope::WorkingTree),
            "branch" => Some(DiffScope::Branch),
            "latest" => latest.map(DiffScope::Turn),
            other => match other.split_once(':') {
                Some(("turn", count)) => count.parse().ok().map(DiffScope::Turn),
                Some(("commit", sha)) => Some(DiffScope::Commit(sha.to_owned())),
                _ => None,
            },
        }
    }

    /// Whether the workspace changed since `resource` was last looked at, a thread's first change
    /// included.
    fn workspace_changed(&mut self, resource: String) -> bool {
        if self.workspace_mutated(resource.clone()) {
            return true;
        }
        // An unloaded thread may have changes that `resource` already shows.
        if self.current_detail().is_some() {
            self.workspace_refreshes.entry(resource).or_default();
        }
        false
    }

    /// `selectScopeValue`: shows the scope `picked` in the menu of `scope`, read in `folder`.
    fn select_diff_scope(
        &mut self,
        thread_id: &str,
        scope: &DiffScope,
        picked: DiffScope,
        folder: &GitFolder,
    ) {
        let next = match picked {
            // The commit shown, picked again, leaves for the branch.
            DiffScope::Commit(_) if picked == *scope => DiffScope::Branch,
            _ => picked,
        };
        if matches!(next, DiffScope::Commit(_)) {
            self.forget_commit_diffs();
            self.diff_repositories.stay_in(thread_id, folder);
        }
        if !matches!(next, DiffScope::Turn(_)) {
            self.diff_repositories.show_all(thread_id);
        }
        self.diff_scopes.insert(thread_id.to_owned(), next);
    }

    /// `DiffFileTree`: the changed files as a directory tree beside the diff
    /// (`@pierre/trees`, compact density). Folders start open, single-child
    /// folder chains are flattened, and rows keep the diff's order.
    fn diff_file_tree(&mut self, ui: &mut Ui, rect: Rect, files: &[&FileDiff], key: &str) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::background());
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(1.0, rect.height())),
            0.0,
            theme::overlay(0.036),
        );
        let aside = Rect::from_min_max(Pos2::new(rect.left() + 1.0, rect.top()), rect.max);
        let rows = tree_rows(files, &self.diff_tree_collapsed);
        let directories: Vec<String> = tree_rows(files, &Default::default())
            .into_iter()
            .filter(|r| r.directory)
            .map(|r| r.path)
            .collect();

        // Header: "Files", the file count and expand/collapse-all folders.
        let header = Rect::from_min_size(aside.min, Vec2::new(aside.width(), 28.0));
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(header.left() + 12.0, header.top()), header.max),
            "Files",
            font(12.0, Weight::Medium),
            theme::foreground(),
        );
        let mut count_right = header.right() - 8.0;
        if !directories.is_empty() {
            let all_open = self.diff_tree_collapsed.is_empty();
            let button = Rect::from_min_size(
                Pos2::new(header.right() - 32.0, header.top() + 2.0),
                Vec2::splat(24.0),
            );
            if widgets::icon_button(
                ui,
                button,
                "diff-tree-folders",
                if all_open {
                    "chevrons-down-up"
                } else {
                    "chevrons-up-down"
                },
                14.0,
                theme::muted_foreground(),
                if all_open {
                    "Collapse all folders"
                } else {
                    "Expand all folders"
                },
            )
            .clicked()
            {
                if all_open {
                    self.diff_tree_collapsed = directories.iter().cloned().collect();
                } else {
                    self.diff_tree_collapsed.clear();
                }
            }
            count_right = button.left() - 4.0;
        }
        let count = files.len().to_string();
        let count_width = widgets::text_width(ui, &count, font(12.0, Weight::Regular));
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(count_right - count_width, header.top()),
                Pos2::new(count_right, header.bottom()),
            ),
            &count,
            font(12.0, Weight::Regular),
            theme::muted_foreground(),
        );

        // Rows.
        let item_left = aside.left() + 17.0;
        let item_right = aside.right() - 16.0;
        let mut y = header.bottom() + 12.0;
        // Indent guides (`fg-muted` at 25%) show while the tree is hovered, at 75%.
        let show_guides = ui.rect_contains_pointer(aside);
        let mut select: Option<String> = None;
        for (index, row) in rows.iter().enumerate() {
            let item = Rect::from_min_max(Pos2::new(item_left, y), Pos2::new(item_right, y + 24.0));
            y += 24.0;
            if item.top() > aside.bottom() {
                break;
            }
            let response =
                ui.interact(item, ui.id().with(("diff-tree-row", index)), Sense::click());
            let selected = !row.directory && self.diff_tree_selected.as_deref() == Some(&row.path);
            row.show(ui, item, &response, selected, show_guides);
            if response.clicked() {
                if row.directory {
                    if !self.diff_tree_collapsed.remove(&row.path) {
                        self.diff_tree_collapsed.insert(row.path.clone());
                    }
                } else {
                    select = Some(row.path.clone());
                }
            }
        }
        // `revealDiffFile`: picking a file selects it and expands it.
        if let Some(path) = select {
            self.diff_open_files.insert(file_key(key, &path));
            self.diff_tree_selected = Some(path);
        }
    }

    /// Maximize / terminal / right panel toggles shared by both headers.
    pub(crate) fn panel_controls(&mut self, ui: &mut Ui, right: f32) {
        let mut x = right - 13.0;
        // `RightPanelMaximizeControl`.
        let maximized = self.panel().maximized;
        let buttons = [
            ("panel-right", "Toggle right panel", self.panel_open()),
            ("panel-bottom", "Toggle terminal", self.drawer_open()),
            if maximized {
                ("minimize-2", "Restore panel size", true)
            } else {
                ("maximize-2", "Maximize panel", false)
            },
        ];
        for (icon, tip, active) in buttons {
            let shown = match icon {
                "maximize-2" | "minimize-2" => self.panel_open(),
                // The drawer belongs to a thread.
                "panel-bottom" => self.selected.is_some(),
                _ => true,
            };
            if !shown {
                continue;
            }
            let button = Rect::from_min_size(Pos2::new(x - 28.0, 12.0), Vec2::splat(28.0));
            x -= 32.0;
            if active {
                ui.painter()
                    .rect_filled(button, CornerRadius::same(10), theme::accent());
            }
            if widgets::icon_button(
                ui,
                button,
                ("panel-control", icon),
                icon,
                16.0,
                theme::foreground(),
                tip,
            )
            .clicked()
            {
                match icon {
                    "panel-right" => {
                        if let Some(panel) = self.panel_mut() {
                            panel.open = !panel.open;
                            self.focus_panel_terminal();
                        }
                    }
                    "panel-bottom" => self.toggle_terminal_drawer(),
                    _ => {
                        if let Some(panel) = self.panel_mut() {
                            panel.maximized = !panel.maximized;
                        }
                    }
                }
            }
        }
        // `PanelLayoutControls`' thread details toggle leads the group.
        if self.thread_details_available() {
            use crate::ui::thread_details::MENU;
            let button = Rect::from_min_size(Pos2::new(x - 28.0, 12.0), Vec2::splat(28.0));
            let open = self.open_menu.as_deref() == Some(MENU);
            if open {
                ui.painter()
                    .rect_filled(button, CornerRadius::same(10), theme::accent());
            }
            let shortcut = crate::ui::shortcuts::effective_shortcut_label(
                &self.state.config["keybindings"],
                "threadPanel.toggle",
                &[],
            );
            let tip = match shortcut {
                Some(label) => format!("Toggle thread details ({label})"),
                None => "Toggle thread details".to_owned(),
            };
            if widgets::icon_button(
                ui,
                button,
                ("panel-control", "square-menu"),
                "square-menu",
                16.0,
                theme::foreground(),
                &tip,
            )
            .clicked()
            {
                self.open_menu = (!open).then(|| MENU.to_owned());
            }
            self.thread_details_card(ui, button);
        }
    }

    pub(crate) fn resize_handle(&mut self, ui: &mut Ui, rect: Rect) {
        let handle = Rect::from_min_size(
            Pos2::new(rect.left() - 4.0, rect.top()),
            Vec2::new(8.0, rect.height()),
        );
        let response = ui.interact(handle, ui.id().with("panel-resize"), Sense::drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.dragged() {
            self.panel_width -= response.drag_delta().x;
            // The studio keeps the chat's width as dragged.
            if self.studio_active() {
                let chat = if self.design.studio_chat > 0.0 {
                    self.design.studio_chat
                } else {
                    crate::ui::design::STUDIO_CHAT
                };
                self.design.studio_chat = (chat + response.drag_delta().x).max(320.0);
            }
        }
    }

    /// File row; returns true when clicked (toggle).
    pub(crate) fn diff_file_header(
        &mut self,
        ui: &mut Ui,
        file: &FileDiff,
        open: bool,
        width: f32,
    ) -> bool {
        let heading = Heading {
            path: &file.path,
            name: &file.path,
            status: file.status,
            counts: Some((file.additions.into(), file.deletions.into())),
            open,
            aside: 0.0,
        };
        let head = heading.show(ui, width);
        let response = &head.row;
        // `openDiffFilePrimaryAction`: the path opens the file in a tab, or in the editor when it
        // lies outside the thread's folder, which the tab reads below.
        let place = self.diff_file_place(&file.path);
        let sense = if place.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let path_click = head.path(ui, &heading, sense);
        if let Some((inside, absolute)) = &place {
            widgets::name_button(&path_click, &format!("Open {}", file.path));
            if path_click.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if path_click.clicked() {
                match (inside, self.preferred_editor()) {
                    (Some(inside), _) => self.open_file(inside.clone()),
                    (None, Some(editor)) => self.open_in_editor(absolute, editor),
                    (None, None) => {}
                }
                return false;
            }
            if (path_click.secondary_clicked() || response.secondary_clicked())
                && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
            {
                self.diff_file_menu = Some((file.path.clone(), context_menu::State::new(pos)));
            }
        }
        if self
            .diff_file_menu
            .as_ref()
            .is_some_and(|(p, _)| *p == file.path)
            && let Some((_, absolute)) = &place
        {
            let items = self.file_menu_items();
            let mut open = self.diff_file_menu.take().map(|(_, state)| state);
            let chosen = context_menu::show(ui, &mut open, &items);
            if let Some(state) = open {
                self.diff_file_menu = Some((file.path.clone(), state));
            }
            if let Some(action) = chosen {
                self.diff_file_menu = None;
                self.activate_file_menu(&action, absolute);
            }
        }
        head.finish(ui, &heading)
    }

    /// A file of a cut patch: its own patch, asked for when it opens
    /// (`review.getDiffPreview` with `file`), with its loading, failure
    /// ("Retry loading diff") and partial notes (`DiffFileStatus`).
    fn lazy_file_body(&mut self, ui: &mut Ui, key: &str, width: f32, listed: Listed) {
        let file = &listed.file.diff;
        let request = find::patch_key(key, listed.file);
        let content = width - if self.diff_list_overflows { 6.0 } else { 0.0 };
        let loaded = match self.diff_file_patches.get(&request) {
            None => {
                if let Some(source) = listed.source {
                    let mut payload = json!({
                        "cwd": source.cwd,
                        "ignoreWhitespace": self.diff_ignore_whitespace,
                        "file": {"path": file.path, "previousPath": file.old_path, "sourceKind": source.kind},
                    });
                    // A commit is found from the branch's base; its source's is its parent.
                    let base = match &source.commit {
                        Some(sha) => {
                            payload["commitSha"] = json!(sha);
                            let thread = self.selected.as_ref();
                            thread.and_then(|id| self.diff_base_refs.get(id))
                        }
                        None => source.base.as_ref(),
                    };
                    if let Some(base) = base {
                        payload["baseRef"] = json!(base);
                    }
                    self.diff_file_patches.insert(request.clone(), None);
                    self.send_request(request, "review.getDiffPreview", payload);
                }
                None
            }
            Some(None) => None,
            Some(Some((Ok(loaded), truncated))) => Some((loaded.clone(), *truncated)),
            Some(Some((Err(_), _))) => {
                if separator_row(
                    ui,
                    width,
                    content,
                    "Retry loading diff",
                    self.diff_split,
                    true,
                ) {
                    self.diff_file_patches.remove(&request);
                }
                return;
            }
        };
        let Some((loaded, truncated)) = loaded else {
            separator_row(ui, width, content, "Loading diff…", self.diff_split, false);
            return;
        };
        if truncated {
            separator_row(
                ui,
                width,
                content,
                "This file is too large to show in full. Counts include all changes.",
                self.diff_split,
                false,
            );
        }
        let own = Listed {
            file: &loaded,
            ..listed
        };
        self.diff_file_body(ui, &loaded.diff, width, Some(own));
    }

    /// A file's hunks, unified or side by side (`diffStyle`). Rows mirror
    /// @pierre/diffs: a 4px change bar, the number gutter, then the code.
    /// `listed`: its place in the panel. The unchanged context of a git
    /// preview expands from the full files; until they load, its files end
    /// with "More unchanged context may be available".
    pub(crate) fn diff_file_body(
        &mut self,
        ui: &mut Ui,
        file: &FileDiff,
        width: f32,
        listed: Option<Listed>,
    ) {
        let source = listed.and_then(|l| l.source);
        let expandable = source.is_some() && expandable(file);
        let contents_key = listed.and_then(|l| Some(l.source?.contents_key(l.file)));
        let contents: Option<Arc<Vec<String>>> = contents_key
            .as_ref()
            .and_then(|k| self.diff_contents.get(k))
            .and_then(|r| r.as_ref().ok())
            .cloned();
        // The gap whose lines are asked for, by its place.
        let mut expand: Option<usize> = None;
        if file.binary {
            separator_row(ui, width, width, "Binary file not shown", false, false);
            return;
        }
        let columns = self.diff_columns(ui, file, width, self.diff_split);
        let content = columns.content;
        let hunk_count = file.hunks.len();
        let place = listed.map(|l| l.index);
        let key = contents_key.as_deref().filter(|_| expandable);
        let lines = contents.as_deref().filter(|_| expandable);
        let total = lines.map(|lines| lines.len() as u32);
        // Review comments count the hunks' lines in unified order.
        let mut counted = 0;
        for (index, gap) in gaps(file, total).into_iter().enumerate() {
            if let Some(gap) = gap {
                let row = place.map(|file| Spot::unchanged(file, index, 0));
                if self.diff_gap(ui, gap, key.zip(lines), key.is_some(), &columns, row) {
                    expand = Some(index);
                }
            }
            let Some(hunk) = file.hunks.get(index) else {
                continue;
            };
            let rows = hunk_rows(hunk, columns.split, counted);
            counted += hunk.lines().count();
            for (row, cells) in rows.into_iter().enumerate() {
                let texts = std::array::from_fn(|side| {
                    let (_, line) = cells[side]?;
                    Some(Cell::of(line, columns.split, side))
                });
                let spot = place.map(|file| Spot::hunk(file, index, row));
                let drawn = self.diff_row(ui, texts, &columns, spot);
                let commented = cells.map(|cell| cell.map(|(line, _)| line));
                if let Some(drawn) = drawn {
                    for (line, gutter) in commented.into_iter().zip(columns.gutters(drawn)) {
                        if let Some(line) = line {
                            self.review_gutter(ui, gutter, &file.path, line);
                        }
                    }
                }
                let [old, new] = commented;
                for line in old.into_iter().chain(new.filter(|_| new != old)) {
                    self.review_annotations(ui, file, line, width);
                }
            }
        }
        // Partial patches can't tell how much unchanged code follows until
        // the full file loads.
        if expandable
            && lines.is_none()
            && separator_row(
                ui,
                width,
                content,
                "More unchanged context may be available",
                self.diff_split,
                true,
            )
        {
            expand = Some(hunk_count);
        }
        // `expandHunk`: reveal the next lines, loading the files first.
        if let (Some(index), Some(key), Some(source)) = (expand, contents_key, source) {
            let region = self.diff_expanded.entry((key.clone(), index)).or_default();
            if index > 0 {
                region.0 += EXPANSION;
            }
            if index < hunk_count {
                region.1 += EXPANSION;
            }
            if !self.diff_contents.contains_key(&key) {
                let change_type = match file.status {
                    FileStatus::Renamed if file.hunks.is_empty() => "rename-pure",
                    FileStatus::Renamed => "rename-changed",
                    FileStatus::Added => "new",
                    FileStatus::Deleted => "deleted",
                    _ => "change",
                };
                self.send_request(
                    key,
                    "review.getDiffFileContents",
                    json!({
                        "cwd": source.cwd,
                        "sourceKind": source.kind,
                        "changeType": change_type,
                        "baseRef": source.base,
                        "headRef": source.head,
                        "oldPath": file.old_path.as_deref().unwrap_or(&file.path),
                        "newPath": file.path,
                    }),
                );
            }
        }
    }

    /// One run of unchanged lines between hunks: the revealed lines at both
    /// ends (`fromStart` after the previous hunk, `fromEnd` before the next)
    /// and the separator for what stays hidden. `loaded`: the full file's
    /// lines and their request key. True when a separator that can expand
    /// (`expandable`) was clicked.
    fn diff_gap(
        &mut self,
        ui: &mut Ui,
        gap: Gap,
        loaded: Option<(&str, &Vec<String>)>,
        expandable: bool,
        columns: &Columns,
        spot: Option<Spot>,
    ) -> bool {
        let size = gap.last + 1 - gap.first;
        let expanded = loaded
            .and_then(|(key, _)| self.diff_expanded.get(&(key.to_owned(), gap.hunk)))
            .copied();
        let (from_start, from_end) = expanded.unwrap_or_default();
        let from_start = from_start.min(size);
        let from_end = from_end.min(size - from_start);
        let mut lines = |numbers: std::ops::Range<u32>, ui: &mut Ui| {
            for number in numbers {
                let line = loaded.and_then(|(_, lines)| lines.get(number as usize - 1));
                let cell = |number| {
                    Some(Cell {
                        kind: LineKind::Context,
                        number,
                        text: line.map_or("", String::as_str),
                        emphasis: &[],
                    })
                };
                let cells = if columns.split {
                    [cell(gap.old_number(number)), cell(number)]
                } else {
                    [cell(number), None]
                };
                let spot = spot.map(|spot| spot.at(number as usize));
                self.diff_row(ui, cells, columns, spot);
            }
        };
        lines(gap.first..gap.first + from_start, ui);
        let hidden = size - from_start - from_end;
        let label = format!(
            "{hidden} unmodified line{}",
            if hidden == 1 { "" } else { "s" }
        );
        let clicked = hidden > 0
            && separator_row(
                ui,
                columns.width,
                columns.content,
                &label,
                columns.split,
                expandable,
            );
        lines(gap.last + 1 - from_end..gap.last + 1, ui);
        clicked
    }

    /// Where the rows of `file` have their numbers and their code.
    fn diff_columns<'a>(
        &self,
        ui: &Ui,
        file: &'a FileDiff,
        width: f32,
        split: bool,
    ) -> Columns<'a> {
        // A scrolling list keeps the 6px scrollbar strip clear on the right.
        let content = width - if self.diff_list_overflows { 6.0 } else { 0.0 };
        let widest = file
            .hunks
            .iter()
            .flat_map(|h| h.lines())
            .map(|l| l.old.max(l.new))
            .max()
            .unwrap_or(1);
        Columns::new(ui, &file.path, widest, (width, content), split)
    }

    fn diff_pen(&mut self) -> Pen<'_> {
        Pen {
            highlighter: &mut self.highlighter,
            heights: &mut self.diff_rows,
            wrap: self.diff_wrap,
        }
    }

    /// The height of `file` in the unified view, `width` wide: its header and its hunks' lines.
    pub(crate) fn unified_height(&self, ui: &Ui, file: &FileDiff, width: f32) -> f32 {
        let columns = self.diff_columns(ui, file, width, false);
        let lines = file.hunks.iter().flat_map(|hunk| hunk.lines());
        let cells = (&self.diff_rows, self.diff_wrap);
        let rows = lines.map(|l| cell_rows(cells, ui, &l.text, columns.content, columns.shift));
        FILE_HEADER + rows.sum::<usize>() as f32 * code_line_height()
    }

    /// One row: a line, or in the split view the old one beside the new one.
    /// Returns its rect; out of view it only keeps its place, without a
    /// layout.
    fn diff_row(
        &mut self,
        ui: &mut Ui,
        cells: [Option<Cell>; 2],
        columns: &Columns,
        spot: Option<Spot>,
    ) -> Option<Rect> {
        let height = self.diff_pen().height(ui, &cells, columns);
        let place = Rect::from_min_size(ui.cursor().min, Vec2::new(columns.width, height));
        if !ui.is_rect_visible(place) {
            if let Some(spot) = spot {
                self.diff_find.out_of_view(ui, spot, place);
            }
            ui.add_space(height);
            return None;
        }
        if let Some(spot) = spot {
            self.diff_find.in_view(spot);
        }
        let marks = [0, 1].map(|side| {
            spot.filter(|_| cells[side].is_some())
                .map_or(Vec::new(), |spot| self.diff_find.marks(spot.side(side)))
        });
        let (row, current) = self.diff_pen().row(ui, cells, columns, &marks);
        for current in current.into_iter().flatten() {
            self.diff_find.drawn(ui, current);
        }
        Some(row)
    }

    /// The base-ref combobox (`ComboboxPopup w-72`): search, the Branch /
    /// Remote header, Automatic, then the branches (`vcs.listRefs`).
    fn base_ref_popup(
        &mut self,
        ui: &mut Ui,
        anchor: Rect,
        thread_id: &str,
        cwd: &str,
        head: &str,
    ) {
        let query = self.base_ref_query.trim().to_owned();
        let mut refs = |kind: &str| -> Vec<Value> {
            let key = format!("refs:{cwd}\0{kind}\0{query}");
            if !self.diff_refs.contains_key(&key) {
                self.diff_refs.insert(key.clone(), Ok(Value::Null));
                let mut payload = json!({"cwd": cwd, "includeMatchingRemoteRefs": true, "refKind": kind, "limit": 100});
                if !query.is_empty() {
                    payload["query"] = json!(query);
                }
                self.send_request(key.clone(), "vcs.listRefs", payload);
            }
            self.diff_refs
                .get(&key)
                .and_then(|r| r.as_ref().ok())
                .and_then(|v| v["refs"].as_array().cloned())
                .unwrap_or_default()
        };
        let local: Vec<Value> = refs("local")
            .into_iter()
            .filter(|r| r["name"].as_str() != Some(head))
            .collect();
        let remote = refs("remote");
        let lowered = query.to_lowercase();
        let choices: Vec<(String, Option<String>, Option<String>)> =
            base_ref_choices(&local, &remote)
                .into_iter()
                .filter(|(label, l, r)| {
                    lowered.is_empty()
                        || label.to_lowercase().contains(&lowered)
                        || l.as_ref()
                            .is_some_and(|n| n.to_lowercase().contains(&lowered))
                        || r.as_ref()
                            .is_some_and(|n| n.to_lowercase().contains(&lowered))
                })
                .collect();
        let selected = self.diff_base_refs.get(thread_id).cloned();
        // Items: Automatic (only without a query), then the choices.
        let mut items: Vec<BaseRefItem> = Vec::new();
        if query.is_empty() {
            items.push(BaseRefItem {
                label: "Automatic".into(),
                value: None,
                pair: None,
                remote_only: false,
            });
        }
        for (label, l, r) in &choices {
            let value = match (&selected, r) {
                (Some(selected), Some(remote)) if selected == remote => remote.clone(),
                _ => l.clone().or_else(|| r.clone()).unwrap_or_default(),
            };
            let pair = l.clone().zip(r.clone());
            items.push(BaseRefItem {
                label: label.clone(),
                value: Some(value),
                pair,
                remote_only: l.is_none(),
            });
        }
        let rows = items.len().max(1) as f32;
        let height = 1.0 + 9.0 + 33.0 + 1.0 + 29.0 + 4.0 + (rows * 28.0).min(256.0) + 4.0 + 1.0;
        let rect = Rect::from_min_size(
            Pos2::new(anchor.left(), anchor.bottom() + 4.0),
            Vec2::new(288.0, height),
        );
        let mut open = self.open_menu.take();
        let mut query_text = self.base_ref_query.clone();
        let mut chosen: Option<Option<String>> = None;
        widgets::popup(ui, &mut open, BASE_REF_MENU, rect, anchor, |ui, rect| {
            let inner = rect.shrink(1.0);
            let search = Rect::from_min_size(
                Pos2::new(inner.left() + 12.0, inner.top() + 9.0),
                Vec2::new(inner.width() - 24.0, 33.0),
            );
            widgets::combobox_search(ui, search, &mut query_text, "Search refs...");
            let header = Rect::from_min_max(
                Pos2::new(inner.left(), search.bottom() + 1.0),
                Pos2::new(inner.right(), search.bottom() + 30.0),
            );
            ui.painter().rect_filled(
                Rect::from_min_size(
                    Pos2::new(header.left(), header.bottom() - 1.0),
                    Vec2::new(header.width(), 1.0),
                ),
                0.0,
                theme::alpha(theme::border(), 0.7),
            );
            let caps = |ui: &Ui, x: f32, text: &str| -> f32 {
                let mut job = egui::text::LayoutJob::default();
                let mut format =
                    widgets::format(font(10.0, Weight::Medium), theme::muted_foreground(), 14.0);
                format.extra_letter_spacing = 0.25;
                job.append(text, 0.0, format);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let width = galley.size().x;
                ui.painter().galley(
                    Pos2::new(x, header.top() + 8.0),
                    galley,
                    theme::muted_foreground(),
                );
                width
            };
            caps(ui, header.left() + 36.0, "BRANCH");
            let remote_width = {
                let mut job = egui::text::LayoutJob::default();
                let mut format =
                    widgets::format(font(10.0, Weight::Medium), theme::muted_foreground(), 14.0);
                format.extra_letter_spacing = 0.25;
                job.append("REMOTE", 0.0, format);
                ui.fonts_mut(|f| f.layout_job(job)).size().x
            };
            caps(ui, header.right() - 26.0 - remote_width, "REMOTE");
            let list = Rect::from_min_max(
                Pos2::new(inner.left(), header.bottom() + 4.0),
                Pos2::new(inner.right(), inner.bottom() - 4.0),
            );
            if items.is_empty() {
                widgets::text_in(
                    ui,
                    Rect::from_min_size(
                        list.min + Vec2::new(12.0, 0.0),
                        Vec2::new(list.width(), 28.0),
                    ),
                    "No matching refs.",
                    font(14.0, Weight::Regular),
                    theme::muted_foreground(),
                );
                return;
            }
            let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
            list_ui.set_clip_rect(list);
            egui::ScrollArea::vertical()
                .id_salt("diff-base-ref-list")
                .auto_shrink([false, false])
                .show(&mut list_ui, |ui| {
                    let origin = ui.max_rect().min;
                    for (index, item_data) in items.iter().enumerate() {
                        let BaseRefItem {
                            label,
                            value,
                            pair,
                            remote_only,
                        } = item_data;
                        let item = Rect::from_min_size(
                            Pos2::new(origin.x + 4.0, origin.y + index as f32 * 28.0),
                            Vec2::new(list.width() - 8.0, 28.0),
                        );
                        let response =
                            ui.interact(item, ui.id().with(("base-ref", index)), Sense::click());
                        let current = value.as_deref().map(str::to_owned) == selected;
                        if response.hovered() || current {
                            ui.painter()
                                .rect_filled(item, CornerRadius::same(6), theme::accent());
                        }
                        widgets::text_in(
                            ui,
                            Rect::from_min_max(
                                Pos2::new(item.left() + 8.0, item.top()),
                                Pos2::new(item.right() - 40.0, item.bottom()),
                            ),
                            label,
                            font(14.0, Weight::Regular),
                            theme::foreground(),
                        );
                        let mut handled = false;
                        if let Some((local_name, remote_name)) = pair {
                            // `Switch`: use the remote version of the branch.
                            let use_remote = value.as_deref() == Some(remote_name.as_str());
                            let track = Rect::from_min_size(
                                Pos2::new(item.right() - 30.0, item.center().y - 7.0),
                                Vec2::new(24.0, 14.0),
                            );
                            let switch = ui.interact(
                                track,
                                ui.id().with(("base-ref-remote", index)),
                                Sense::click(),
                            );
                            ui.painter().rect_filled(
                                track,
                                CornerRadius::same(7),
                                if use_remote {
                                    theme::primary()
                                } else {
                                    theme::overlay(0.08)
                                },
                            );
                            let thumb_x = if use_remote {
                                track.right() - 13.0
                            } else {
                                track.left() + 1.0
                            };
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(thumb_x, track.top() + 1.0),
                                    Vec2::splat(12.0),
                                ),
                                CornerRadius::same(6),
                                theme::background(),
                            );
                            if switch.clicked() {
                                chosen = Some(Some(if use_remote {
                                    local_name.clone()
                                } else {
                                    remote_name.clone()
                                }));
                                handled = true;
                            }
                        } else if *remote_only {
                            theme::paint_icon(
                                ui,
                                "check",
                                Rect::from_min_size(
                                    Pos2::new(item.right() - 18.0, item.top()),
                                    Vec2::new(12.0, 28.0),
                                ),
                                12.0,
                                theme::muted_foreground(),
                            );
                        }
                        if response.clicked() && !handled {
                            chosen = Some(value.clone());
                        }
                    }
                    ui.allocate_rect(
                        Rect::from_min_size(
                            origin,
                            Vec2::new(list.width(), items.len() as f32 * 28.0),
                        ),
                        Sense::hover(),
                    );
                });
        });
        self.base_ref_query = query_text;
        self.open_menu = open;
        if let Some(choice) = chosen {
            match choice {
                Some(base) => {
                    self.diff_base_refs.insert(thread_id.to_owned(), base);
                }
                None => {
                    self.diff_base_refs.remove(thread_id);
                }
            }
            self.open_menu = None;
        }
    }
}

/// What lays out and paints the rows of a diff, wherever it shows.
pub(crate) struct Pen<'a> {
    pub(crate) highlighter: &'a mut Highlighter,
    /// How many rows each wrapped cell took when it was last laid out.
    pub(crate) heights: &'a mut HashMap<u64, usize>,
    pub(crate) wrap: bool,
}

/// How many rows a cell takes: one unwrapped; wrapped, as many as when
/// it was last laid out, else an estimate from the monospace advance
/// (cells out of view are not laid out).
fn cell_rows(
    (heights, wraps): (&HashMap<u64, usize>, bool),
    ui: &Ui,
    text: &str,
    column: f32,
    shift: f32,
) -> usize {
    if !wraps {
        return 1;
    }
    let wrap = column - CODE_TEXT - shift - 8.0;
    if let Some(rows) = heights.get(&cell_key(text, wrap)) {
        return *rows;
    }
    let advance = widgets::text_width(ui, "0", theme::code_font()).max(1.0);
    let per_row = ((wrap / advance).floor() as usize).max(1);
    text.chars().count().div_ceil(per_row).max(1)
}

impl Pen<'_> {
    /// How high a row is, as far as is known before it is laid out.
    pub(crate) fn height(&self, ui: &Ui, cells: &[Option<Cell>; 2], columns: &Columns) -> f32 {
        let known = (&*self.heights, self.wrap);
        let rows = cells.iter().zip(columns.sides()).map(|(cell, (_, width))| {
            cell.map_or(1, |cell| {
                cell_rows(known, ui, cell.text, width, columns.shift)
            })
        });
        rows.max().unwrap_or(1) as f32 * code_line_height()
    }

    /// How high a row is, laid out if that is what it takes to know: for one that is about to show.
    pub(crate) fn settled(&mut self, ui: &Ui, cells: &[Option<Cell>; 2], columns: &Columns) -> f32 {
        for (cell, (_, width)) in cells.iter().zip(columns.sides()) {
            if self.wrap
                && let Some(cell) = cell
            {
                let wrap = columns.wraps_at(width);
                if !self.heights.contains_key(&cell_key(cell.text, wrap)) {
                    self.code_galley(ui, cell.text, columns, width);
                }
            }
        }
        self.height(ui, cells, columns)
    }

    /// Draws a row at the cursor, with the `marks` of each of its sides; where it is, and where the
    /// current mark of each side is.
    pub(crate) fn row(
        &mut self,
        ui: &mut Ui,
        cells: [Option<Cell>; 2],
        columns: &Columns,
        marks: &[Vec<Mark>; 2],
    ) -> (Rect, [Option<Rect>; 2]) {
        let sides = columns.sides();
        let galleys: [Option<Arc<egui::Galley>>; 2] = std::array::from_fn(|side| {
            let (_, width) = sides[side];
            Some(self.code_galley(ui, cells[side]?.text, columns, width))
        });
        let rows = galleys.iter().flatten().map(|g| g.rows.len()).max();
        let height = rows.unwrap_or(1).max(1) as f32 * code_line_height();
        let (row, _) = ui.allocate_exact_size(Vec2::new(columns.width, height), Sense::hover());
        let count = if columns.split { 2 } else { 1 };
        let mut current = [None; 2];
        for (side, galley) in galleys.into_iter().enumerate().take(count) {
            let (left, width) = sides[side];
            let column = Rect::from_min_size(
                Pos2::new(row.left() + left, row.top()),
                Vec2::new(width, height),
            );
            let (Some(cell), Some(galley)) = (cells[side], galley) else {
                let gap = if side == 0 { COLUMN_GAP } else { 0.0 };
                paint_filler(ui, column, gap, columns.shift);
                continue;
            };
            current[side] = paint_diff_cell(ui, column, cell, galley, columns.shift, &marks[side]);
        }
        (row, current)
    }

    /// Highlighted code for one cell `width` wide, wrapped to it when wrapping.
    fn code_galley(
        &mut self,
        ui: &Ui,
        text: &str,
        columns: &Columns,
        width: f32,
    ) -> Arc<egui::Galley> {
        let wrap = if self.wrap {
            columns.wraps_at(width)
        } else {
            f32::INFINITY
        };
        let galley = self.diff_line_galley(ui, text, columns.language, wrap);
        if self.wrap {
            if self.heights.len() > 50_000 {
                self.heights.clear();
            }
            self.heights
                .insert(cell_key(text, wrap), galley.rows.len().max(1));
        }
        galley
    }

    fn diff_line_galley(
        &mut self,
        ui: &Ui,
        line: &str,
        language: &str,
        wrap: f32,
    ) -> Arc<egui::Galley> {
        let mut job = LayoutJob::default();
        for (text, color) in self.highlighter.spans_or_plain(line, language) {
            job.append(
                &text,
                0.0,
                widgets::format(theme::code_font(), color, code_line_height()),
            );
        }
        if job.text.is_empty() {
            job.append(
                " ",
                0.0,
                widgets::format(theme::code_font(), theme::foreground(), code_line_height()),
            );
        }
        job.wrap.max_width = wrap;
        widgets::center_rows(ui.fonts_mut(|f| f.layout_job(job)))
    }
}

fn file_key(diff_key: &str, path: &str) -> String {
    format!("{diff_key}:{path}")
}

/// The diff style's two halves, stacked and split, from `at`; whether the split one was picked.
pub(crate) fn layout_toggle(ui: &mut Ui, at: Pos2, split: bool) -> Option<bool> {
    let segmented = Rect::from_min_size(at, Vec2::new(LAYOUT_TOGGLE, 28.0));
    ui.painter()
        .rect_filled(segmented, CornerRadius::same(10), theme::overlay(0.032));
    let stacked = Rect::from_min_size(segmented.min + Vec2::new(2.0, 2.0), Vec2::new(32.0, 24.0));
    let beside = stacked.translate(Vec2::new(34.0, 0.0));
    let mut picked = None;
    for (button, icon, tip, is_split) in [
        (stacked, "rows-3", "Stacked diff view", false),
        (beside, "columns-2", "Split diff view", true),
    ] {
        let active = split == is_split;
        let response = ui
            .interact(
                button,
                ui.id().with(("diff-style", is_split)),
                Sense::click(),
            )
            .on_hover_text(tip);
        if active {
            ui.painter()
                .rect_filled(button, CornerRadius::same(8), theme::overlay(0.0576));
        } else if response.hovered() {
            ui.painter()
                .rect_filled(button, CornerRadius::same(8), theme::accent());
        }
        theme::paint_icon(
            ui,
            icon,
            button,
            14.0,
            if active || response.hovered() {
                theme::foreground()
            } else {
                theme::muted_foreground()
            },
        );
        if response.clicked() {
            picked = Some(is_split);
        }
    }
    picked
}

fn centered_note(ui: &Ui, rect: Rect, text: &str) {
    let width = widgets::text_width(ui, text, font(12.0, Weight::Regular));
    widgets::text(
        ui,
        Pos2::new(rect.center().x - width / 2.0, rect.center().y - 8.0),
        text,
        font(12.0, Weight::Regular),
        theme::muted_foreground(),
        16.0,
    );
}

/// A quiet picker of the toolbar (`ghost-muted`): its label, cut to what `rect` leaves it, and a
/// chevron.
pub(crate) fn picker_button(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    label: &str,
    open: bool,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    let active = response.hovered() || open;
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::accent());
    }
    let color = if active {
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    let text = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top()),
        Pos2::new(rect.right() + 8.0 - PICKER, rect.bottom()),
    );
    widgets::text_in(ui, text, label, font(12.0, Weight::Medium), color);
    let chevron = Rect::from_min_size(
        Pos2::new(text.right() + 3.0, rect.top()),
        Vec2::new(14.0, rect.height()),
    );
    theme::paint_icon(ui, "chevron-down", chevron, 14.0, theme::alpha(color, 0.7));
    response
}

/// Opens and closes the menu below its button.
fn toggle_menu(
    ui: &Ui,
    button: &egui::Response,
    menu: &mut Option<context_menu::State>,
    closing: &mut bool,
) {
    // The press that closes an open menu must not reopen it on release.
    if menu.is_some() && ui.input(|i| i.pointer.primary_pressed()) && button.contains_pointer() {
        *closing = true;
    }
    if button.clicked() {
        *menu = (!std::mem::take(closing)).then(|| {
            let below = button.rect.left_bottom() + Vec2::new(0.0, 4.0);
            context_menu::State::dropdown(below)
        });
    }
}

/// What the row of a file says of it.
pub(crate) struct Heading<'a> {
    pub(crate) path: &'a str,
    /// The path as it is shown.
    pub(crate) name: &'a str,
    pub(crate) status: FileStatus,
    /// How many lines it adds and removes, when there is room to say it.
    pub(crate) counts: Option<(u64, u64)>,
    pub(crate) open: bool,
    /// The room left at its right for something else.
    pub(crate) aside: f32,
}

/// The row of a file whose path was drawn.
pub(crate) struct Head {
    pub(crate) row: egui::Response,
    path: Rect,
}

impl Heading<'_> {
    pub(crate) fn show(&self, ui: &mut Ui, width: f32) -> Head {
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, FILE_HEADER), Sense::hover());
        let response = ui.interact(row, ui.id().with(("diff-file", self.path)), Sense::click());
        widgets::name_button(&response, self.name);
        if self.open {
            ui.painter().rect_filled(
                Rect::from_min_size(row.min, Vec2::new(3.0, row.height())),
                0.0,
                theme::overlay(0.25),
            );
        }
        let chevron = Rect::from_min_size(
            Pos2::new(row.left() + 6.0, row.top() + 6.0),
            Vec2::splat(20.0),
        );
        if self.open {
            ui.painter()
                .rect_filled(chevron, CornerRadius::same(6), theme::accent());
        }
        theme::paint_icon(
            ui,
            if self.open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            chevron,
            16.0,
            MODIFIED,
        );
        let (status_icon, status_color) = match self.status {
            FileStatus::Added => ("diffs-symbol-added", added()),
            FileStatus::Deleted => ("diffs-symbol-deleted", deleted()),
            FileStatus::Renamed => ("diffs-symbol-moved", MODIFIED),
            FileStatus::Modified => ("diffs-symbol-modified", MODIFIED),
        };
        theme::paint_icon(
            ui,
            status_icon,
            Rect::from_min_size(
                Pos2::new(row.left() + 34.0, row.top()),
                Vec2::new(16.0, row.height()),
            ),
            16.0,
            status_color,
        );
        let after = if self.counts.is_some() { 110.0 } else { 36.0 };
        let path = Rect::from_min_max(
            Pos2::new(row.left() + 58.0, row.top()),
            Pos2::new(row.right() - after - self.aside, row.bottom()),
        );
        let (font, color) = (font(13.0, Weight::Regular), theme::foreground());
        let width = widgets::text_in(ui, path, self.name, font, color);
        Head {
            row: response,
            path: Rect::from_min_size(path.min, Vec2::new(width, row.height())),
        }
    }
}

impl Head {
    /// The path, for a pointer: it is told whole when it was cut.
    pub(crate) fn path(&self, ui: &Ui, heading: &Heading<'_>, sense: Sense) -> egui::Response {
        let path = ui.interact(self.path, ui.id().with(("diff-open", heading.path)), sense);
        let whole = widgets::text_width(ui, heading.name, font(13.0, Weight::Regular));
        match whole > self.path.width() + 1.0 {
            true => path.on_hover_text(heading.name),
            false => path,
        }
    }

    /// Draws what follows the path; whether the row was clicked.
    pub(crate) fn finish(&self, ui: &mut Ui, heading: &Heading<'_>) -> bool {
        let row = self.row.rect;
        let copy = Rect::from_min_size(
            Pos2::new(self.path.right() + 8.0, row.top() + 6.0),
            Vec2::splat(20.0),
        );
        if widgets::icon_button(
            ui,
            copy,
            ("copy-path", heading.path),
            "copy",
            12.0,
            theme::muted_foreground(),
            "Copy path",
        )
        .clicked()
        {
            ui.ctx().copy_text(heading.path.to_owned());
            return false;
        }
        // Counts show only when non-zero, additions rightmost.
        let mono = egui::FontId::monospace(12.0);
        let mut right = row.right() - 12.0 - heading.aside;
        let (additions, deletions) = heading.counts.unwrap_or_default();
        for (count, sign, color) in [
            (additions, "+", theme::diff_addition()),
            (deletions, "-", theme::diff_deletion()),
        ] {
            if count == 0 {
                continue;
            }
            let text = format!("{sign}{count}");
            let width = widgets::text_width(ui, &text, mono.clone());
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(right - width, row.top()), row.max),
                &text,
                mono.clone(),
                color,
            );
            right -= width + 6.0;
        }
        self.row.clicked()
    }
}

/// How the rows of a file are laid out.
pub(crate) struct Columns<'a> {
    language: &'a str,
    /// The list's width, and what the rows use of it (without the scrollbar's strip).
    width: f32,
    content: f32,
    /// What the number gutter takes beyond three digits.
    shift: f32,
    split: bool,
}

/// Between the sides of the split view.
const COLUMN_GAP: f32 = 2.0;

impl<'a> Columns<'a> {
    /// Those of the file at `path`, whose largest line number is `widest`.
    pub(crate) fn new(
        ui: &Ui,
        path: &'a str,
        widest: u32,
        (width, content): (f32, f32),
        split: bool,
    ) -> Self {
        // The number gutter fits the file's widest line number; the offsets
        // below are measured for three digits.
        let digit = widgets::text_width(ui, "0", theme::code_font());
        Self {
            language: path.rsplit('.').next().unwrap_or_default(),
            width,
            content,
            shift: (widest.to_string().len() as f32 - 3.0) * digit,
            split,
        }
    }

    /// The room of the code in a column of that `width`.
    fn wraps_at(&self, width: f32) -> f32 {
        width - CODE_TEXT - self.shift - 8.0
    }

    /// How many characters of code a line has room for.
    pub(crate) fn letters(&self, ui: &Ui) -> usize {
        let advance = widgets::text_width(ui, "0", theme::code_font()).max(1.0);
        let [(_, width), _] = self.sides();
        ((self.wraps_at(width) / advance).floor() as usize).max(1)
    }

    /// The gutters of a row drawn at `row`, where the numbers are.
    pub(crate) fn gutters(&self, row: Rect) -> [Rect; 2] {
        self.sides().map(|(left, _)| {
            let size = Vec2::new(GUTTER + self.shift, row.height());
            Rect::from_min_size(row.min + Vec2::new(left, 0.0), size)
        })
    }

    /// Where each side starts from the row's left, and its width; the unified view has the first.
    fn sides(&self) -> [(f32, f32); 2] {
        if !self.split {
            return [(0.0, self.content), (0.0, 0.0)];
        }
        let left = ((self.content - COLUMN_GAP) / 2.0).floor();
        let right = left + COLUMN_GAP;
        [(0.0, left), (right, self.content - right)]
    }
}

/// What one side of a row shows.
#[derive(Clone, Copy)]
pub(crate) struct Cell<'a> {
    kind: LineKind,
    number: u32,
    text: &'a str,
    /// Byte ranges of `text` that changed relative to the paired line.
    emphasis: &'a [(usize, usize)],
}

impl<'a> Cell<'a> {
    /// `line` on one side of a row (0 for the old one), or on the only one that a stacked row has.
    pub(crate) fn of(line: &'a diff::Line, split: bool, side: usize) -> Self {
        Self {
            kind: line.kind,
            number: match (split, side) {
                (false, _) => line.number(),
                (true, 0) => line.old,
                (true, _) => line.new,
            },
            text: &line.text,
            emphasis: &line.emphasis,
        }
    }
}

/// Whether a file has unchanged lines around its hunks, to load and to show.
fn expandable(file: &FileDiff) -> bool {
    matches!(file.status, FileStatus::Modified | FileStatus::Renamed)
}

/// A line, and its place among the lines of its file in unified order.
type CountedLine<'a> = (usize, &'a diff::Line);

/// The rows of a hunk as they are drawn: one line each, or the old side beside the new one.
/// `first`: how many lines the hunks before it have.
fn hunk_rows(hunk: &diff::Hunk, split: bool, first: usize) -> Vec<[Option<CountedLine<'_>>; 2]> {
    if !split {
        let lines = hunk.lines().enumerate();
        return lines.map(|(i, l)| [Some((first + i, l)), None]).collect();
    }
    let mut rows = Vec::new();
    let mut next = first;
    for block in &hunk.blocks {
        match block {
            Block::Context(lines) => {
                let both = |(i, line)| [Some((next + i, line)); 2];
                rows.extend(lines.iter().enumerate().map(both));
                next += lines.len();
            }
            Block::Change {
                deletions,
                additions,
            } => {
                let added = next + deletions.len();
                rows.extend((0..deletions.len().max(additions.len())).map(|i| {
                    [
                        deletions.get(i).map(|line| (next + i, line)),
                        additions.get(i).map(|line| (added + i, line)),
                    ]
                }));
                next = added + additions.len();
            }
        }
    }
    rows
}

/// "N unmodified lines": centered between rules in the unified view,
/// left-aligned without rules in the split view.
/// `content` is the width the rows use (the list minus a scrollbar strip).
/// Returns whether a clickable separator (an expandable gap) was clicked.
pub(crate) fn separator_row(
    ui: &mut Ui,
    width: f32,
    content: f32,
    text: &str,
    split: bool,
    clickable: bool,
) -> bool {
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (allocated, response) = ui.allocate_exact_size(Vec2::new(width, SEPARATOR), sense);
    let clicked = response.clicked();
    let text_color = if clickable && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    let label_width = widgets::text_width(ui, text, font(11.0, Weight::Regular));
    if split {
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(allocated.left() + 16.0, allocated.top()),
                allocated.max,
            ),
            text,
            font(11.0, Weight::Regular),
            text_color,
        );
        return clicked;
    }
    let row = Rect::from_min_size(allocated.min, Vec2::new(content - 4.0, SEPARATOR));
    let center = row.center();
    let line_y = center.y.round();
    let left = Rect::from_min_max(
        Pos2::new(row.left() + 8.0, line_y),
        Pos2::new(center.x - label_width / 2.0 - 8.0, line_y + 1.0),
    );
    let right = Rect::from_min_max(
        Pos2::new(center.x + label_width / 2.0 + 8.0, line_y),
        Pos2::new(row.right() - 8.0, line_y + 1.0),
    );
    ui.painter().rect_filled(left, 0.0, theme::shade(29));
    ui.painter().rect_filled(right, 0.0, theme::shade(29));
    widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(center.x - label_width / 2.0, row.top()), row.max),
        text,
        font(11.0, Weight::Regular),
        text_color,
    );
    clicked
}

/// Rectangles covering the glyphs of `text[start..end]` in `galley`.
fn glyph_spans(galley: &egui::Galley, text: &str, start: usize, end: usize) -> Vec<Rect> {
    let first = text[..start].chars().count();
    let last = text[..end].chars().count();
    let mut out = Vec::new();
    let mut index = 0usize;
    for placed in &galley.rows {
        let mut span: Option<(f32, f32)> = None;
        for glyph in &placed.row.glyphs {
            if index >= first && index < last {
                let right = glyph.pos.x + glyph.advance_width;
                span = Some(span.map_or((glyph.pos.x, right), |(l, _)| (l, right)));
            }
            index += 1;
        }
        if let Some((l, r)) = span {
            let top = placed.pos.y + 1.0;
            out.push(Rect::from_min_max(
                Pos2::new(placed.pos.x + l, top),
                Pos2::new(placed.pos.x + r, top + code_line_height() - 2.0),
            ));
        }
        if placed.ends_with_newline {
            index += 1;
        }
    }
    out
}

/// Offsets inside a diff column (unified, or each split side).
const BAR: f32 = 4.0;
const GUTTER: f32 = 47.0;
const NUMBER_RIGHT: f32 = 40.0;
const CODE_BG: f32 = 49.0;
const CODE_TEXT: f32 = 57.0;

/// A wrapped diff cell's key in `diff_rows`.
fn cell_key(text: &str, wrap: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (text, wrap.to_bits()).hash(&mut hasher);
    hasher.finish()
}

/// A find's matches (`--diffs-search-match`), and the current one.
const FOUND: Color32 = Color32::from_rgba_unmultiplied_const(255, 150, 50, 102);
const FOUND_CURRENT: Color32 = Color32::from_rgba_unmultiplied_const(0, 159, 255, 115);

/// One line in a column: change bar and tints, gutter number, emphasis,
/// a find's matches and highlighted code. Returns where the current match is.
fn paint_diff_cell(
    ui: &Ui,
    column: Rect,
    line: Cell,
    galley: Arc<egui::Galley>,
    shift: f32,
    marks: &[Mark],
) -> Option<Rect> {
    let painter = ui.painter();
    let (gutter, number_right, code_bg, code_text) = (
        GUTTER + shift,
        NUMBER_RIGHT + shift,
        CODE_BG + shift,
        CODE_TEXT + shift,
    );
    let (tint, bar, number_color, emphasis) = match line.kind {
        LineKind::Deletion => (
            Some(deletion_row()),
            Some(deleted()),
            deleted(),
            deletion_emphasis(),
        ),
        LineKind::Addition => (
            Some(addition_row()),
            Some(added()),
            added(),
            addition_emphasis(),
        ),
        LineKind::Context => (None, None, context_number(), Color32::TRANSPARENT),
    };
    if let Some(tint) = tint {
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(column.left() + BAR, column.top()),
                Pos2::new(column.left() + gutter, column.bottom()),
            ),
            0.0,
            tint,
        );
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(column.left() + code_bg, column.top()), column.max),
            0.0,
            tint,
        );
    }
    if let Some(bar) = bar {
        if line.kind == LineKind::Deletion {
            // Dashed deletion bar.
            let mut y = column.top();
            while y < column.bottom() {
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(column.left(), y),
                        Vec2::new(BAR, 2.0f32.min(column.bottom() - y)),
                    ),
                    0.0,
                    bar,
                );
                y += 4.0;
            }
        } else {
            painter.rect_filled(
                Rect::from_min_size(column.min, Vec2::new(BAR, column.height())),
                0.0,
                bar,
            );
        }
    }
    // Text sits 1px above egui's centered line box.
    let top = column.top() - 1.0;
    let number = line.number.to_string();
    let number_font = theme::code_font();
    let number_width = widgets::text_width(ui, &number, number_font.clone());
    widgets::text(
        ui,
        Pos2::new(column.left() + number_right - number_width, top),
        &number,
        number_font,
        number_color,
        code_line_height(),
    );
    let code = Rect::from_min_max(
        Pos2::new(column.left() + code_text, column.top()),
        column.max,
    );
    let spans = |start: usize, end: usize| glyph_spans(&galley, line.text, start, end);
    let current = marks
        .iter()
        .find(|mark| mark.current)
        .and_then(|mark| spans(mark.bytes.start, mark.bytes.end).first().copied());
    // An unwrapped line that runs past its column slides until the current match shows.
    let wraps = galley.job.wrap.max_width.is_finite();
    let slide = current.filter(|_| !wraps).map_or(0.0, |rect| {
        let past = rect.right() + 24.0 - code.width();
        past.clamp(0.0, rect.left().max(0.0))
    });
    let origin = Pos2::new(code.left() - slide, top);
    let painter = painter.with_clip_rect(code.intersect(painter.clip_rect()));
    let highlight = |start: usize, end: usize, color: Color32| {
        for range in spans(start, end) {
            painter.rect_filled(
                range.translate(origin.to_vec2()),
                CornerRadius::same(2),
                color,
            );
        }
    };
    for (start, end) in line.emphasis {
        highlight(*start, *end, emphasis);
    }
    for mark in marks {
        let color = if mark.current { FOUND_CURRENT } else { FOUND };
        highlight(mark.bytes.start, mark.bytes.end, color);
    }
    painter.galley(origin, galley, theme::foreground());
    current.map(|rect| rect.translate(origin.to_vec2()))
}

/// The empty side of a split row: a tinted gutter and diagonal hatching that
/// runs `gap` past the column into the middle gap.
fn paint_filler(ui: &Ui, column: Rect, gap: f32, shift: f32) {
    let painter = ui.painter();
    painter.rect_filled(
        Rect::from_min_max(
            column.min,
            Pos2::new(column.left() + GUTTER + shift, column.bottom()),
        ),
        0.0,
        theme::overlay(0.037),
    );
    let hatch = Rect::from_min_max(
        Pos2::new(column.left() + GUTTER + shift, column.top()),
        Pos2::new(column.right() + gap, column.bottom()),
    );
    let clipped = painter.with_clip_rect(hatch.intersect(painter.clip_rect()));
    let stroke = egui::Stroke::new(std::f32::consts::SQRT_2, theme::overlay(0.075));
    // "/" stripes 2px wide every 8px, phased on screen coordinates.
    let height = hatch.height();
    let mut c = ((hatch.left() + hatch.top()) / 8.0).floor() * 8.0 + 4.5;
    while c - hatch.top() - height < hatch.right() + 8.0 {
        clipped.line_segment(
            [
                Pos2::new(c - hatch.top(), hatch.top()),
                Pos2::new(c - hatch.top() - height, hatch.bottom()),
            ],
            stroke,
        );
        c += 8.0;
    }
}

/// `--trees-git-*-color` for a file status.
fn status_color(status: FileStatus) -> Color32 {
    match status {
        FileStatus::Added => added(),
        FileStatus::Deleted => deleted(),
        FileStatus::Renamed | FileStatus::Modified => TREE_MODIFIED,
    }
}

const TREE_MODIFIED: Color32 = Color32::from_rgb(0x08, 0xc0, 0xef); // --trees-status-modified

/// One visible row of the diff file tree.
#[derive(Debug, PartialEq)]
pub(crate) struct TreeRow {
    /// File path, or folder path ending in "/".
    pub(crate) path: String,
    pub(crate) name: String,
    depth: usize,
    pub(crate) directory: bool,
    pub(crate) open: bool,
    /// A file's status; folders take any status to show their dot.
    status: Option<FileStatus>,
}

/// Deeper than this, the rest of a path is one name: a tree is walked folder by folder.
const DEEPEST: usize = 200;

impl TreeRow {
    /// Draws it in `item`, with the `guides` of the folders it is in.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        item: Rect,
        response: &egui::Response,
        selected: bool,
        guides: bool,
    ) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(
                item,
                CornerRadius::same(5),
                theme::alpha(theme::foreground(), 0.12),
            );
        } else if response.hovered() {
            painter.rect_filled(
                item,
                CornerRadius::same(5),
                theme::alpha(theme::foreground(), 0.07),
            );
        }
        // One indent guide per ancestor level, centered on its icon slot.
        let guide = theme::alpha(Color32::from_rgb(0x84, 0x84, 0x8a), 0.25 * 0.75);
        for level in 0..self.depth * usize::from(guides) {
            let x = item.left() + 6.0 + level as f32 * 19.0 + 7.5;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x, item.top()), Pos2::new(x + 1.0, item.bottom())),
                0.0,
                guide,
            );
        }
        let slot = Rect::from_min_size(
            Pos2::new(item.left() + 6.0 + self.depth as f32 * 19.0, item.top()),
            Vec2::new(16.0, 24.0),
        );
        let status_color = self.status.map(status_color);
        if self.directory {
            theme::paint_icon(
                ui,
                if self.open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                // Pierre's chevron is wider than a 16px Lucide one.
                slot.translate(Vec2::new(0.0, 1.0)),
                20.0,
                Color32::from_rgb(0x84, 0x84, 0x8a),
            );
        } else {
            let extension = self.name.rsplit('.').next().unwrap_or_default();
            let (icon, color) = crate::ui::markdown::language_icon(extension)
                .unwrap_or(("file-text", Color32::from_rgb(0xad, 0xad, 0xb1)));
            theme::paint_icon(ui, icon, slot, 16.0, color);
        }
        let name_color = if self.directory {
            theme::foreground()
        } else {
            status_color.unwrap_or(theme::foreground())
        };
        widgets::text_in(
            ui,
            Rect::from_min_max(
                // Folder names sit 5px after the chevron, file names 4px after the icon.
                Pos2::new(
                    slot.right() + if self.directory { 5.0 } else { 4.0 },
                    item.top(),
                ),
                Pos2::new(item.right() - 22.0, item.bottom()),
            ),
            &self.name,
            font(12.0, Weight::Regular),
            name_color,
        );
        // Git lane: a dot for folders with changes, the letter for files.
        let lane = Pos2::new(item.right() - 11.5, item.center().y + 1.0);
        if self.directory {
            // A folder holding changes always shows the modified color.
            painter.circle_filled(lane, 3.0, theme::alpha(TREE_MODIFIED, 0.5));
        } else if let (Some(status), Some(color)) = (self.status, status_color) {
            let letter = match status {
                FileStatus::Added => "A",
                FileStatus::Deleted => "D",
                FileStatus::Renamed => "R",
                FileStatus::Modified => "M",
            };
            let width = widgets::text_width(ui, letter, font(12.0, Weight::SemiBold));
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(item.right() - 7.0 - width, item.top()), item.max),
                letter,
                font(12.0, Weight::SemiBold),
                color,
            );
        }
    }
}

/// Rows of the tree (`compareDiffFileTreeEntries`): siblings follow the diff's
/// order, a folder taking its first file's position; single-child folder
/// chains read as one "a/b" folder and collapsed folders hide their contents.
pub(crate) fn tree_rows(
    files: &[&FileDiff],
    collapsed: &std::collections::BTreeSet<String>,
) -> Vec<TreeRow> {
    #[derive(Default)]
    struct Node {
        position: usize,
        folders: std::collections::BTreeMap<String, Node>,
        files: Vec<(usize, usize)>, // (position, file index)
    }
    let mut root = Node::default();
    for (index, file) in files.iter().enumerate() {
        let segments: Vec<&str> = file.path.splitn(DEEPEST, '/').collect();
        let mut node = &mut root;
        for segment in &segments[..segments.len() - 1] {
            node = node
                .folders
                .entry((*segment).to_owned())
                .or_insert_with(|| Node {
                    position: index,
                    ..Default::default()
                });
        }
        node.files.push((index, index));
    }
    fn walk(
        node: &Node,
        prefix: &str,
        depth: usize,
        files: &[&FileDiff],
        collapsed: &std::collections::BTreeSet<String>,
        rows: &mut Vec<TreeRow>,
    ) {
        enum Entry<'a> {
            Folder(&'a str, &'a Node),
            File(usize),
        }
        let mut entries: Vec<(usize, Entry)> = node
            .folders
            .iter()
            .map(|(name, child)| (child.position, Entry::Folder(name, child)))
            .chain(node.files.iter().map(|(pos, i)| (*pos, Entry::File(*i))))
            .collect();
        entries.sort_by_key(|(position, _)| *position);
        for (_, entry) in entries {
            match entry {
                Entry::Folder(name, child) => {
                    // Flatten a chain of folders that each hold a single folder.
                    let mut name = name.to_owned();
                    let mut child = child;
                    while child.files.is_empty() && child.folders.len() == 1 {
                        let (next_name, next) = child.folders.iter().next().expect("one folder");
                        name = format!("{name}/{next_name}");
                        child = next;
                    }
                    let path = format!("{prefix}{name}/");
                    let open = !collapsed.contains(&path);
                    rows.push(TreeRow {
                        path: path.clone(),
                        name,
                        depth,
                        directory: true,
                        open,
                        status: Some(files[child.position].status),
                    });
                    if open {
                        walk(child, &path, depth + 1, files, collapsed, rows);
                    }
                }
                Entry::File(index) => {
                    let file = &files[index];
                    rows.push(TreeRow {
                        path: file.path.clone(),
                        name: file.path.rsplit('/').next().unwrap_or_default().to_owned(),
                        depth,
                        directory: false,
                        open: false,
                        status: Some(file.status),
                    });
                }
            }
        }
    }
    let mut rows = Vec::new();
    walk(&root, "", 0, files, collapsed, &mut rows);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_refs_pair_local_branches_with_origin() {
        let local = vec![json!({"name": "main"}), json!({"name": "dev"})];
        let remote = vec![
            json!({"name": "fork/main", "remoteName": "fork"}),
            json!({"name": "origin/main", "remoteName": "origin"}),
            json!({"name": "origin/release", "remoteName": "origin"}),
        ];
        let choices = base_ref_choices(&local, &remote);
        assert_eq!(
            choices[0],
            (
                "main".into(),
                Some("main".into()),
                Some("origin/main".into())
            )
        );
        assert_eq!(choices[1], ("dev".into(), Some("dev".into()), None));
        assert_eq!(choices[2].0, "fork/main");
        assert_eq!(
            choices[3],
            ("origin/release".into(), None, Some("origin/release".into()))
        );
    }

    fn file(path: &str) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            status: FileStatus::Modified,
            hunks: Vec::new(),
            additions: 0,
            deletions: 0,
            binary: false,
        }
    }

    /// Inventory 1.8: a turn's diff has one patch for the thread's folder and one a repository.
    #[test]
    fn a_turns_diff_lists_the_files_of_every_repository() {
        let patch = |path: &str| {
            format!(
                "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+b\n"
            )
        };
        let paths = |reply: Value| match DiffLoad::from_result(Ok(reply)) {
            DiffLoad::Loaded(Loaded { files, .. }) => files
                .iter()
                .map(|f| f.diff.path.clone())
                .collect::<Vec<_>>(),
            _ => panic!("a reply loads"),
        };
        let renamed = "diff --git a/old.rs b/new.rs\nsimilarity index 100%\nrename from old.rs\n\
            rename to new.rs\n";
        assert_eq!(
            paths(json!({"diff": patch("main.rs"), "repositories": [
                {"name": "lib", "repositoryPath": "/work/lib", "relativePath": "../lib",
                    "diff": patch("main.rs")},
                {"name": "api", "repositoryPath": "/work/shop/api", "relativePath": "api",
                    "diff": renamed},
                {"name": "empty", "repositoryPath": "/e", "relativePath": "e", "diff": ""}]})),
            ["main.rs", "../lib/main.rs", "api/new.rs"]
        );
        // A project of one repository, or a reply that says less than it should.
        assert_eq!(paths(json!({"diff": patch("a")})), ["a"]);
        assert_eq!(
            paths(json!({"diff": patch("a"), "repositories": null})),
            ["a"]
        );
        assert_eq!(
            paths(json!({"diff": "", "repositories": [3, {"name": "lib", "diff": patch("a")}]})),
            ["lib/a"]
        );
        let load = DiffLoad::from_result(Ok(json!({"diff": "", "repositories": [
            {"name": "api", "repositoryPath": "/api", "relativePath": "api", "diff": renamed}]})));
        assert!(matches!(load, DiffLoad::Loaded(Loaded { files, .. })
            if files[0].diff.old_path.as_deref() == Some("api/old.rs")));
    }

    #[test]
    fn tree_rows_flatten_chains_and_keep_diff_order() {
        let files = [file("src/ui/a.rs"), file("README.md"), file("src/ui/b.rs")];
        let names = |collapsed: &std::collections::BTreeSet<String>| {
            tree_rows(&files.each_ref(), collapsed)
                .into_iter()
                .map(|r| (r.name, r.depth))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&Default::default()),
            [
                ("src/ui".to_owned(), 0),
                ("a.rs".to_owned(), 1),
                ("b.rs".to_owned(), 1),
                ("README.md".to_owned(), 0),
            ]
        );
        let collapsed = ["src/ui/".to_owned()].into_iter().collect();
        assert_eq!(
            names(&collapsed),
            [("src/ui".to_owned(), 0), ("README.md".to_owned(), 0)]
        );
    }
}
