//! Changed files card under an assistant message (`ChangedFilesTree.tsx`,
//! `lib/turnDiffTree.ts`, `DiffStatLabel.tsx`). T3 0.1.17 has no such card any more; this one
//! follows its last version, with one tree for each repository the run changed.
use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, CornerRadius, Pos2, Rect, Response, Sense, Ui, Vec2};

use crate::app::App;
use crate::model::CheckpointFile;
use crate::theme::{self, Weight, font};
use crate::timeline::{FolderChanges, RunChanges};
use crate::ui::diff_panel::DiffScope;
use crate::ui::widgets;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Directory {
        name: String,
        path: String,
        stat: (u64, u64),
        children: Vec<Node>,
    },
    File {
        name: String,
        path: String,
        stat: (u64, u64),
    },
}

#[derive(Default)]
struct Dir {
    stat: (u64, u64),
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, String, (u64, u64))>,
}

fn natural_key(name: &str) -> String {
    name.to_lowercase()
}

fn to_nodes(dir: &Dir, prefix: &str) -> Vec<Node> {
    let mut dirs: Vec<(&String, &Dir)> = dir.dirs.iter().collect();
    dirs.sort_by_key(|(name, _)| natural_key(name));
    let mut nodes: Vec<Node> = dirs
        .into_iter()
        .map(|(name, child)| {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            compact(Node::Directory {
                name: name.clone(),
                children: to_nodes(child, &path),
                path,
                stat: child.stat,
            })
        })
        .collect();
    let mut files = dir.files.clone();
    files.sort_by_key(|(name, _, _)| natural_key(name));
    nodes.extend(
        files
            .into_iter()
            .map(|(name, path, stat)| Node::File { name, path, stat }),
    );
    nodes
}

/// Folds single-directory chains into one node (`src/ui` instead of `src` › `ui`).
fn compact(node: Node) -> Node {
    let Node::Directory {
        mut name,
        mut path,
        mut stat,
        mut children,
    } = node
    else {
        return node;
    };
    while children.len() == 1 && matches!(children[0], Node::Directory { .. }) {
        let Some(Node::Directory {
            name: child_name,
            path: child_path,
            stat: child_stat,
            children: grandchildren,
        }) = children.pop()
        else {
            break;
        };
        name = format!("{name}/{child_name}");
        path = child_path;
        stat = child_stat;
        children = grandchildren;
    }
    Node::Directory {
        name,
        path,
        stat,
        children,
    }
}

/// Port of `buildTurnDiffTree`.
pub fn build_tree(files: &[CheckpointFile]) -> Vec<Node> {
    let mut root = Dir::default();
    for file in files {
        let segments: Vec<&str> = file
            .path
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .collect();
        let Some((file_name, dirs)) = segments.split_last() else {
            continue;
        };
        let stat = (file.additions, file.deletions);
        root.stat.0 += stat.0;
        root.stat.1 += stat.1;
        let mut current = &mut root;
        for segment in dirs {
            current = current.dirs.entry((*segment).to_owned()).or_default();
            current.stat.0 += stat.0;
            current.stat.1 += stat.1;
        }
        current
            .files
            .push(((*file_name).to_owned(), file.path.clone(), stat));
    }
    to_nodes(&root, "")
}

/// `formatCompactDiffCount`.
fn compact_count(value: u64) -> String {
    let scaled = |value: f64, suffix: &str| {
        if value < 10.0 {
            let text = format!("{value:.1}");
            format!("{}{suffix}", text.trim_end_matches(".0"))
        } else {
            format!("{}{suffix}", value.round())
        }
    };
    match value {
        0..1_000 => value.to_string(),
        1_000..1_000_000 => scaled(value as f64 / 1e3, "k"),
        1_000_000..1_000_000_000 => scaled(value as f64 / 1e6, "m"),
        _ => scaled(value as f64 / 1e9, "b"),
    }
}

fn file_icon(name: &str) -> &'static str {
    let extension = name.rsplit('.').next().unwrap_or_default();
    match extension {
        "rs" => "lang-rust",
        "ts" | "mts" | "cts" => "lang-typescript",
        "tsx" | "jsx" => "lang-react",
        "js" | "mjs" | "cjs" => "lang-javascript",
        "py" => "lang-python",
        "sh" | "bash" | "zsh" => "lang-bash",
        "json" => "lang-json",
        "md" => "lang-markdown",
        "css" => "lang-css",
        "html" => "lang-html",
        "go" => "lang-go",
        "c" | "h" => "lang-c",
        "cpp" | "hpp" | "cc" => "lang-cpp",
        "rb" => "lang-ruby",
        "swift" => "lang-swift",
        "zig" => "lang-zig",
        "yml" | "yaml" => "lang-yml",
        "sql" => "lang-database",
        "vue" => "lang-vue",
        "svelte" => "lang-svelte",
        "scss" | "sass" => "lang-sass",
        _ => "file-text",
    }
}

impl App {
    /// Paints the card at the cursor; returns nothing, allocates its height.
    pub(crate) fn changed_files_card(&mut self, ui: &mut Ui, changes: &RunChanges, width: f32) {
        let turn_id = changes.run_id.as_str();
        let has_dirs = changes.folders.iter().any(has_directories);
        let expand_key = format!("changed-files:{turn_id}");
        let all_expanded = self.expansion.groups.contains(&expand_key);
        let project = self
            .current_thread()
            .and_then(|t| self.state.projects.iter().find(|p| p.id == t.project_id))
            .map_or("Project folder", |p| p.title.as_str());
        let rows = card_rows(changes, project, all_expanded, &self.expansion.groups);
        // The panel's diff is the main thread's: another thread offers none.
        let offers_diff = !self.in_panel();
        let unlisted = if offers_diff { changes.unlisted() } else { 0 };
        let footer = if unlisted > 0 { 32.0 } else { 0.0 };
        let height = 40.0 + 8.0 + rows.len() as f32 * 28.0 + 8.0 + footer;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), theme::overlay(0.016));

        // Header.
        let header = Rect::from_min_size(rect.min, Vec2::new(width, 40.0));
        let totals = changes.totals();
        let count = totals.count;
        let label = format!("{count} changed file{}", if count == 1 { "" } else { "s" });
        // "Open diff" keeps its label from 24rem of card (`@[24rem]/changed-files`).
        let open_width = if !offers_diff {
            0.0
        } else if width >= 384.0 {
            20.0 + widgets::text_width(ui, "Open diff", font(12.0, Weight::Medium)) + 7.0
        } else {
            24.0
        };
        let open = Rect::from_min_size(
            Pos2::new(header.right() - 12.0 - open_width, header.top() + 8.0),
            Vec2::new(open_width, 24.0),
        );
        // The counts truncate before the header's buttons.
        let actions_left = open.left() - if has_dirs { 28.0 } else { 0.0 } - 8.0;
        let header = Rect::from_min_max(header.min, Pos2::new(actions_left, header.bottom()));
        let mut x = header.left() + 12.0;
        x += widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(x, header.top()), header.max),
            &label,
            font(12.0, Weight::Medium),
            theme::foreground(),
        ) + 12.0;
        let (additions, deletions) = (totals.additions, totals.deletions);
        if (additions > 0 || deletions > 0) && x < header.right() {
            let mono = theme::font(12.0, Weight::Medium);
            let mono = eframe::egui::FontId::new(mono.size, eframe::egui::FontFamily::Monospace);
            x += widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x, header.top()), header.max),
                &format!("+{}", compact_count(additions)),
                mono.clone(),
                theme::diff_addition(),
            ) + 4.0;
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x, header.top()), header.max),
                &format!("-{}", compact_count(deletions)),
                mono,
                theme::diff_deletion(),
            );
        }
        if offers_diff {
            let (response, color) = ghost_button(ui, open, ("open-diff", turn_id), "Open diff");
            theme::paint_icon(
                ui,
                "file-diff",
                Rect::from_min_size(open.min + Vec2::new(6.0, 0.0), Vec2::new(12.0, 24.0)),
                12.0,
                color,
            );
            if open_width > 24.0 {
                widgets::text_in(
                    ui,
                    Rect::from_min_max(open.min + Vec2::new(20.0, 0.0), open.max),
                    "Open diff",
                    font(12.0, Weight::Medium),
                    color,
                );
            }
            if response.on_hover_text("Open diff").clicked() {
                self.open_whole_diff(changes);
            }
        }
        if has_dirs {
            let toggle = Rect::from_min_size(
                Pos2::new(open.left() - 4.0 - 24.0, open.top()),
                Vec2::splat(24.0),
            );
            let icon = if all_expanded {
                "chevrons-down-up"
            } else {
                "chevrons-up-down"
            };
            let tip = if all_expanded {
                "Collapse all folders"
            } else {
                "Expand all folders"
            };
            if widgets::icon_button(
                ui,
                toggle,
                ("toggle-folders", turn_id),
                icon,
                12.0,
                theme::muted_foreground(),
                tip,
            )
            .clicked()
            {
                if all_expanded {
                    self.expansion.groups.remove(&expand_key);
                } else {
                    self.expansion.groups.insert(expand_key.clone());
                }
                // Per-folder overrides reset when the global state flips.
                let prefix = format!("dir:{turn_id}:");
                self.expansion.groups.retain(|k| !k.starts_with(&prefix));
                self.keep_scroll = true;
            }
        }

        // Tree rows.
        let mut y = header.bottom() + 8.0;
        for row in rows {
            let line = Rect::from_min_size(
                Pos2::new(rect.left() + 8.0, y),
                Vec2::new(width - 16.0, 28.0),
            );
            y += 28.0;
            // Several repositories can make the card many screens tall.
            if !ui.is_rect_visible(line) {
                continue;
            }
            if row.kind == RowKind::Note {
                widgets::text_in(
                    ui,
                    Rect::from_min_max(line.min + Vec2::new(38.0, 0.0), line.max),
                    &row.name,
                    font(11.0, Weight::Regular),
                    theme::muted_foreground(),
                );
                continue;
            }
            let response = ui.interact(
                line,
                ui.id().with(("tree-row", row.kind, &row.key)),
                Sense::click(),
            );
            if response.hovered() {
                ui.painter()
                    .rect_filled(line, CornerRadius::same(6), theme::overlay(0.024));
            }
            let mut x = line.left() + 8.0 + row.depth as f32 * 14.0;
            let icon_rect =
                |x: f32| Rect::from_min_size(Pos2::new(x, line.top()), Vec2::new(14.0, 28.0));
            if row.kind != RowKind::File {
                theme::paint_icon(
                    ui,
                    if row.expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    icon_rect(x),
                    14.0,
                    theme::alpha(theme::muted_foreground(), 0.7),
                );
                x += 22.0;
                theme::paint_icon(
                    ui,
                    match (row.kind, row.expanded) {
                        (RowKind::Folder, _) => "folder-git-2",
                        (_, true) => "folder",
                        (_, false) => "folder-closed",
                    },
                    icon_rect(x),
                    14.0,
                    theme::alpha(theme::muted_foreground(), 0.75),
                );
                x += 22.0;
                let color = if response.hovered() || row.kind == RowKind::Folder {
                    theme::alpha(theme::foreground(), 0.9)
                } else {
                    theme::alpha(theme::muted_foreground(), 0.9)
                };
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(x, line.top()),
                        Pos2::new(line.right() - 80.0, line.bottom()),
                    ),
                    &row.name,
                    theme::mono(11.0),
                    color,
                );
            } else {
                if row.spacer {
                    x += 22.0;
                }
                theme::paint_icon(
                    ui,
                    file_icon(&row.name),
                    icon_rect(x),
                    14.0,
                    theme::alpha(theme::muted_foreground(), 0.7),
                );
                x += 22.0;
                let color = if response.hovered() {
                    theme::foreground()
                } else {
                    theme::alpha(theme::foreground(), 0.85)
                };
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(x, line.top()),
                        Pos2::new(line.right() - 80.0, line.bottom()),
                    ),
                    &row.name,
                    theme::mono(12.0),
                    color,
                );
            }
            if row.stat != (0, 0) {
                // Two right-aligned 4ch columns, 8px apart.
                let right = line.right() - 8.0;
                let mono = theme::mono(10.0);
                let deletions = format!("-{}", compact_count(row.stat.1));
                let additions = format!("+{}", compact_count(row.stat.0));
                let del_width = widgets::text_width(ui, &deletions, mono.clone());
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(right - del_width, line.top()),
                        Pos2::new(right + 1.0, line.bottom()),
                    ),
                    &deletions,
                    mono.clone(),
                    theme::diff_deletion(),
                );
                let column = widgets::text_width(ui, "0000", mono.clone());
                let add_right = right - column - 8.0;
                let add_width = widgets::text_width(ui, &additions, mono.clone());
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(add_right - add_width, line.top()),
                        Pos2::new(add_right + 1.0, line.bottom()),
                    ),
                    &additions,
                    mono,
                    theme::diff_addition(),
                );
            }
            if response.clicked() {
                if row.kind == RowKind::File && offers_diff {
                    self.open_run_diff(changes, row.diff_path);
                } else if row.kind == RowKind::File {
                    self.open_markdown_file(row.diff_path.as_deref().unwrap_or(&row.name));
                } else {
                    if !self.expansion.groups.remove(&row.key) {
                        self.expansion.groups.insert(row.key);
                    }
                    self.keep_scroll = true;
                }
            }
        }

        if unlisted > 0 {
            let label = format!(
                "{unlisted} more file{} in the full diff",
                if unlisted == 1 { "" } else { "s" }
            );
            let label_width = widgets::text_width(ui, &label, font(12.0, Weight::Medium));
            let button = Rect::from_min_size(
                Pos2::new(rect.left() + 12.0, y + 8.0),
                Vec2::new((label_width + 14.0).min(width - 24.0), 24.0),
            );
            let (response, color) = ghost_button(ui, button, ("more-files", turn_id), &label);
            widgets::text_in(
                ui,
                Rect::from_min_max(button.min + Vec2::new(7.0, 0.0), button.max),
                &label,
                font(12.0, Weight::Medium),
                color,
            );
            if response.clicked() {
                self.open_whole_diff(changes);
            }
        }
    }

    /// `onOpenTurnDiff`: the run's diff, at one of its files.
    fn open_run_diff(&mut self, changes: &RunChanges, file: Option<String>) {
        self.open_diff(&changes.run_id, file);
        // `open_diff` takes the turn from the run's first checkpoint; a repository's has none.
        if let Some(thread) = self.selected.clone() {
            self.diff_scopes
                .insert(thread, DiffScope::Turn(changes.turn));
        }
    }

    /// The run's diff from its top, its first file selected in the tree.
    fn open_whole_diff(&mut self, changes: &RunChanges) {
        self.open_run_diff(changes, None);
        self.diff_tree_selected = changes
            .folders
            .iter()
            .find_map(|folder| Some((folder, folder.files.first()?)))
            .and_then(|(folder, file)| folder.diff_path(&file.path));
    }
}

/// `Button size="xs" variant="ghost-muted"`: its background; returns the color of its content.
fn ghost_button(
    ui: &Ui,
    rect: Rect,
    id: impl egui::AsIdSalt,
    label: &str,
) -> (Response, egui::Color32) {
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if !response.hovered() {
        return (response, theme::muted_foreground());
    }
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), theme::accent());
    (response, theme::foreground())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RowKind {
    /// The thread's folder or a repository, over its files.
    Folder,
    /// Why a folder's files are not listed.
    Note,
    Directory,
    File,
}

/// One line of the card.
struct TreeRow {
    kind: RowKind,
    name: String,
    /// Tells the row from the others of its kind. A click on a folder or a directory adds it to
    /// `Expansion::groups` or takes it out: the row is then not in its first state.
    key: String,
    /// The name of a file in the run's diff.
    diff_path: Option<String>,
    depth: usize,
    expanded: bool,
    spacer: bool,
    stat: (u64, u64),
}

fn has_directories(folder: &FolderChanges) -> bool {
    folder.files.iter().any(|f| f.path.contains(['/', '\\']))
}

/// The card's lines under its header: one tree, or one under each folder's name once the run
/// changed a repository (`ChangedFilesGroupSection`).
fn card_rows(
    changes: &RunChanges,
    project: &str,
    all_expanded: bool,
    toggled: &BTreeSet<String>,
) -> Vec<TreeRow> {
    let run = &changes.run_id;
    let grouped = changes.folders.iter().any(|f| f.repository.is_some());
    let mut rows = Vec::new();
    for folder in &changes.folders {
        let repository = folder.repository.as_ref();
        if grouped {
            let key = format!("folder:{run}:{}", repository.map_or("", |r| &r.path));
            let expanded = !toggled.contains(&key);
            rows.push(TreeRow {
                kind: RowKind::Folder,
                name: repository.map_or(project, |r| &r.name).to_owned(),
                key,
                diff_path: None,
                depth: 0,
                expanded,
                spacer: false,
                stat: (folder.totals.additions, folder.totals.deletions),
            });
            if !expanded {
                continue;
            }
        }
        if repository.is_some_and(|r| r.baseline_missing) {
            rows.push(TreeRow {
                kind: RowKind::Note,
                name: "This turn's changes in this repository cannot be listed.".into(),
                key: String::new(),
                diff_path: None,
                depth: 1,
                expanded: false,
                spacer: false,
                stat: (0, 0),
            });
            continue;
        }
        let tree = FolderTree {
            folder,
            // The header's toggle clears every key that starts with `dir:{run}:`.
            keys: match repository {
                Some(repository) => format!("dir:{run}:{}\0", repository.path),
                None => format!("dir:{run}:"),
            },
            all_expanded,
            toggled,
            has_dirs: has_directories(folder),
        };
        tree.flatten(&build_tree(&folder.files), usize::from(grouped), &mut rows);
    }
    rows
}

/// One folder's files on their way to rows.
struct FolderTree<'a> {
    folder: &'a FolderChanges,
    /// What precedes a path in its row's key.
    keys: String,
    all_expanded: bool,
    toggled: &'a BTreeSet<String>,
    has_dirs: bool,
}

impl FolderTree<'_> {
    fn flatten(&self, nodes: &[Node], depth: usize, rows: &mut Vec<TreeRow>) {
        for node in nodes {
            match node {
                Node::Directory {
                    name,
                    path,
                    stat,
                    children,
                } => {
                    let key = format!("{}{path}", self.keys);
                    let expanded = self.all_expanded != self.toggled.contains(&key);
                    rows.push(TreeRow {
                        kind: RowKind::Directory,
                        name: name.clone(),
                        key,
                        diff_path: None,
                        depth,
                        expanded,
                        spacer: false,
                        stat: *stat,
                    });
                    if expanded {
                        self.flatten(children, depth + 1, rows);
                    }
                }
                Node::File { name, path, stat } => rows.push(TreeRow {
                    kind: RowKind::File,
                    name: name.clone(),
                    key: format!("{}{path}", self.keys),
                    diff_path: self.folder.diff_path(path),
                    depth,
                    expanded: false,
                    spacer: self.has_dirs || depth > 0,
                    stat: *stat,
                }),
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use eframe::egui;
    use egui_kittest::Harness;
    use serde_json::{Value, json};

    use super::*;
    use crate::timeline::Repository;

    const AT: &str = "2026-10-01T00:00:00.000Z";

    /// The app on thread `a` of the project "Shop", `projection`'s fields laid over an empty one.
    pub(crate) fn open_thread(projection: Value) -> Harness<'static, App> {
        let mut harness = crate::app::offline_harness();
        harness.set_size(egui::vec2(1440.0, 900.0));
        let app = harness.state_mut();
        let config = json!({"type": "snapshot", "config": {"providers": [], "settings": {}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Shop", "workspaceRoot": "/work/shop"}],
            "threads": [{"id": "a", "projectId": "p", "title": "T", "createdAt": AT,
                "updatedAt": AT, "worktreePath": projection["thread"]["worktreePath"],
                "modelSelection": {"instanceId": "codex", "model": "gpt"}}]}});
        app.load_offline(&config, &shell).unwrap();
        app.select_thread(Some("a".into()));
        let mut detail = json!({"thread": {}, "runs": [], "checkpointScopes": [],
            "checkpoints": [], "messages": [], "visibleTurnItems": [], "updatedAt": AT});
        for (field, value) in projection.as_object().unwrap() {
            detail[field] = value.clone();
        }
        detail["thread"]["id"] = json!("a");
        detail["thread"]["projectId"] = json!("p");
        app.load_offline_thread(
            &json!({"kind": "snapshot", "snapshotSequence": 2, "projection": detail}),
        )
        .unwrap();
        harness.run_steps(3);
        harness
    }

    /// The texts drawn last frame, with where they were drawn.
    pub(crate) fn shown_texts(harness: &Harness<'static, App>) -> Vec<(String, Rect)> {
        let shapes = &harness.output().shapes;
        shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    /// Clicks the first text that reads `label`.
    pub(crate) fn click_text(harness: &mut Harness<'static, App>, label: &str) {
        let texts = shown_texts(harness);
        let Some((_, rect)) = texts.iter().find(|(text, _)| text == label) else {
            panic!("{label:?} is not drawn: {texts:?}");
        };
        let pos = rect.center();
        harness.event(egui::Event::PointerMoved(pos));
        harness.run_steps(1);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run_steps(2);
    }

    /// A thread whose only run, the third of its thread, ended with an answer.
    fn after_a_run(scopes: Value, checkpoints: Value) -> Harness<'static, App> {
        let item = json!({"id": "i", "threadId": "a", "runId": "r", "ordinal": 1,
            "status": "completed", "startedAt": AT, "updatedAt": AT, "type": "assistant_message",
            "messageId": "m", "text": "Done", "streaming": false});
        open_thread(json!({
            "runs": [{"id": "r", "threadId": "a", "ordinal": 3, "status": "completed"}],
            "messages": [{"id": "m", "runId": "r", "role": "assistant"}],
            "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": "a",
                "sourceItemId": "i", "item": item}],
            "checkpointScopes": scopes, "checkpoints": checkpoints}))
    }

    /// The run's checkpoint in a scope: as on the wire, only the thread's own has a turn.
    fn captured(scope: &str, status: &str, files: Value) -> Value {
        json!({"id": format!("{scope}-3"), "scopeId": scope, "runId": "r", "status": status,
            "ordinalWithinScope": 3, "appRunOrdinal": (scope == "root").then_some(3),
            "files": files, "capturedAt": AT})
    }

    fn changed(path: &str, additions: u64, deletions: u64) -> Value {
        json!({"path": path, "kind": "modified", "additions": additions, "deletions": deletions})
    }

    fn shop_scopes() -> Value {
        json!([{"id": "root", "kind": "root_run", "parentScopeId": null, "cwd": "/work/shop"},
            {"id": "web", "kind": "manual", "parentScopeId": "root", "cwd": "/work/shop/web",
                "label": "web-client", "repositoryPath": "/work/shop/web"},
            {"id": "api", "kind": "manual", "parentScopeId": "root", "cwd": "/work/shop/api",
                "label": "api-server", "repositoryPath": "/work/shop/api"}])
    }

    fn texts(harness: &Harness<'static, App>) -> Vec<String> {
        shown_texts(harness).into_iter().map(|(t, _)| t).collect()
    }

    /// Inventory 1.8: a project folder that holds repositories without being one.
    #[test]
    fn a_run_shows_each_repositorys_files_under_its_name() {
        let mut harness = after_a_run(
            shop_scopes(),
            json!([
                captured("web", "ready", json!([changed("main.ts", 1, 0)])),
                captured(
                    "api",
                    "ready",
                    json!([changed("main.rs", 4, 2), changed("b.rs", 1, 0)])
                ),
                captured("root", "missing", json!([])),
            ]),
        );
        let texts = texts(&harness);
        let at = |label: &str| {
            texts
                .iter()
                .position(|t| t == label)
                .unwrap_or_else(|| panic!("{label:?} is not drawn: {texts:?}"))
        };
        at("3 changed files");
        let order = ["api-server", "b.rs", "main.rs", "web-client", "main.ts"].map(at);
        assert!(order.is_sorted(), "{order:?} in {texts:?}");
        // A file opens the diff of its run, under the name the diff gives it.
        click_text(&mut harness, "main.ts");
        let app = harness.state();
        assert_eq!(app.diff_scopes.get("a"), Some(&DiffScope::Turn(3)));
        assert_eq!(app.diff_tree_selected.as_deref(), Some("web/main.ts"));
    }

    #[test]
    fn a_folder_folds_and_says_when_its_files_cannot_be_listed() {
        let mut before = captured("api", "missing", json!([]));
        before["id"] = json!("api-2");
        before["runId"] = json!(null);
        before["ordinalWithinScope"] = json!(2);
        let mut harness = after_a_run(
            shop_scopes(),
            json!([
                before,
                captured("api", "ready", json!([])),
                captured("web", "ready", json!([changed("src/main.ts", 1, 0)])),
                captured("root", "ready", json!([changed("README.md", 1, 0)])),
            ]),
        );
        let note = "This turn's changes in this repository cannot be listed.";
        let shown = |harness: &Harness<'static, App>, label: &str| {
            texts(harness).iter().filter(|t| *t == label).count()
        };
        for label in [
            "2 changed files",
            "README.md",
            "api-server",
            note,
            "web-client",
        ] {
            assert_eq!(shown(&harness, label), 1, "{label}");
        }
        click_text(&mut harness, "api-server");
        assert_eq!(shown(&harness, note), 0);
        assert_eq!(shown(&harness, "src"), 1, "the others stay as they were");
    }

    #[test]
    fn folders_have_names_only_beside_a_repository() {
        let own = FolderChanges {
            repository: None,
            files: vec![file("src/a.rs", 1, 0)],
            totals: Default::default(),
        };
        let lib = FolderChanges {
            repository: Some(Repository {
                name: "lib".into(),
                path: "/work/lib".into(),
                relative_path: Some("../lib".into()),
                baseline_missing: false,
            }),
            ..own.clone()
        };
        let rows = |folders: &[&FolderChanges], toggled: &[&str]| {
            let changes = RunChanges {
                run_id: "r".into(),
                turn: 1,
                folders: folders.iter().map(|f| (*f).clone()).collect(),
            };
            let toggled = toggled.iter().map(|key| (*key).to_owned()).collect();
            card_rows(&changes, "Shop", false, &toggled)
                .into_iter()
                .map(|row| format!("{}{}", " ".repeat(row.depth), row.name))
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(&[&own], &[]), ["src"]);
        assert_eq!(rows(&[&own], &["dir:r:src"]), ["src", " a.rs"]);
        assert_eq!(rows(&[&own, &lib], &[]), ["Shop", " src", "lib", " src"]);
        // The same directory in two folders opens in one.
        assert_eq!(
            rows(&[&own, &lib], &["dir:r:/work/lib\0src"]),
            ["Shop", " src", "lib", " src", "  a.rs"]
        );
        assert_eq!(rows(&[&own, &lib], &["folder:r:"]), ["Shop", "lib", " src"]);
    }

    /// Inventory 1.9: the server lists 200 files at most and says how many there are.
    #[test]
    fn a_cut_list_counts_every_file_and_says_what_it_leaves_out() {
        let mut cut = captured("root", "ready", json!([changed("a.rs", 1, 1)]));
        cut["filesTotal"] = json!({"count": 300, "additions": 900, "deletions": 30});
        let mut harness = after_a_run(json!([{"id": "root", "cwd": "/work/shop"}]), json!([cut]));
        let texts = texts(&harness);
        for label in [
            "300 changed files",
            "+900",
            "-30",
            "299 more files in the full diff",
        ] {
            assert!(
                texts.iter().any(|t| t == label),
                "{label:?} is not drawn: {texts:?}"
            );
        }
        click_text(&mut harness, "299 more files in the full diff");
        let app = harness.state();
        assert_eq!(app.diff_scopes.get("a"), Some(&DiffScope::Turn(3)));
    }

    fn file(path: &str, additions: u64, deletions: u64) -> CheckpointFile {
        CheckpointFile {
            path: path.into(),
            kind: "modified".into(),
            additions,
            deletions,
        }
    }

    #[test]
    fn single_directory_chains_are_compacted() {
        let tree = build_tree(&[file("src/ui/a.rs", 3, 1), file("src/ui/b.rs", 2, 0)]);
        let Node::Directory {
            name,
            stat,
            children,
            ..
        } = &tree[0]
        else {
            panic!("expected a directory");
        };
        assert_eq!(name, "src/ui");
        assert_eq!(*stat, (5, 1));
        assert_eq!(children.len(), 2);
    }

    #[test]
    fn counts_are_compacted_like_upstream() {
        assert_eq!(compact_count(999), "999");
        assert_eq!(compact_count(1_500), "1.5k");
        assert_eq!(compact_count(12_400), "12k");
        assert_eq!(compact_count(2_000_000), "2m");
    }
}
