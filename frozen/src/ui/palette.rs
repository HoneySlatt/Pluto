//! Command palette (`CommandPalette.tsx`, `CommandPalette.logic.ts`): root
//! actions and recent threads, "New thread in…", "Add project" (see
//! `projects`), the "Go to file" mode (`files/ProjectFilePicker.tsx`), and
//! project content search (see `content_search`).
use eframe::egui::{
    self, Color32, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::notifications::{Status, status};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::mpsc::Receiver;
use zeroize::{Zeroize, Zeroizing};

use crate::app::App;
use crate::model::{Project, Thread};
use crate::theme::{self, Weight, font};
use crate::ui::secret_field::forget_typing;
use crate::ui::thread_search::{self, Seeker};
use crate::ui::{pickers, project_icon, widgets};

mod projects;

pub use projects::Source;

pub(crate) const WIDTH: f32 = 576.0;
pub(crate) const TOP: f32 = 90.0;
const SEARCH: f32 = 53.0; // 7px padding + 36px row + 10px, measured
const FOOTER: f32 = 40.0;
const GROUP: f32 = 28.0;
const ROW: f32 = 32.0;
const ROW_TALL: f32 = 50.0;
const ROW_DESCRIBED: f32 = 48.0;
pub(crate) const LIST_MAX: f32 = 319.0;
pub(crate) fn surface() -> Color32 {
    theme::shade(12)
}

#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Root,
    NewThreadIn,
    AddProject,
    /// A project made from its name.
    NewProject,
    /// A folder of the server to add.
    Browse,
    /// The repository to clone, then where it goes.
    Repository(Source),
    CloneInto,
    /// The folder where a thread goes, a mode of its own.
    ThreadFolder,
    /// A folder that goes into a project beside its own, a mode of its own.
    ProjectFolder,
    /// The file picker, a mode of its own: Esc closes it.
    Files,
    /// Project content search, also a mode of its own.
    Content,
    /// The project icon file picker (`ProjectFaviconPickerDialog.tsx`) for
    /// a project id: image files only, Esc closes it.
    Favicon(String),
}

/// The native chooser's answer: (project id, chosen path), `None` on cancel,
/// or why the path cannot be used.
type PickedFavicon = Result<Option<(String, String)>, String>;

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub stack: Vec<View>,
    pub highlight: usize,
    pub focus: bool,
    /// The browse view shows a highlight only after arrow-key navigation.
    pub keyboard_moved: bool,
    /// The native image chooser opened from the favicon picker, while it is
    /// open: the chosen file, `None` on cancel, or why it could not open.
    picking_favicon: Option<Receiver<PickedFavicon>>,
    /// Threads whose messages match the query.
    matches: thread_search::Found,
    adding: projects::Adding,
}

impl Drop for PaletteState {
    /// The address of a repository may hold a password.
    fn drop(&mut self) {
        self.query.zeroize();
    }
}

impl PaletteState {
    fn view(&self) -> View {
        self.stack.last().cloned().unwrap_or(View::Root)
    }

    /// Modes replace the palette rather than nest in it: no back button.
    fn in_mode(&self) -> bool {
        matches!(self.view(), View::Files | View::Content | View::Favicon(_))
    }

    /// Whether the view shown came from another one of the palette.
    fn in_submenu(&self) -> bool {
        let alone = matches!(self.view(), View::ThreadFolder | View::ProjectFolder);
        !self.stack.is_empty() && !self.in_mode() && !alone
    }
}

#[derive(Clone)]
enum Icon {
    Lucide(&'static str),
    Project(Box<Project>),
    Brand(&'static str, Color32),
    /// A pierre file-type icon for the path.
    File(String),
}

#[derive(Clone)]
enum Action {
    NewThreadIn(String),
    Push(View),
    OpenThread(String),
    /// A thread at the message that a search found in it.
    OpenFound {
        thread: String,
        message: String,
        query: String,
    },
    BrowseInto(String),
    /// The button of the step on screen (see `projects`).
    Submit,
    OpenFile(String),
    /// Sets the project's favicon path: (project id, path).
    SetFavicon(String, String),
    OpenSetting(usize, String),
    /// Something done or asked where the user is.
    Call(fn(&mut App)),
    /// A page, a thread or a panel, which the settings would hide.
    Open(fn(&mut App)),
    ProjectSettings(String),
}

/// Subtitle data of a thread row.
#[derive(Clone)]
struct ThreadMeta {
    project: Option<Project>,
    branch: Option<String>,
    provider: Option<(&'static str, Color32)>,
}

#[derive(Clone)]
pub(crate) struct Item {
    icon: Icon,
    title: String,
    bold: Option<String>,
    subtitle: Option<String>,
    thread: Option<ThreadMeta>,
    shortcut: Option<Cow<'static, str>>,
    submenu: bool,
    pub(crate) status: Option<(&'static str, Color32)>,
    pub(crate) time: Option<String>,
    badge: Option<&'static str>,
    terms: Vec<String>,
    /// The normalized query whose subsequence is emphasized (file rows).
    fuzzy: Option<String>,
    /// Sorts after every other match (keybinding settings).
    secondary: bool,
    /// The thread's message that matches the query (`threadContentMatch`).
    excerpt: Option<thread_search::Match>,
    action: Action,
}

impl Item {
    fn new(icon: &'static str, title: &str, action: Action) -> Self {
        Self {
            icon: Icon::Lucide(icon),
            title: title.into(),
            bold: None,
            subtitle: None,
            thread: None,
            shortcut: None,
            submenu: false,
            status: None,
            time: None,
            badge: None,
            terms: vec![title.to_lowercase()],
            fuzzy: None,
            secondary: false,
            excerpt: None,
            action,
        }
    }

    pub(crate) fn height(&self) -> f32 {
        if self.thread.is_some() && self.excerpt.is_some() {
            ROW_TALL + 16.0
        } else if self.thread.is_some() {
            ROW_TALL
        } else if self.subtitle.is_some() {
            ROW_DESCRIBED
        } else {
            ROW
        }
    }
}

struct Group {
    label: String,
    items: Vec<Item>,
}

/// Directory listing results, keyed by the requested partial path.
pub enum Browse {
    Loading,
    Loaded {
        parent: String,
        entries: Vec<(String, String)>,
    },
    /// No such folder.
    Missing,
    /// A file, or another entry that holds none.
    NotFolder,
    Failed(String),
}

impl Browse {
    pub fn from_result(result: Result<Value, String>) -> Self {
        match result {
            Ok(value) if value["parentPath"].as_str().is_none_or(str::is_empty) => {
                Browse::Failed(crate::ui::project_requests::UNREADABLE.to_owned())
            }
            Ok(value) => Browse::Loaded {
                parent: value["parentPath"].as_str().unwrap_or_default().to_owned(),
                entries: value["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| {
                        Some((
                            e["name"].as_str()?.to_owned(),
                            e["fullPath"].as_str()?.to_owned(),
                        ))
                    })
                    .collect(),
            },
            Err(message) => Browse::Failed(message),
        }
    }
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
}

impl App {
    pub(crate) fn toggle_palette(&mut self, view: View) {
        if self.palette.open && self.palette.view() == view {
            self.palette = PaletteState::default();
            return;
        }
        self.content_search.reset();
        self.palette = PaletteState::default();
        self.palette.open = true;
        self.palette.focus = true;
        if view != View::Root {
            let query = self.prepare_project_view(&view);
            self.palette.enter(view, query);
        }
    }

    /// `resolveThreadStatusPill`, for what goes on.
    fn status_badge(thread: &Thread) -> Option<(&'static str, Color32)> {
        match status(thread) {
            Status::Approval => Some(("Pending Approval", theme::warning_foreground())),
            Status::Input => Some(("Awaiting Input", theme::INDIGO_300)),
            Status::Working => Some(("Working", theme::SKY_400)),
            Status::Waiting => Some(("Waiting", theme::muted_foreground())),
            Status::Failed | Status::Limited | Status::Ready => None,
        }
    }

    /// The threads of this mode that the sidebar lists, the last used first.
    pub(crate) fn threads_by_use(&self) -> Vec<&Thread> {
        let hidden = self.tag_hidden_threads();
        let mut threads: Vec<&Thread> = self
            .state
            .threads
            .iter()
            .filter(|t| t.archived_at.is_none() && t.is_listed() && self.in_mode(t))
            .filter(|t| !hidden.contains(t.id.as_str()))
            .map(std::sync::Arc::as_ref)
            .collect();
        threads.sort_by(|a, b| {
            let at = |t: &Thread| {
                t.latest_user_message_at
                    .clone()
                    .unwrap_or(t.updated_at.clone())
            };
            at(b).cmp(&at(a))
        });
        threads
    }

    pub(crate) fn thread_item(&self, thread: &Thread) -> Item {
        let project = self.state.project(&thread.project_id);
        let mut item = Item::new(
            "message-square",
            &thread.title,
            Action::OpenThread(thread.id.clone()),
        );
        item.thread = Some(ThreadMeta {
            project: project.cloned(),
            branch: thread.branch.clone(),
            provider: self
                .provider_driver(&thread.model_selection.instance_id)
                .and_then(|driver| pickers::provider_icon(&driver)),
        });
        item.status = Self::status_badge(thread);
        item.time = Some(relative_ago(
            thread
                .latest_user_message_at
                .as_deref()
                .unwrap_or(&thread.updated_at),
            self.now,
        ));
        item
    }

    fn thread_items(&self, limit: Option<usize>) -> Vec<Item> {
        let query = self.palette.query.trim();
        let matches: std::collections::HashMap<&str, &thread_search::Match> = {
            let found = self.palette.matches.iter();
            found.map(|(id, found)| (id.as_str(), found)).collect()
        };
        self.threads_by_use()
            .into_iter()
            .take(limit.unwrap_or(usize::MAX))
            .map(|thread| {
                let project = self.state.project(&thread.project_id);
                let mut item = self.thread_item(thread);
                item.terms.extend(project.map(|p| normalize(&p.title)));
                item.terms.extend(thread.branch.as_deref().map(normalize));
                if let Some(&found) = matches.get(thread.id.as_str()) {
                    // The server's rule found it, whatever words the excerpt shows.
                    item.terms.push(normalize(query));
                    item.excerpt = Some(found.clone());
                    if let Some(message) = &found.message_id
                        && !thread_search::named(&thread.title, query)
                    {
                        item.action = Action::OpenFound {
                            thread: thread.id.clone(),
                            message: message.clone(),
                            query: query.to_owned(),
                        };
                    }
                }
                item.terms.push(thread.id.clone());
                item
            })
            .collect()
    }

    /// The parts of the window (`action:workspace-focus`), then what a key does in the thread
    /// behind the palette, the one that has the keys. T3 gives those keys no entry here.
    fn places_to_go(&mut self) -> Vec<Item> {
        let mut places = vec![
            (
                "workspace.focusNext",
                Item::new(
                    "monitor",
                    "Focus Next Workspace Area",
                    Action::Call(|app| app.go_round_after_palette(true)),
                ),
                ["accessibility", "navigation", "focus", "f6"].as_slice(),
            ),
            (
                "workspace.focusPrevious",
                Item::new(
                    "monitor",
                    "Focus Previous Workspace Area",
                    Action::Call(|app| app.go_round_after_palette(false)),
                ),
                ["accessibility", "navigation", "focus", "f6"].as_slice(),
            ),
        ];
        let in_sight = self.selected.is_some()
            && self.page.is_none()
            && self.settings_page.is_none()
            && self.active_thread_in_sight();
        if in_sight {
            let previous = Action::Call(|app| {
                app.in_active_pane(|app| app.go_to_turn(false));
            });
            let next = Action::Call(|app| {
                app.in_active_pane(|app| app.go_to_turn(true));
            });
            let terms = ["turn", "message", "prompt", "scroll"].as_slice();
            places.push((
                "thread.previousTurn",
                Item::new("arrow-up", "Go to previous turn", previous),
                terms,
            ));
            places.push((
                "thread.nextTurn",
                Item::new("arrow-down", "Go to next turn", next),
                terms,
            ));
        }
        if in_sight && self.in_active_pane(|app| app.can_cite()) == Some(true) {
            let cite = Action::Call(|app| {
                app.in_active_pane(App::ask_to_cite);
            });
            places.push((
                "chat.citeSelection",
                Item::new("quote", "Cite selection", cite),
                ["cite", "quote", "selection"].as_slice(),
            ));
        }
        let bindings = &self.state.config["keybindings"];
        let label =
            |command: &str| crate::ui::shortcuts::effective_shortcut_label(bindings, command, &[]);
        let named = places.into_iter().map(|(command, mut item, terms)| {
            item.terms
                .extend(terms.iter().map(|term| (*term).to_owned()));
            item.shortcut = label(command).map(Cow::from);
            item
        });
        named.collect()
    }

    /// The visible groups, and the message shown when there are none.
    fn palette_groups(&mut self) -> (Vec<Group>, Option<String>) {
        let query = Zeroizing::new(self.palette.query.trim().to_owned());
        let view = self.palette.view();
        let mut searchable = false;
        let mut empty = None;
        let groups = match view {
            View::Root => {
                let current = self
                    .current_thread()
                    .and_then(|t| self.state.project(&t.project_id).cloned())
                    .or_else(|| self.draft_project());
                let mut actions = Vec::new();
                if let Some(project) = &current {
                    let mut item = Item::new(
                        "square-pen",
                        "New thread in ",
                        Action::NewThreadIn(project.id.clone()),
                    );
                    item.bold = Some(project.title.clone());
                    item.shortcut = Some("Ctrl+Shift+O".into());
                    item.terms.push(normalize(&project.title));
                    actions.push(item);
                }
                let mut submenu = Item::new(
                    "square-pen",
                    "New thread in...",
                    Action::Push(View::NewThreadIn),
                );
                submenu.submenu = true;
                actions.push(submenu);
                if self.scratch_root().is_some() {
                    let mut scratch = Item::new(
                        "message-square-dashed",
                        "New thread without a project",
                        Action::Open(App::start_scratch_thread),
                    );
                    scratch.shortcut = Some("Ctrl+Alt+N".into());
                    actions.push(scratch);
                }
                if self.can_restart_session() {
                    let mut restart = Item::new(
                        "rotate-ccw",
                        "Restart agent session",
                        Action::Call(App::restart_session),
                    );
                    let terms = [
                        "restart", "reset", "reload", "agent", "session", "skills", "plugins",
                        "mcp",
                    ];
                    restart.terms.extend(terms.map(str::to_owned));
                    actions.push(restart);
                }
                let mut file = Item::new("file-search", "Go to file", Action::Push(View::Files));
                file.shortcut = Some("Ctrl+P".into());
                actions.push(file);
                let mut search = Item::new(
                    "text-search",
                    "Search project contents",
                    Action::Push(View::Content),
                );
                search.shortcut = Some("Ctrl+Shift+F".into());
                actions.push(search);
                if self.browser_open() {
                    let mut find = Item::new(
                        "text-search",
                        "Find on page in browser",
                        Action::Open(|app| {
                            app.uncover_thread();
                            app.find_on_page();
                        }),
                    );
                    find.terms.extend(
                        ["find", "search", "browser", "preview", "page"].map(str::to_owned),
                    );
                    let bindings = &self.state.config["keybindings"];
                    let focused = [("previewFocus", true)];
                    let key = crate::ui::shortcuts::effective_shortcut_label;
                    find.shortcut = key(bindings, "preview.find", &focused).map(Cow::from);
                    actions.push(find);
                }
                // `Copy prompt link` from the composer's draft, with the
                // project's GitHub repository and the model when it has one.
                if crate::ui::prompt_links::prompt_link_for(&self.composer).is_some() {
                    actions.push(Item::new(
                        "link",
                        "Copy prompt link",
                        Action::Call(App::copy_prompt_link),
                    ));
                    if self.current_github_repo().is_some() {
                        actions.push(Item::new(
                            "link",
                            "Copy prompt link with repo and model",
                            Action::Call(App::copy_prompt_link_with_repo),
                        ));
                    }
                }
                // `threadPullRequestLinkMode` other than unsupported.
                if self.selected.is_some() && self.links_pull_requests() && self.offers_code_tools()
                {
                    let mut link = Item::new(
                        "link-2",
                        "Link pull request to thread",
                        Action::Call(App::open_link_pull_request_dialog),
                    );
                    link.terms = ["link", "pull request", "pr", "attach", "stack"]
                        .iter()
                        .map(|t| (*t).to_owned())
                        .chain([link.title.to_lowercase()])
                        .collect();
                    actions.push(link);
                    if self.linked_pull_request_count() > 0 {
                        let mut show = Item::new(
                            "link-2",
                            "Show linked pull requests",
                            Action::Open(App::go_to_linked_pull_requests),
                        );
                        show.terms = ["pull requests", "linked", "stack", "prs"]
                            .iter()
                            .map(|t| (*t).to_owned())
                            .chain([show.title.to_lowercase()])
                            .collect();
                        actions.push(show);
                    }
                }
                if self.new_projects_root().is_some() {
                    actions.push(Item::new(
                        "folder-git-2",
                        "New project",
                        Action::Push(View::NewProject),
                    ));
                }
                actions.push(Item::new(
                    "folder-plus",
                    "Add project",
                    Action::Push(View::AddProject),
                ));
                actions.push(Item::new(
                    "git-pull-request-arrow",
                    "Open pull requests",
                    Action::Open(App::open_pull_requests),
                ));
                let open = Action::Open(App::open_issues);
                let mut issues = Item::new("circle-dot", "Open issues", open);
                let terms = ["open issues", "bugs", "tracker", "github", "triage"];
                issues.terms = terms.map(str::to_owned).to_vec();
                actions.push(issues);
                if self.writes_issues() {
                    let write = Action::Call(App::new_issue);
                    let mut new = Item::new("plus", "New issue", write);
                    let terms = ["new issue", "create issue", "report", "bug", "tracker"];
                    new.terms = terms.map(str::to_owned).to_vec();
                    actions.push(new);
                }
                if self.linked_issue_count() > 0 && self.offers_code_tools() {
                    let show = Action::Open(App::go_to_linked_pull_requests);
                    let mut linked = Item::new("link-2", "Show linked issues", show);
                    let terms = ["show linked issues", "issues", "tracker"];
                    linked.terms = terms.map(str::to_owned).to_vec();
                    actions.push(linked);
                }
                if self.has_workflows() {
                    let open = Action::Open(App::open_workflows);
                    let mut workflows = Item::new("workflow", "Open workflows", open);
                    let terms = [
                        "open workflows",
                        "runs",
                        "automation",
                        "definitions",
                        "schedule",
                    ];
                    workflows.terms = terms.map(str::to_owned).to_vec();
                    actions.push(workflows);
                }
                // Pluto: a design session (`crate::ui::design_home`).
                actions.push(Item::new(
                    "palette",
                    "New design",
                    Action::Open(App::open_design_home),
                ));
                let mut usage = Item::new(
                    "chart-no-axes-column",
                    "Open usage",
                    Action::Open(App::open_usage),
                );
                usage.shortcut = Some("Ctrl+U".into());
                actions.push(usage);
                actions.extend(self.places_to_go());
                actions.push(Item::new(
                    "settings",
                    "Open settings",
                    Action::Call(App::open_settings),
                ));
                if let Some(project) = &current {
                    let mut settings = Item::new(
                        "folder",
                        "Project settings",
                        Action::ProjectSettings(project.id.clone()),
                    );
                    settings.subtitle = Some(project.title.clone());
                    actions.push(settings);
                }
                searchable = true;
                if query.is_empty() {
                    vec![
                        Group {
                            label: "Actions".into(),
                            items: actions,
                        },
                        Group {
                            label: "Recent Threads".into(),
                            items: self.thread_items(Some(12)),
                        },
                    ]
                } else {
                    let projects = self
                        .pickable_projects()
                        .into_iter()
                        .filter(|p| !self.is_chats(p))
                        .map(|p| {
                            let mut item =
                                Item::new("folder", &p.title, Action::NewThreadIn(p.id.clone()));
                            item.icon = Icon::Project(Box::new(p.clone()));
                            item.subtitle = Some(format!("Local · {}", p.workspace_root));
                            item.terms.push(normalize(&p.workspace_root));
                            item
                        })
                        .collect();
                    vec![
                        Group {
                            label: "Actions".into(),
                            items: actions,
                        },
                        Group {
                            label: "Projects".into(),
                            items: projects,
                        },
                        Group {
                            label: "Settings".into(),
                            items: self
                                .search_settings(&query)
                                .into_iter()
                                .map(|found| {
                                    let section = crate::ui::settings::PAGES[found.page].0;
                                    let mut item = Item::new(
                                        "settings",
                                        &found.title,
                                        Action::OpenSetting(found.page, found.target),
                                    );
                                    item.subtitle = Some(format!("Settings · {section}"));
                                    item.terms.extend(found.fields);
                                    item.secondary = found.secondary;
                                    item
                                })
                                .collect(),
                        },
                        Group {
                            label: "Threads".into(),
                            items: self.thread_items(None),
                        },
                    ]
                }
            }
            View::NewThreadIn => {
                searchable = true;
                // The Scratch project shows once, as "No project" at the end.
                let mut items: Vec<Item> = self
                    .pickable_projects()
                    .into_iter()
                    .filter(|p| !self.is_scratch(p) && !self.is_chats(p))
                    .map(|p| {
                        let mut item =
                            Item::new("folder", &p.title, Action::NewThreadIn(p.id.clone()));
                        item.icon = Icon::Project(Box::new(p.clone()));
                        item.subtitle = Some(format!("Local · {}", p.workspace_root));
                        item
                    })
                    .collect();
                if self.scratch_root().is_some() {
                    let mut scratch = Item::new(
                        "message-square-dashed",
                        "No project",
                        Action::Open(App::start_scratch_thread),
                    );
                    scratch.shortcut = Some("Ctrl+Alt+N".into());
                    items.push(scratch);
                }
                vec![Group {
                    label: "Projects".into(),
                    items,
                }]
            }
            View::AddProject => {
                searchable = true;
                vec![Group {
                    label: "Sources".into(),
                    items: self.project_sources(),
                }]
            }
            View::NewProject => {
                let sources = Action::Push(View::AddProject);
                let mut existing = Item::new("folder-plus", "Add existing project", sources);
                existing.subtitle = Some("Open a folder or clone a repository".into());
                existing.submenu = true;
                vec![Group {
                    label: "Existing".into(),
                    items: vec![existing],
                }]
            }
            View::Repository(source) => {
                empty = Some(source.hint().to_owned());
                Vec::new()
            }
            View::Browse | View::CloneInto | View::ThreadFolder | View::ProjectFolder => {
                let label = match view {
                    View::CloneInto => "Select where to clone",
                    _ => "Directories",
                };
                empty = self.no_folder();
                vec![Group {
                    label: label.into(),
                    items: self.folder_rows(),
                }]
            }
            View::Content => Vec::new(),
            View::Favicon(project_id) => {
                let target = self
                    .state
                    .project(&project_id)
                    .map(|p| (p.workspace_root.clone(), p.title.clone()));
                let searching = !query.trim().is_empty();
                match target {
                    None => Vec::new(),
                    Some((cwd, project)) => match self.search_files(&cwd, &query, true) {
                        None => {
                            empty = Some(if searching {
                                "Searching project files…".to_owned()
                            } else {
                                "Indexing project files…".to_owned()
                            });
                            Vec::new()
                        }
                        Some(Err(error)) => {
                            empty = Some(error);
                            Vec::new()
                        }
                        Some(Ok(paths)) => {
                            if paths.is_empty() {
                                empty = Some(if searching {
                                    "No matching image files.".to_owned()
                                } else {
                                    "No image files found.".to_owned()
                                });
                            }
                            let fuzzy = fuzzy_query(&query);
                            let items = paths
                                .into_iter()
                                .map(|path| {
                                    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                                    let action =
                                        Action::SetFavicon(project_id.clone(), path.clone());
                                    let mut item = Item::new("file", &name, action);
                                    item.icon = Icon::File(path.clone());
                                    item.subtitle = Some(path);
                                    item.fuzzy = (!fuzzy.is_empty()).then(|| fuzzy.clone());
                                    item
                                })
                                .collect();
                            vec![Group {
                                label: project,
                                items,
                            }]
                        }
                    },
                }
            }
            View::Files => {
                // `useActiveProjectTarget`; drafts have no right panel here yet.
                let target = self.current_thread().and_then(|thread| {
                    let project = self.state.project(&thread.project_id)?.title.clone();
                    Some((self.workspace_cwd()?, project))
                });
                let searching = !query.is_empty();
                match target {
                    None => {
                        empty = Some("Open a project to search its files.".to_owned());
                        Vec::new()
                    }
                    Some((cwd, project)) => match self.search_files(&cwd, &query, false) {
                        None => {
                            empty = Some(if searching {
                                "Searching workspace files…".to_owned()
                            } else {
                                "Indexing workspace files…".to_owned()
                            });
                            Vec::new()
                        }
                        Some(Err(error)) => {
                            empty = Some(error);
                            Vec::new()
                        }
                        Some(Ok(paths)) => {
                            if paths.is_empty() {
                                empty = Some(if searching {
                                    "No matching files.".to_owned()
                                } else {
                                    "No files found.".to_owned()
                                });
                            }
                            let fuzzy = fuzzy_query(&query);
                            let items = paths
                                .into_iter()
                                .map(|path| {
                                    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                                    let mut item =
                                        Item::new("file", &name, Action::OpenFile(path.clone()));
                                    item.icon = Icon::File(path.clone());
                                    item.subtitle = Some(path);
                                    item.fuzzy = (!fuzzy.is_empty()).then(|| fuzzy.clone());
                                    item
                                })
                                .collect();
                            vec![Group {
                                label: project,
                                items,
                            }]
                        }
                    },
                }
            }
        };
        if query.is_empty() || !searchable {
            return (
                groups.into_iter().filter(|g| !g.items.is_empty()).collect(),
                empty,
            );
        }
        let tokens: Vec<String> = normalize(&query)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let phrase = tokens.join(" ");
        let filtered = groups
            .into_iter()
            .map(|group| {
                let mut items: Vec<Item> = group
                    .items
                    .into_iter()
                    .filter(|item| {
                        let haystack = item.terms.join(" ");
                        tokens.iter().all(|t| haystack.contains(t.as_str()))
                    })
                    .collect();
                items.sort_by_key(|item| (item.secondary, -match_rank(item, &phrase, &tokens)));
                Group {
                    label: group.label,
                    items,
                }
            })
            .filter(|g| !g.items.is_empty())
            .collect();
        (filtered, empty)
    }

    /// Global shortcuts that open the palette or start threads.
    pub(crate) fn palette_shortcuts(&mut self, ui: &Ui) {
        self.run_shortcuts(ui);
    }

    pub(crate) fn command_palette(&mut self, ui: &mut Ui, screen: Rect) {
        if !self.palette.open {
            return;
        }
        if let Some(picked) = &self.palette.picking_favicon
            && let Ok(picked) = picked.try_recv()
        {
            self.palette.picking_favicon = None;
            match picked {
                Ok(Some((project_id, path))) => {
                    self.run_palette_action(Action::SetFavicon(project_id, path));
                    return;
                }
                Ok(None) => {}
                Err(error) => self.notify(
                    crate::ui::toasts::Kind::Error,
                    format!("Could not open image picker: {error}"),
                ),
            }
        }
        // The root view also finds threads by their messages.
        let query = if self.palette.view() == View::Root && !self.palette.query.starts_with('>') {
            self.palette.query.clone()
        } else {
            String::new()
        };
        let found = self.thread_search(ui.ctx(), Seeker::Palette, &query);
        self.palette.matches = found.unwrap_or_default();
        let (groups, empty) = self.palette_groups();
        let rows: Vec<&Item> = groups.iter().flat_map(|g| g.items.iter()).collect();
        let count = rows.len();
        self.palette.highlight = self.palette.highlight.min(count.saturating_sub(1));
        let step = self.project_step(&self.palette.view());

        // Keyboard navigation.
        let folders = matches!(
            self.palette.view(),
            View::Browse | View::CloneInto | View::ThreadFolder | View::ProjectFolder
        );
        let shown = (
            self.palette.stack.len(),
            // Walking into a folder is a step too.
            folders.then_some(&self.palette.query),
            self.palette.waits(),
        );
        widgets::fresh_answers(ui.ctx(), egui::Id::new("palette-keys"), shown);
        let (submit, tab, up, down, enter, escape, backspace) = ui.input_mut(|i| {
            (
                step.is_some() && i.consume_key(Modifiers::COMMAND, Key::Enter),
                folders && i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
                // Held to empty the field, it does not leave the view as well.
                i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: Key::Backspace,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                }),
            )
        });
        // A cleared highlight (after typing or entering a submenu): the
        // first ArrowDown lands on the first row.
        let cleared = !self.palette.keyboard_moved;
        if (up || down) && count > 0 {
            self.palette.keyboard_moved = true;
        }
        if down && count > 0 {
            self.palette.highlight = if cleared {
                0
            } else {
                (self.palette.highlight + 1) % count
            };
        }
        if up && count > 0 {
            self.palette.highlight = (self.palette.highlight + count - 1) % count;
        }
        let mut run: Option<Action> = None;
        if submit || enter && step.is_some() && !self.palette.keyboard_moved {
            run = Some(Action::Submit);
        } else if enter && let Some(item) = rows.get(self.palette.highlight) {
            run = Some(item.action.clone());
        } else if tab {
            run = self.completion(&rows);
        }
        let in_submenu = self.palette.in_submenu();
        // Escape in a mode (files, content) goes back to the commands
        // (`toggleMode("command")`); otherwise it closes.
        if escape && self.palette.in_mode() {
            self.palette.stack.clear();
            self.palette.query.clear();
            self.palette.highlight = 0;
            self.palette.keyboard_moved = false;
            self.palette.focus = true;
            return;
        }
        if escape {
            self.palette = PaletteState::default();
            return;
        }
        let mut back = backspace && in_submenu && self.palette.query.is_empty();

        let width = WIDTH.min(screen.width() - 16.0);
        let notes = step.as_ref().map(|step| lay_out_notes(ui, step, width));
        let notes = notes.unwrap_or_default();
        let notes_height: f32 = notes.iter().map(|line| line.size().y + 4.0).sum();
        let list_height: f32 = groups
            .iter()
            .map(|g| GROUP + g.items.iter().map(Item::height).sum::<f32>())
            .sum::<f32>()
            .min(LIST_MAX);
        // The empty state (`py-10` around one `text-sm` line), as measured.
        let list_height = if groups.is_empty() && empty.is_some() {
            88.0
        } else {
            list_height
        };
        let view_is_files = matches!(self.palette.view(), View::Files | View::Favicon(_));
        // The file list keeps `CommandList`'s full `p-2` below its rows.
        let bottom_pad = if view_is_files && !groups.is_empty() {
            8.0
        } else {
            4.0
        };
        let height = if self.palette.view() == View::Content {
            420.0 // `h-105`
        } else {
            SEARCH + 4.0 + notes_height + list_height + bottom_pad + FOOTER
        };
        let rect = Rect::from_min_size(
            Pos2::new(screen.center().x - width / 2.0, TOP),
            Vec2::new(width, height),
        );
        let highlight = self.palette.highlight;
        let keyboard_moved = self.palette.keyboard_moved;
        let view = self.palette.view();
        let mut query = std::mem::take(&mut self.palette.query);
        let typed_from = Zeroizing::new(query.clone());
        let focus = std::mem::take(&mut self.palette.focus);
        let mut hovered_row = None;
        let mut clicked_row = None;
        let mut close = false;
        let content_target = self.content_search_target();
        let mut opened = false;
        // `onPickExternal`: only a local server can read a path on this machine.
        let pick_external = match self.palette.view() {
            View::Favicon(project_id) if self.server_is_local() => self
                .state
                .project(&project_id)
                .map(|project| (project_id.clone(), project.workspace_root.clone())),
            _ => None,
        };
        let picking = self.palette.picking_favicon.is_some();
        let mut start_pick = false;
        egui::Area::new(ui.id().with("palette"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                // Backdrop (upstream also blurs the app behind).
                let (backdrop, response) = widgets::dialog_backdrop(ui, screen.size());
                ui.painter().rect_filled(
                    backdrop,
                    0.0,
                    theme::alpha(theme::background(), 200.0 / 255.0),
                );
                if response.clicked() && !ui.rect_contains_pointer(rect) {
                    close = true;
                }
                ui.painter().rect(
                    rect,
                    CornerRadius::same(18),
                    surface(),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );

                // Search row.
                let search = Rect::from_min_size(
                    rect.min + Vec2::new(9.0, 7.0),
                    Vec2::new(width - 18.0, 36.0),
                );
                let icon_rect = Rect::from_min_size(
                    Pos2::new(search.left() + 8.0, search.top()),
                    Vec2::new(16.0, 36.0),
                );
                if in_submenu {
                    let back_button = icon_rect.expand2(Vec2::new(4.0, -6.0));
                    if ui
                        .interact(back_button, ui.id().with("palette-back"), Sense::click())
                        .clicked()
                    {
                        back = true;
                    }
                    theme::paint_icon(ui, "arrow-left", icon_rect, 16.0, theme::foreground());
                } else {
                    theme::paint_icon(ui, "search", icon_rect, 16.0, theme::muted_foreground());
                }
                let mut input_right = search.right() - 8.0;
                if view == View::Content {
                    self.content_search_options(ui, search);
                    input_right = search.right() - 120.0; // `pe-30`
                }
                if let Some(step) = &step {
                    // The path needs the key's place on a narrow window.
                    let button = submit_button(ui, search, step, width == WIDTH);
                    if button.clicked() {
                        run = Some(Action::Submit);
                    }
                    input_right = button.rect.left() - 8.0;
                }
                let input = Rect::from_min_max(
                    Pos2::new(search.left() + 32.0, search.top() + 8.0),
                    Pos2::new(input_right, search.bottom() - 8.0),
                );
                let placeholder = match (&view, &step) {
                    (_, Some(step)) => step.placeholder.to_owned(),
                    (View::Root, _) => "Search commands, projects, and threads...".to_owned(),
                    (View::Files, _) => "Search files…".to_owned(),
                    (View::Favicon(_), _) => "Search image files…".to_owned(),
                    (View::Content, _) => match &content_target {
                        Some((_, project)) => format!("Search in {project}"),
                        None => "Search project contents…".to_owned(),
                    },
                    _ => "Search...".to_owned(),
                };
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(input));
                // A step may stay open for long: a still cursor redraws nothing.
                child.visuals_mut().text_cursor.blink &= step.is_none();
                let response = child.add(
                    egui::TextEdit::singleline(&mut query)
                        .id(egui::Id::new("palette-input"))
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(font(14.0, Weight::Regular))
                        .text_color(theme::foreground())
                        .hint_text(
                            egui::RichText::new(placeholder)
                                .font(font(14.0, Weight::Regular))
                                .color(theme::muted_foreground()),
                        )
                        .desired_width(input.width()),
                );
                if focus || !response.has_focus() {
                    response.request_focus();
                }
                if focus && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id)
                {
                    // Prefilled paths are edited from their end.
                    let end = egui::text::CCursor::new(query.chars().count());
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(end)));
                    state.store(ui.ctx(), response.id);
                }
                if matches!(view, View::Repository(_)) {
                    forget_typing(ui.ctx(), response.id);
                }

                if view == View::Content {
                    let body = Rect::from_min_max(
                        Pos2::new(rect.left() + 1.0, search.bottom() + 6.0),
                        Pos2::new(rect.right() - 1.0, rect.bottom() - FOOTER),
                    );
                    opened = self.content_search_body(ui, body, &query, (up, down, enter));
                }

                let mut top = rect.top() + SEARCH + 4.0;
                for line in notes {
                    let height = line.size().y;
                    let pos = Pos2::new(rect.left() + 17.0, top);
                    ui.painter().galley(pos, line, theme::muted_foreground());
                    top += height + 4.0;
                }

                // List.
                let list = Rect::from_min_size(
                    Pos2::new(rect.left() + 9.0, top),
                    Vec2::new(width - 18.0, list_height),
                );
                let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
                egui::ScrollArea::vertical()
                    .id_salt(("palette-list", format!("{view:?}")))
                    .show(&mut list_ui, |ui| {
                        let mut index = 0;
                        for group in &groups {
                            let (header, _) = ui.allocate_exact_size(
                                Vec2::new(list.width(), GROUP),
                                Sense::hover(),
                            );
                            widgets::text_in(
                                ui,
                                Rect::from_min_max(header.min + Vec2::new(8.0, 0.0), header.max),
                                &group.label,
                                font(12.0, Weight::Medium),
                                theme::muted_foreground(),
                            );
                            for item in &group.items {
                                let (row, _) = ui.allocate_exact_size(
                                    Vec2::new(list.width(), item.height()),
                                    Sense::hover(),
                                );
                                let response = ui.interact(
                                    row,
                                    ui.id().with(("palette-row", index)),
                                    Sense::click(),
                                );
                                if response.hovered()
                                    && ui.input(|i| i.pointer.delta() != Vec2::ZERO)
                                {
                                    hovered_row = Some(index);
                                }
                                // Typed queries keep their first result unmarked
                                // (Enter still runs it) until the arrows move.
                                let unmarked = view == View::Files
                                    || view == View::Root && !query.trim().is_empty()
                                    || view != View::Root && !matches!(view, View::Content);
                                if index == highlight && (!unmarked || keyboard_moved) {
                                    ui.painter().rect_filled(
                                        row,
                                        CornerRadius::same(6),
                                        theme::accent(),
                                    );
                                    if down || up {
                                        response.scroll_to_me(None);
                                    }
                                }
                                paint_item(ui, row, item);
                                if response.clicked() {
                                    clicked_row = Some(index);
                                }
                                index += 1;
                            }
                        }
                    });
                if groups.is_empty()
                    && let Some(message) = &empty
                {
                    let width = widgets::text_width(ui, message, font(14.0, Weight::Regular));
                    widgets::text_in(
                        ui,
                        Rect::from_min_size(
                            Pos2::new(list.center().x - width / 2.0, list.top() + 31.0),
                            Vec2::new(width + 1.0, 20.0),
                        ),
                        message,
                        font(14.0, Weight::Regular),
                        theme::muted_foreground(),
                    );
                }

                // Footer hints.
                let footer = Rect::from_min_max(
                    Pos2::new(rect.left() + 1.0, rect.bottom() - FOOTER),
                    Pos2::new(rect.right() - 1.0, rect.bottom() - 1.0),
                );
                fill_footer(ui, footer);
                let mut x = footer.left() + 16.0;
                let y = footer.top() + 10.0;
                let key_chip = |ui: &Ui, x: f32, content: &str, icon: bool| -> f32 {
                    key_chip(ui, Pos2::new(x, y), content, icon)
                };
                let label = |ui: &Ui, x: f32, text: &str| -> f32 {
                    key_label(ui, Pos2::new(x, y), footer.right(), text)
                };
                if width == WIDTH {
                    x = key_chip(ui, x, "arrow-up", true) + 4.0;
                    x = key_chip(ui, x, "arrow-down", true) + 4.0;
                    x = label(ui, x, "Navigate") + 12.0;
                }
                if matches!(view, View::Files | View::Content) {
                    x = key_chip(ui, x, "Enter", false) + 4.0;
                    x = label(ui, x, "Open file") + 12.0;
                } else if matches!(view, View::Favicon(_)) {
                    x = key_chip(ui, x, "Enter", false) + 4.0;
                    x = label(ui, x, "Select icon") + 12.0;
                } else if step.is_none() {
                    x = key_chip(ui, x, "Enter", false) + 4.0;
                    x = label(ui, x, "Select") + 12.0;
                }
                if in_submenu {
                    x = key_chip(ui, x, "Backspace", false) + 4.0;
                    x = label(ui, x, "Back") + 12.0;
                }
                x = key_chip(ui, x, "Esc", false) + 4.0;
                let escape = if matches!(view, View::Files | View::Content) {
                    "Back"
                } else {
                    "Close"
                };
                label(ui, x, escape);
                // `CommandFooterAction`: "Open in {fileManagerName}".
                if pick_external.is_some() {
                    let text = "Open in Files";
                    let font = font(12.0, Weight::Medium);
                    let width = widgets::text_width(ui, text, font.clone()) + 16.0;
                    let button = Rect::from_min_size(
                        Pos2::new(footer.right() - 16.0 - width, y),
                        Vec2::new(width, 20.0),
                    );
                    let response = ui.interact(
                        button,
                        ui.id().with("favicon-pick-external"),
                        if picking {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    let color = if picking {
                        theme::alpha(theme::muted_foreground(), 0.64)
                    } else if response.hovered() {
                        theme::foreground()
                    } else {
                        theme::muted_foreground()
                    };
                    if !picking && response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    widgets::text_in(ui, button.shrink2(Vec2::new(8.0, 0.0)), text, font, color);
                    start_pick = response.clicked();
                }
            });
        if start_pick && let Some((project_id, cwd)) = pick_external {
            self.palette.picking_favicon = Some(pick_favicon(ui.ctx(), project_id, &cwd));
        }
        if query != *typed_from {
            self.palette.typed();
        }
        self.palette.query = query;
        if let Some(index) = hovered_row {
            self.palette.highlight = index;
        }
        if let Some(index) = clicked_row
            && let Some(item) = rows.get(index)
        {
            run = Some(item.action.clone());
        }
        if close || opened {
            self.palette = PaletteState::default();
            return;
        }
        if back {
            self.palette.back();
        } else if let Some(action) = run {
            self.run_palette_action(action);
        }
    }

    fn run_palette_action(&mut self, action: Action) {
        match action {
            Action::NewThreadIn(project) => {
                self.palette = PaletteState::default();
                self.settings_page = None;
                self.start_draft(Some(project));
            }
            Action::Push(view) => {
                if view == View::Content {
                    self.content_search.reset();
                }
                let query = self.prepare_project_view(&view);
                self.palette.enter(view, query);
            }
            Action::OpenThread(id) => {
                self.palette = PaletteState::default();
                self.settings_page = None;
                self.select_thread(Some(id));
            }
            Action::OpenFound {
                thread,
                message,
                query,
            } => {
                self.palette = PaletteState::default();
                self.settings_page = None;
                self.open_found(&thread, &message, &query);
            }
            Action::ProjectSettings(project) => {
                self.palette = PaletteState::default();
                self.open_project_settings(&project);
            }
            Action::BrowseInto(path) => self.browse_into(path),
            Action::Submit => self.submit_project_step(),
            Action::OpenFile(path) => {
                self.palette = PaletteState::default();
                self.uncover_thread();
                self.open_file(path);
            }
            Action::SetFavicon(project_id, path) => {
                self.palette = PaletteState::default();
                self.dispatch(json!({
                    "type": "project.update",
                    "commandId": uuid::Uuid::new_v4().to_string(),
                    "projectId": project_id,
                    "faviconPath": path,
                    "projectIcon": null,
                }));
            }
            Action::OpenSetting(page, target) => {
                self.palette = PaletteState::default();
                self.open_settings();
                self.open_settings_result(page, target);
            }
            Action::Call(act) => {
                self.palette = PaletteState::default();
                act(self);
            }
            Action::Open(open) => {
                self.palette = PaletteState::default();
                self.settings_page = None;
                open(self);
            }
        }
    }

    /// `handleAddProjectForEnvironment`: reuse a project at that path or create one, and its
    /// folder when it is `missing`.
    fn add_project(&mut self, path: &str, missing: bool) {
        let trimmed = pluto_core::projects::trimmed;
        let path = trimmed(path);
        self.palette = PaletteState::default();
        self.settings_page = None;
        let mut known = self.state.projects.iter();
        let known = known.find(|project| trimmed(&project.workspace_root) == path);
        if let Some(id) = known.map(|project| project.id.clone()) {
            self.bring_back(&id);
            self.start_draft(Some(id));
            return;
        }
        let project_id = uuid::Uuid::new_v4().to_string();
        let command = pluto_core::projects::create(&project_id, path, missing);
        self.dispatch_titled(command, "Failed to add project");
        self.select_thread(None);
        self.draft_project_id = Some(project_id);
    }

    /// An archived project whose folder is added again leaves the archives.
    fn bring_back(&mut self, id: &str) {
        let project = self.state.project(id);
        if project.is_some_and(|project| project.archived_at.is_some()) {
            let command = pluto_core::projects::archive(id, false);
            self.dispatch_titled(command, "Failed to unarchive project");
        }
    }
}

/// A step's button at the end of the search row, with the key that presses it when `key` says so.
fn submit_button(ui: &mut Ui, search: Rect, step: &projects::Step, key: bool) -> egui::Response {
    let label_width = widgets::outline_button_width(ui, false, step.submit);
    let width = label_width + if key { 41.0 } else { 0.0 };
    let rect = Rect::from_min_size(
        Pos2::new(search.right() - 2.0 - width, search.top() + 6.0),
        Vec2::new(width, 24.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if !step.ready {
        child.disable();
    }
    let corners = CornerRadius::same(8);
    let response =
        widgets::outline_button(&mut child, rect, "palette-add", None, step.submit, corners);
    if key {
        let chip = Rect::from_min_size(
            Pos2::new(rect.right() - 44.0, rect.top() + 2.0),
            Vec2::new(38.0, 20.0),
        );
        child
            .painter()
            .rect_filled(chip, CornerRadius::same(4), theme::muted());
        widgets::text_in(
            &child,
            Rect::from_min_max(chip.min + Vec2::new(4.0, 0.0), chip.max),
            "Enter",
            font(12.0, Weight::Medium),
            theme::muted_foreground(),
        );
    }
    response
}

/// A step's notes, wrapped in a palette of this `width`.
fn lay_out_notes(ui: &Ui, step: &projects::Step, width: f32) -> Vec<std::sync::Arc<egui::Galley>> {
    let line = |note: &projects::Note| {
        let (size, weight, color) = match note.tone {
            projects::Tone::Strong => (14.0, Weight::Medium, theme::foreground()),
            projects::Tone::Plain => (12.0, Weight::Regular, theme::muted_foreground()),
            projects::Tone::Warning => (12.0, Weight::Regular, theme::warning_foreground()),
            projects::Tone::Error => (12.0, Weight::Regular, theme::error_foreground()),
        };
        let height = widgets::line_height_for(size);
        widgets::galley(
            ui,
            &note.text,
            font(size, weight),
            color,
            height,
            width - 34.0,
        )
    };
    step.notes.iter().map(line).collect()
}

/// `rankCommandPaletteItemMatch`: the first search field holding every
/// token ranks the item, earlier fields and closer matches first. Thread
/// titles share a tier so their recency order stands.
fn match_rank(item: &Item, phrase: &str, tokens: &[String]) -> i32 {
    let fields = item.terms.iter().filter(|t| !t.is_empty());
    for (index, field) in fields.enumerate() {
        let field = normalize(field);
        if !tokens.iter().all(|t| field.contains(t.as_str())) {
            continue;
        }
        let field_rank = if field == phrase {
            3
        } else if field.starts_with(phrase) {
            2
        } else if field.contains(phrase) {
            1
        } else {
            0
        };
        if index == 0 && item.thread.is_some() {
            return 1_000 + i32::from(field_rank == 3);
        }
        return 1_000 - index as i32 * 100 + field_rank;
    }
    0
}

pub(crate) fn relative_ago(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let label = widgets::relative_time(iso, now);
    if label == "now" {
        "just now".into()
    } else {
        format!("{label} ago")
    }
}

/// The bar of hints at the bottom of the palette.
pub(crate) fn fill_footer(ui: &Ui, footer: Rect) {
    let corners = CornerRadius {
        nw: 0,
        ne: 0,
        sw: 17,
        se: 17,
    };
    ui.painter()
        .rect_filled(footer, corners, theme::overlay(0.025));
}

/// A key of these hints, by its name or its icon. Returns its right edge.
pub(crate) fn key_chip(ui: &Ui, at: Pos2, content: &str, icon: bool) -> f32 {
    let width = if icon {
        20.0
    } else {
        widgets::text_width(ui, content, font(12.0, Weight::Medium)) + 8.0
    };
    let chip = Rect::from_min_size(at, Vec2::new(width.ceil(), 20.0));
    ui.painter()
        .rect_filled(chip, CornerRadius::same(4), theme::overlay(0.078));
    if icon {
        theme::paint_icon(ui, content, chip, 12.0, theme::foreground());
    } else {
        widgets::text_in(
            ui,
            Rect::from_min_max(chip.min + Vec2::new(4.0, 0.0), chip.max),
            content,
            font(12.0, Weight::Medium),
            theme::foreground(),
        );
    }
    chip.right()
}

/// What a key does, up to `right`. Returns its right edge.
pub(crate) fn key_label(ui: &Ui, at: Pos2, right: f32, text: &str) -> f32 {
    let width = widgets::text_in(
        ui,
        Rect::from_min_max(at, Pos2::new(right, at.y + 20.0)),
        text,
        font(14.0, Weight::Regular),
        theme::muted_foreground(),
    );
    at.x + width
}

pub(crate) fn paint_item(ui: &Ui, row: Rect, item: &Item) {
    let icon_rect = Rect::from_min_size(
        Pos2::new(row.left() + 8.0, row.center().y - 8.0),
        Vec2::splat(16.0),
    );
    match &item.icon {
        Icon::Lucide(name) => {
            theme::paint_icon(ui, name, icon_rect, 16.0, theme::muted_foreground())
        }
        Icon::Project(project) => project_icon::paint(ui, icon_rect, project),
        Icon::Brand(name, color) => theme::paint_icon(ui, name, icon_rect, 16.0, *color),
        Icon::File(path) => {
            let (name, color) = crate::ui::files::file_icon(path);
            theme::paint_icon(ui, name, icon_rect, 16.0, color);
        }
    }
    let mut right = row.right() - 8.0;
    if item.submenu {
        theme::paint_icon(
            ui,
            "chevron-right",
            Rect::from_min_size(
                Pos2::new(right - 14.0, row.center().y - 8.0),
                Vec2::splat(16.0),
            ),
            16.0,
            theme::alpha(theme::muted_foreground(), 0.7),
        );
        right -= 22.0;
    }
    if let Some(shortcut) = &item.shortcut {
        let mut job = egui::text::LayoutJob::default();
        let mut format =
            widgets::format(font(12.0, Weight::Medium), theme::muted_foreground(), 16.0);
        format.extra_letter_spacing = 1.2;
        job.append(shortcut, 0.0, format);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let width = galley.size().x - 1.2;
        ui.painter().galley(
            Pos2::new(right - width, row.center().y - 8.0),
            galley,
            theme::muted_foreground(),
        );
        right -= width + 12.0;
    }
    if let Some(time) = &item.time {
        let width = widgets::text_width(ui, time, font(12.0, Weight::Regular));
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(right - width, row.top()),
                Pos2::new(right + 1.0, row.bottom()),
            ),
            time,
            font(12.0, Weight::Regular),
            theme::alpha(theme::muted_foreground(), 0.7),
        );
        right -= width + 12.0;
    }
    if let Some(badge) = item.badge {
        let width = widgets::text_width(ui, badge, font(11.0, Weight::Medium)) + 12.0;
        let chip = Rect::from_min_size(
            Pos2::new(right - width, row.center().y - 10.0),
            Vec2::new(width, 20.0),
        );
        ui.painter().rect(
            chip,
            CornerRadius::same(4),
            theme::alpha(theme::warning_foreground(), 0.12),
            Stroke::new(1.0, theme::alpha(theme::warning_foreground(), 0.5)),
            StrokeKind::Inside,
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(chip.min + Vec2::new(6.0, 0.0), chip.max),
            badge,
            font(11.0, Weight::Medium),
            theme::warning_foreground(),
        );
        right = chip.left() - 8.0;
    }
    let title_top = row.top() + 6.0;
    let mut x = row.left() + 32.0;
    if let Some((label, color)) = item.status {
        ui.painter()
            .circle_filled(Pos2::new(x + 3.0, title_top + 10.0), 2.5, color);
        let width = widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(x + 10.0, title_top),
                Pos2::new(right, title_top + 20.0),
            ),
            label,
            font(11.0, Weight::Regular),
            color,
        );
        x += 10.0 + width + 6.0;
    }
    let title_rect =
        Rect::from_min_max(Pos2::new(x, title_top), Pos2::new(right, title_top + 20.0));
    let title_width = match &item.fuzzy {
        Some(query) => fuzzy_text(ui, title_rect, &item.title, query, 14.0),
        None => widgets::text_in(
            ui,
            title_rect,
            &item.title,
            font(14.0, Weight::Regular),
            theme::foreground(),
        ),
    };
    if let Some(bold) = &item.bold {
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(x + title_width, title_top),
                Pos2::new(right, title_top + 20.0),
            ),
            bold,
            font(14.0, Weight::SemiBold),
            theme::foreground(),
        );
    }
    let mut sub_top = title_top + 20.0;
    let muted = theme::alpha(theme::muted_foreground(), 0.7);
    if let Some(found) = item.excerpt.as_ref().filter(|_| item.thread.is_some()) {
        thread_search::paint_excerpt(
            ui,
            Rect::from_min_max(
                Pos2::new(row.left() + 32.0, sub_top),
                Pos2::new(right, sub_top + 16.0),
            ),
            found,
        );
        sub_top += 16.0;
    }
    if let Some(meta) = &item.thread {
        // Project · Local · branch · provider glyph (`ThreadCommandSubtitle`).
        let small = font(12.0, Weight::Regular);
        let dot_color = theme::alpha(theme::muted_foreground(), 0.5);
        let text = |ui: &Ui, x: f32, value: &str, color: Color32| -> f32 {
            let rect = Rect::from_min_max(Pos2::new(x, sub_top), Pos2::new(right, sub_top + 16.0));
            x + widgets::text_in(ui, rect, value, small.clone(), color)
        };
        let glyph_rect =
            |x: f32| Rect::from_min_size(Pos2::new(x, sub_top + 2.0), Vec2::splat(12.0));
        let mut x = row.left() + 32.0;
        if let Some(project) = &meta.project {
            project_icon::paint(ui, glyph_rect(x), project);
            x = text(ui, x + 16.0, &project.title, muted);
            x = text(ui, x + 4.0, "·", dot_color) + 5.0;
        }
        x = text(ui, x, "Local", muted);
        if let Some(branch) = &meta.branch {
            x = text(ui, x + 3.0, "·", dot_color) + 5.0;
            theme::paint_icon(ui, "folder", glyph_rect(x), 12.0, muted);
            x = text(ui, x + 16.0, branch, muted);
        }
        if let Some((icon, _)) = meta.provider {
            x = text(ui, x + 3.0, "·", dot_color) + 4.0;
            theme::paint_icon(
                ui,
                icon,
                glyph_rect(x),
                12.0,
                theme::alpha(theme::muted_foreground(), 0.7),
            );
        }
    } else if let Some(subtitle) = &item.subtitle {
        let rect = Rect::from_min_max(
            Pos2::new(row.left() + 32.0, sub_top),
            Pos2::new(right, sub_top + 16.0),
        );
        match &item.fuzzy {
            Some(query) => {
                fuzzy_text(ui, rect, subtitle, query, 12.0);
            }
            None => {
                widgets::text_in(ui, rect, subtitle, font(12.0, Weight::Regular), muted);
            }
        }
    }
}

/// The file picker's query normalization (`getProjectFilePickerMatches`):
/// trimmed, leading `@./` dropped, lowercased, without whitespace.
fn fuzzy_query(raw: &str) -> String {
    raw.trim()
        .trim_start_matches(['@', '.', '/'])
        .to_lowercase()
        .split_whitespace()
        .collect()
}

/// `findMatchIndices`: the first ordered subsequence of `query` in
/// `value`, as char indices; empty when `value` does not contain it.
fn match_indices(value: &str, query: &str) -> Vec<usize> {
    let query: Vec<char> = query.chars().collect();
    let mut indices = Vec::new();
    for (index, c) in value.to_lowercase().chars().enumerate() {
        if query.get(indices.len()) == Some(&c) {
            indices.push(index);
            if indices.len() == query.len() {
                return indices;
            }
        }
    }
    Vec::new()
}

/// `HighlightedFuzzyText`: muted text with the matched characters in
/// semibold foreground, truncated to `rect`; returns its width.
fn fuzzy_text(ui: &Ui, rect: Rect, value: &str, query: &str, size: f32) -> f32 {
    let line = widgets::line_height_for(size);
    let indices = match_indices(value, query);
    let mut job = egui::text::LayoutJob::default();
    for (index, c) in value.chars().enumerate() {
        let format = if indices.contains(&index) {
            widgets::format(font(size, Weight::SemiBold), theme::foreground(), line)
        } else {
            widgets::format(font(size, Weight::Regular), theme::muted_foreground(), line)
        };
        job.append(c.encode_utf8(&mut [0; 4]), 0.0, format);
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let width = galley.size().x;
    let pos = Pos2::new(rect.left(), (rect.center().y - line / 2.0).round());
    ui.painter().galley(pos, galley, theme::muted_foreground());
    width
}

/// `PROJECT_FAVICON_EXTENSIONS`, without the dot.
const FAVICON_EXTENSIONS: [&str; 9] = [
    "avif", "gif", "ico", "jpeg", "jpg", "png", "svg", "webp", "icns",
];

/// `desktopBridge.pickProjectFavicon`: the portal's file chooser, off the UI
/// thread, starting in the project's folder. Any image on this machine may
/// be chosen; the server serves one outside the project as an external
/// override.
fn pick_favicon(ctx: &egui::Context, project_id: String, cwd: &str) -> Receiver<PickedFavicon> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    let cwd = cwd.to_owned();
    std::thread::spawn(move || {
        let picked = rfd::FileDialog::new()
            .set_title("Choose project icon")
            .set_directory(&cwd)
            .add_filter("Images", &FAVICON_EXTENSIONS)
            .pick_file();
        // rfd cannot tell a cancel from a missing portal (it loads libdbus
        // at runtime), so both read as no choice.
        let picked = picked
            .map(|path| match path.to_str() {
                Some(path) => Ok((project_id, path.to_owned())),
                None => Err("the image path is not valid UTF-8.".to_owned()),
            })
            .transpose();
        let _ = sender.send(picked);
        ctx.request_repaint();
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Page, PanelTab};
    use crate::ui::settings_parts::testing::Client;

    #[test]
    fn file_queries_normalize_like_upstream() {
        assert_eq!(fuzzy_query("  ./Src App "), "srcapp");
        assert_eq!(fuzzy_query("@README"), "readme");
    }

    #[test]
    fn the_palette_offers_listed_threads_and_open_projects() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let at = "2026-01-01T00:00:00.000Z";
        let thread = |id: &str, lineage: Value| {
            json!({"id": id, "projectId": "open", "title": id, "updatedAt": at,
                "lineage": lineage})
        };
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [
                {"id": "open", "title": "Work open", "workspaceRoot": "/w/open"},
                {"id": "archived", "title": "Work archived", "workspaceRoot": "/w/archived",
                    "archivedAt": at},
                {"id": "pinned", "title": "Work pinned", "workspaceRoot": "/w/pinned",
                    "pinnedAt": at}],
            "threads": [
                thread("thread", json!({})),
                thread("agent", json!({"parentThreadId": "thread",
                    "relationshipToParent": "subagent"})),
                thread("side", json!({"parentThreadId": "thread",
                    "relationshipToParent": "fork", "sideChat": true})),
                thread("step", json!({"parentThreadId": "thread",
                    "relationshipToParent": "fork", "workflowStep": true}))]}});
        let config = json!({"type": "snapshot", "config": {"providers": []}});
        app.load_offline(&config, &shell).unwrap();
        let titles = |items: &[Item]| items.iter().map(|i| i.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&app.thread_items(None)), ["thread"]);
        let projects = |app: &mut App, view: View, query: &str| {
            app.toggle_palette(view);
            app.palette.query = query.into();
            let (groups, _) = app.palette_groups();
            let projects = groups.iter().find(|group| group.label == "Projects");
            let found = projects.map(|group| titles(&group.items));
            app.palette = PaletteState::default();
            found.unwrap_or_default()
        };
        assert_eq!(
            projects(app, View::NewThreadIn, ""),
            ["Work pinned", "Work open"]
        );
        assert_eq!(
            projects(app, View::Root, "work"),
            ["Work pinned", "Work open"]
        );
        // One opened by its id still opens.
        app.select_thread(Some("side".into()));
        assert_eq!(
            app.current_thread().map(|t| t.id.clone()),
            Some("side".into())
        );
    }

    #[test]
    fn adding_an_archived_projects_folder_brings_it_back() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [
                {"id": "open", "workspaceRoot": "/w/open", "archivedAt": null},
                {"id": "archived", "workspaceRoot": "/w/archived",
                    "archivedAt": "2026-01-01T00:00:00.000Z"}],
            "threads": []}});
        let config = json!({"type": "snapshot", "config": {"providers": []}});
        app.load_offline(&config, &shell).unwrap();
        app.add_project("/w/open", false);
        assert!(app.pending_commands.is_empty());
        app.add_project("/w/archived/", false);
        let sent: Vec<&str> = app.pending_commands.values().map(|c| c.failure).collect();
        assert_eq!(sent, ["Failed to unarchive project"]);
        assert_eq!(app.draft_project_id.as_deref(), Some("archived"));
    }

    /// The client on a thread whose browser, links and draft give the palette all its entries, the
    /// settings open over it.
    fn in_the_settings() -> Client {
        let mut client = Client::new("", Vec2::new(1440.0, 900.0), None);
        let at = "2026-12-01T10:00:00Z";
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2, "projects": [
            {"id": "p", "title": "App", "workspaceRoot": "/srv/app", "createdAt": at,
                "updatedAt": at}],
            "threads": [{"id": "a", "projectId": "p", "title": "Fix the build", "createdAt": at,
                "updatedAt": at, "modelSelection": {"instanceId": "codex", "model": "gpt-6"}}]}});
        let app = client.app();
        app.state.shell(&shell).expect("the shell loads");
        app.state.config["settings"]["workflowsEnabled"] = json!(true);
        app.select_thread(Some("a".into()));
        client.steps(3);
        client.open(0);
        client
    }

    /// Runs the entry of the palette that `words` find first.
    #[track_caller]
    fn run(client: &mut Client, words: &str) {
        client.app().toggle_palette(View::Root);
        client.steps(3);
        client.type_text(words);
        client.press(Key::Enter);
        assert!(!client.app().palette.open, "{words}");
    }

    #[test]
    fn what_the_palette_opens_leaves_the_settings() {
        let pages = [
            ("open pull requests", Page::PullRequests),
            ("open issues", Page::Issues),
            ("open workflows", Page::Workflows),
            ("new design", Page::Design),
            ("open usage", Page::Usage),
        ];
        for (words, page) in pages {
            let mut client = in_the_settings();
            run(&mut client, words);
            assert_eq!(client.app().settings_page, None, "{words}");
            assert_eq!(client.app().page, Some(page), "{words}");
        }
        for (words, selected) in [("fix the build", Some("a")), ("new thread in app", None)] {
            let mut client = in_the_settings();
            client.app().page = Some(Page::Usage);
            run(&mut client, words);
            assert_eq!(client.app().settings_page, None, "{words}");
            assert_eq!(client.app().page, None, "{words}");
            assert_eq!(client.app().selected.as_deref(), selected, "{words}");
        }
        // What opens nothing there leaves the user where they are.
        let mut client = in_the_settings();
        client.app().composer = "Fix it".into();
        run(&mut client, "copy prompt link");
        assert_eq!(client.app().settings_page, Some(0));
    }

    #[test]
    fn the_palettes_keys_work_in_the_settings() {
        let press = |client: &mut Client, key: Key| {
            for pressed in [true, false] {
                client.harness.event(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::CTRL | Modifiers::COMMAND,
                });
            }
            client.steps(3);
        };
        let mut client = in_the_settings();
        let bind = |command: &str, key: &str| json!({"command": command, "shortcut": {"key": key, "modKey": true}});
        client.app().state.config["keybindings"] = json!([
            bind("commandPalette.toggle", "k"),
            bind("filePicker.toggle", "p"),
            bind("projectSearch.toggle", "f"),
        ]);
        for (key, view) in [
            (Key::K, View::Root),
            (Key::P, View::Files),
            (Key::F, View::Content),
        ] {
            press(&mut client, key);
            let app = client.app();
            assert!(app.palette.open && app.palette.view() == view, "{key:?}");
            press(&mut client, key);
            assert!(!client.app().palette.open, "{key:?}");
            assert_eq!(client.app().settings_page, Some(0), "{key:?}");
        }
        // Not over a question that waits for its answer.
        client.app().confirm = Some(crate::ui::thread_menu::Confirm {
            title: "Forget it?".into(),
            message: "It does not come back.".into(),
            confirm_label: "Forget",
            command: Value::Null,
            more: Vec::new(),
        });
        client.steps(2);
        press(&mut client, Key::K);
        assert!(!client.app().palette.open);
    }

    /// The file shows, and with it the thread whose file it is.
    #[test]
    fn a_file_picked_over_a_page_leaves_the_page() {
        for content in [false, true] {
            for settings in [false, true] {
                let mut client = in_the_settings();
                client.app().page = Some(Page::PullRequests);
                client.app().settings_page = settings.then_some(0);
                client.steps(2);
                let app = client.app();
                if content {
                    app.toggle_palette(View::Content);
                    app.open_match("src/main.rs".into(), 3);
                } else {
                    app.toggle_palette(View::Files);
                    app.run_palette_action(Action::OpenFile("src/main.rs".into()));
                }
                client.steps(2);
                let app = client.app();
                assert_eq!((app.page, app.settings_page), (None, None));
                let file = Some("src/main.rs".to_owned());
                assert!(app.panel().open);
                assert!(app.panel().active_tab() == Some(&PanelTab::Files { file }));
            }
        }
    }

    #[test]
    fn match_indices_take_the_first_subsequence() {
        assert_eq!(match_indices("src/app.rs", "sapp"), vec![0, 4, 5, 6]);
        assert_eq!(match_indices("README.md", "rdm"), vec![0, 3, 4]);
        assert!(match_indices("theme.rs", "xyz").is_empty());
        assert!(match_indices("theme.rs", "").is_empty());
    }
}
