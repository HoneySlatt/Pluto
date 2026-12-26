//! Pluto's Chat mode (not upstream): the app as a chat client for the
//! user's subscriptions, apart from coding, after LibreChat and the
//! providers' own chat sites.
//!
//! Chats live in one hidden project, the chat space: a `chats` folder beside
//! the server's Scratch folder, holding `.pluto/chat.json`, whose sessions
//! the server gives its chat charter, the saved memories and closed tools.
//! The sidebar's Code | Chat switch splits the app: Code lists every thread
//! but the chat space's, Chat lists only those, by date, and opens new chats
//! on a "How can I help?" draft. Chat threads run in approval-required mode,
//! so an agent that tried to write or run something would ask first.
//!
//! The sidebar's search matches titles and, through the server's
//! `orchestration.searchThreads` kept to the chat space, the messages, whose
//! matching excerpt shows under the chat's title.
//!
//! Temporary chats, after ChatGPT's, live in a second hidden project beside
//! it (`temporary-chats`), whose profile tells the server to leave memory
//! out. They are listed nowhere and deleted as soon as the user leaves them:
//! this window deletes the ones it showed, not those another client (the
//! phone) may have open; a temporary chat idle for `STALE` (a client that
//! closed without deleting it) goes too.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{ModelSelection, Project, Thread};
use crate::theme::{self, Weight, font};
use crate::ui::cite::passage;
use crate::ui::thread_search::{Match, Seeker, named};
use crate::ui::widgets;

const PROFILE_PATH: &str = ".pluto/chat.json";
const NO_SCRATCH: &str = "Chats need a connected server with a Scratch folder";
const ROW: f32 = 32.0;
/// A line under the title of a chat found: its project, or the excerpt of a message.
const LINE: f32 = 18.0;
const GROUP: f32 = 28.0;
/// A temporary chat no client touched for this long was left behind.
const STALE: chrono::Duration = chrono::Duration::hours(12);

/// One of the two hidden chat projects.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Space {
    Chats,
    Temporary,
}

impl Space {
    const ALL: [Space; 2] = [Space::Chats, Space::Temporary];

    fn index(self) -> usize {
        self as usize
    }

    /// The folder beside the Scratch folder.
    fn folder(self) -> &'static str {
        match self {
            Space::Chats => "chats",
            Space::Temporary => "temporary-chats",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Space::Chats => "Chats",
            Space::Temporary => "Temporary chats",
        }
    }

    fn profile(self) -> &'static str {
        match self {
            Space::Chats => "{\n  \"version\": 1\n}\n",
            Space::Temporary => "{\n  \"version\": 1,\n  \"temporary\": true\n}\n",
        }
    }
}

/// A chat project's setup over this connection.
#[derive(Default)]
struct SpaceState {
    /// Being created: its `project.create` command id.
    creating: Option<String>,
    /// The client asked for it by itself: refused, it does not ask again.
    prepared: bool,
    /// Its profile was written.
    profile_written: bool,
    /// Open a new chat in it once it exists.
    pending_draft: bool,
}

#[derive(Default)]
pub(crate) struct ChatMode {
    spaces: [SpaceState; 2],
    /// The thread each mode showed last: (code, chat).
    last: (Option<String>, Option<String>),
    /// Temporary chats already sent `thread.delete`.
    deleted: HashSet<String>,
    /// The temporary chats (their first version) this window showed.
    opened: HashSet<String>,
    /// The next message is a research request (`chat_research`).
    pub(crate) research: bool,
    /// The next message asks for an image (`chat_image`).
    pub(crate) image: bool,
    /// The chats that asked for an image: their last message that did, and the
    /// model to come back to (`chat_image`).
    pub(crate) image_return: HashMap<String, (String, ModelSelection)>,
}

/// An excerpt starting shortly before the words of `query`, so the narrow
/// sidebar shows them.
fn excerpt_around(snippet: &str, query: &str) -> String {
    match passage::find(std::iter::once(snippet), query) {
        Some((_, words)) if words.start > 16 => {
            let (at, chars) = (words.start, snippet.chars().collect::<Vec<char>>());
            // From the first word start within a dozen characters before it.
            let mut start = at - 12;
            if let Some(space) = chars[start..at].iter().position(|c| c.is_whitespace()) {
                start += space + 1;
            }
            let rest: String = chars[start..].iter().collect();
            format!("…{}", rest.trim_start_matches('…'))
        }
        _ => snippet.to_owned(),
    }
}

/// The folder `name` in the parent of `scratch`, the Scratch folder.
pub(crate) fn beside(scratch: &str, name: &str) -> Option<String> {
    let (parent, _) = scratch.trim_end_matches('/').rsplit_once('/')?;
    Some(format!("{parent}/{name}"))
}

/// A chat's day group, from the time of its last message.
fn day_group(at: &str, now: chrono::DateTime<chrono::Local>) -> &'static str {
    let Some(at) = crate::timeline::parse_time(at) else {
        return "Older";
    };
    let days = (now.date_naive() - at.with_timezone(&chrono::Local).date_naive()).num_days();
    match days {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=7 => "Previous 7 days",
        8..=30 => "Previous 30 days",
        _ => "Older",
    }
}

impl App {
    /// The sidebar's Chat mode is on.
    pub(crate) fn chat_mode(&self) -> bool {
        self.client_settings["plutoMode"] == "chat"
    }

    /// A chat project's folder, beside the Scratch folder of the connected
    /// server.
    fn space_root(&self, space: Space) -> Option<String> {
        beside(self.scratch_root()?, space.folder())
    }

    /// Which chat project `project` is, if any.
    fn space_of(&self, project: &Project) -> Option<Space> {
        let root = project.workspace_root.trim_end_matches('/');
        let scratch = self.known_scratch_root()?;
        Space::ALL
            .into_iter()
            .find(|space| beside(scratch, space.folder()).is_some_and(|r| r == root))
    }

    /// Whether `project` holds chats: the chat space, temporary chats or a
    /// chat project (`chat_projects`).
    pub(crate) fn is_chats(&self, project: &Project) -> bool {
        self.space_of(project).is_some() || self.is_chat_project(project)
    }

    /// Whether `project` holds temporary chats.
    pub(crate) fn is_temporary_chats(&self, project: &Project) -> bool {
        self.space_of(project) == Some(Space::Temporary)
    }

    /// The project of `space` on the connected server.
    fn space_project(&self, space: Space) -> Option<Project> {
        self.space_root(space)?;
        self.known_space(space)
    }

    /// The same, still known while the connection is away.
    fn known_space(&self, space: Space) -> Option<Project> {
        let mut projects = self.state.projects.iter();
        projects.find(|p| self.space_of(p) == Some(space)).cloned()
    }

    /// Where a new chat goes. None until the server listed the chat space.
    pub(crate) fn new_chats_project(&self) -> Option<Project> {
        self.known_space(Space::Chats)
    }

    /// The chat space, whose chats are kept.
    pub(crate) fn chats_project(&self) -> Option<Project> {
        self.space_project(Space::Chats)
    }

    /// Whether `thread` is a chat, temporary or not.
    pub(crate) fn is_chat_thread(&self, thread: &Thread) -> bool {
        self.state
            .project(&thread.project_id)
            .is_some_and(|p| self.is_chats(p))
    }

    /// The projects whose chats a search looks through: the chat space and every
    /// chat project, archived or not. A temporary chat is listed nowhere.
    pub(crate) fn searched_projects(&self) -> Vec<String> {
        let projects = self.state.projects.iter();
        projects
            .filter(|p| self.is_chats(p) && !self.is_temporary_chats(p))
            .map(|p| p.id.clone())
            .collect()
    }

    /// Every chat, temporary ones and side chats included, project by project.
    pub(crate) fn chat_threads(&self) -> impl Iterator<Item = &std::sync::Arc<Thread>> {
        let projects = self.state.projects.iter().filter(|p| self.is_chats(p));
        projects.flat_map(|project| self.state.threads.of_project(&project.id))
    }

    /// Whether `thread` is a temporary chat.
    pub(crate) fn is_temporary_thread(&self, thread: &Thread) -> bool {
        self.state
            .project(&thread.project_id)
            .is_some_and(|p| self.is_temporary_chats(p))
    }

    /// Whether `thread` belongs to the mode the sidebar shows; temporary
    /// chats belong to none.
    pub(crate) fn in_mode(&self, thread: &Thread) -> bool {
        !self.is_temporary_thread(thread) && self.is_chat_thread(thread) == self.chat_mode()
    }

    /// Whether the open thread or draft is a chat.
    pub(crate) fn chat_context(&self, draft: bool) -> bool {
        if draft {
            // The chat space may still have to be made.
            let project = self.draft_project();
            project.map_or_else(|| self.chat_mode(), |p| self.is_chats(&p))
        } else {
            self.current_thread()
                .is_some_and(|t| self.is_chat_thread(&t))
        }
    }

    /// Whether the open thread or draft is a temporary chat.
    pub(crate) fn temporary_context(&self) -> bool {
        match self.current_thread() {
            Some(thread) => self.is_temporary_thread(&thread),
            None => self
                .draft_project()
                .is_some_and(|p| self.is_temporary_chats(&p)),
        }
    }

    /// Switches between Code and Chat, each mode coming back to the thread it
    /// showed last (a new chat when Chat had none).
    pub(crate) fn set_chat_mode(&mut self, chat: bool) {
        if chat == self.chat_mode() {
            return;
        }
        let current = self.selected.clone();
        if chat {
            self.chat_mode.last.0 = current;
        } else {
            self.chat_mode.last.1 = current;
        }
        self.client_settings["plutoMode"] = json!(if chat { "chat" } else { "code" });
        self.save_client_settings();
        let back = if chat {
            self.chat_mode.last.1.clone()
        } else {
            self.chat_mode.last.0.clone()
        };
        let back = back.filter(|id| self.state.threads.iter().any(|t| &t.id == id));
        match back {
            Some(id) => self.select_thread(Some(id)),
            None if chat => self.new_chat(),
            None => self.select_thread(None),
        }
    }

    /// Opens a new chat, creating the chat space the first time.
    pub(crate) fn new_chat(&mut self) {
        self.open_space(Space::Chats);
    }

    /// Opens a new temporary chat, or a regular one from a temporary draft.
    pub(crate) fn toggle_temporary_chat(&mut self) {
        if self.temporary_context() {
            self.open_space(Space::Chats);
        } else {
            self.open_space(Space::Temporary);
        }
    }

    /// Opens a new chat in `space`, creating it the first time.
    fn open_space(&mut self, space: Space) {
        let Some(root) = self.space_root(space) else {
            self.notify(crate::ui::toasts::Kind::Warning, NO_SCRATCH);
            return;
        };
        match self.space_project(space) {
            Some(project) => {
                if !self.chat_mode.spaces[space.index()].profile_written {
                    self.write_chat_profile(space, &root);
                }
                self.start_draft(Some(project.id));
            }
            None => {
                self.chat_mode.spaces[space.index()].pending_draft = true;
                self.select_thread(None);
                self.create_space(space, root);
            }
        }
    }

    /// Asks the server for `space`, in the folder `root`, unless that is on
    /// its way.
    fn create_space(&mut self, space: Space, root: String) {
        let state = &mut self.chat_mode.spaces[space.index()];
        if state.creating.is_some() {
            return;
        }
        let command_id = uuid::Uuid::new_v4().to_string();
        state.creating = Some(command_id.clone());
        // Temporary chats start on the chat space's model.
        let model = match space {
            Space::Chats => Value::Null,
            Space::Temporary => self
                .chats_project()
                .and_then(|p| p.default_model_selection)
                .unwrap_or(Value::Null),
        };
        self.dispatch(json!({
            "type": "project.create",
            "commandId": command_id,
            "projectId": uuid::Uuid::new_v4().to_string(),
            "title": space.title(),
            "workspaceRoot": root,
            "createWorkspaceRootIfMissing": true,
            "defaultModelSelection": model,
        }));
    }

    /// A new chat is on screen and the server has no chat space: it is asked
    /// for, once over a connection, so that the first message can go.
    fn prepare_chats(&mut self) {
        let wanted = self.chat_mode() && self.selected.is_none() && self.state.has_list();
        if !wanted || self.chat_mode.spaces[Space::Chats.index()].prepared {
            return;
        }
        let missing = self.known_space(Space::Chats).is_none();
        if let Some(root) = self.space_root(Space::Chats).filter(|_| missing) {
            self.chat_mode.spaces[Space::Chats.index()].prepared = true;
            self.create_space(Space::Chats, root);
        }
    }

    /// A new chat's message cannot leave, for want of the chat space: says
    /// why, and asks for it again.
    pub(crate) fn chats_not_ready(&mut self) {
        let root = self.space_root(Space::Chats);
        let why = match root {
            Some(_) => "The chats are still being set up: message not sent. Try again in a moment.",
            None => NO_SCRATCH,
        };
        self.notify(crate::ui::toasts::Kind::Warning, why);
        if let Some(root) = root {
            self.create_space(Space::Chats, root);
        }
    }

    fn write_chat_profile(&mut self, space: Space, root: &str) {
        self.chat_mode.spaces[space.index()].profile_written = true;
        self.send_request(
            format!("chat-profile:{}", space.index()),
            "projects.writeFile",
            json!({"cwd": root, "relativePath": PROFILE_PATH, "contents": space.profile()}),
        );
        // Temporary chats follow the custom instructions too.
        if space == Space::Temporary {
            self.share_instructions(root);
        }
    }

    /// The chat projects' creation and profile answers.
    pub(crate) fn chat_mode_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if let Some(index) = key.strip_prefix("chat-profile:") {
            if let Err(error) = result {
                if let Some(state) = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.chat_mode.spaces.get_mut(i))
                {
                    state.profile_written = false;
                }
                self.notify(
                    crate::ui::toasts::Kind::Error,
                    format!("Could not prepare the chat space: {error}"),
                );
            }
            return true;
        }
        let Some(space) = Space::ALL.into_iter().find(|space| {
            self.chat_mode.spaces[space.index()]
                .creating
                .as_ref()
                .is_some_and(|command| key == format!("project-mutation:{command}"))
        }) else {
            return false;
        };
        let state = &mut self.chat_mode.spaces[space.index()];
        state.creating = None;
        match result {
            Ok(_) => {
                if let Some(root) = self.space_root(space) {
                    self.write_chat_profile(space, &root);
                }
            }
            Err(error) => {
                state.pending_draft = false;
                self.notify(
                    crate::ui::toasts::Kind::Error,
                    format!("Could not create the chat space: {error}"),
                );
            }
        }
        true
    }

    /// The connection is gone, with the answers to come: a chat space being
    /// created is asked for again, by a new chat on screen or the next New
    /// chat. It opens if the server made it all the same.
    pub(crate) fn chat_spaces_lost(&mut self) {
        for state in &mut self.chat_mode.spaces {
            *state = SpaceState {
                pending_draft: state.pending_draft,
                ..Default::default()
            };
        }
    }

    /// Another server has chat spaces and chats of its own.
    pub(crate) fn forget_chat_spaces(&mut self) {
        self.chat_mode.spaces = Default::default();
        self.chat_mode.image_return.clear();
    }

    /// Opens the new chat once a created chat project reaches the shell, and
    /// deletes the temporary chats the user left.
    pub(crate) fn poll_chat_mode(&mut self) {
        self.close_code_tools();
        self.poll_chat_versions();
        self.poll_shared_instructions();
        self.poll_chat_projects();
        self.poll_chat_export();
        for space in Space::ALL {
            if self.chat_mode.spaces[space.index()].pending_draft
                && let Some(project) = self.space_project(space)
            {
                self.chat_mode.spaces[space.index()].pending_draft = false;
                self.start_draft(Some(project.id));
            }
        }
        if !self.connected() {
            return;
        }
        self.prepare_chats();
        // The open chat keeps all that came from the same first chat. One
        // the server does not list yet may be a new version of a chat just
        // left, so nothing goes until it does.
        let open = match self.selected.as_deref() {
            Some(id) if self.live_thread(id).is_none() => return,
            selected => selected.map(|id| self.first_chat(id)),
        };
        if let Some(first) = &open
            && self
                .current_thread()
                .is_some_and(|t| self.is_temporary_thread(&t))
        {
            self.chat_mode.opened.insert(first.clone());
        }
        for id in self.left_temporary_chats(open.as_deref()) {
            self.dispatch(crate::model::command("thread.delete", &id));
            self.chat_mode.deleted.insert(id);
        }
    }

    /// The temporary chats to delete, `open` being the first chat of the
    /// open one.
    fn left_temporary_chats(&self, open: Option<&str>) -> Vec<String> {
        let projects = self.state.projects.iter();
        let temporary: Vec<(&Thread, String)> = projects
            .filter(|project| self.is_temporary_chats(project))
            .flat_map(|project| self.state.threads.of_project(&project.id))
            .filter(|t| !self.chat_mode.deleted.contains(&t.id))
            .map(|t| (t.as_ref(), self.first_chat(&t.id)))
            .collect();
        let now = chrono::Utc::now();
        // Another client may use only a side chat, or a version.
        let in_use: HashSet<&str> = temporary
            .iter()
            .filter(|(t, _)| !stale(t, now))
            .map(|(_, first)| first.as_str())
            .collect();
        temporary
            .iter()
            .filter(|(t, first)| {
                // The server deletes a subagent and a side chat with the
                // chat above them.
                !t.is_subagent()
                    && !t.is_side_chat()
                    && open != Some(first.as_str())
                    && (self.chat_mode.opened.contains(first) || !in_use.contains(first.as_str()))
            })
            .map(|(t, _)| t.id.clone())
            .collect()
    }

    /// A chat's header: its title, and the panel controls while the panel
    /// is closed.
    pub(crate) fn chat_header(&mut self, ui: &mut Ui, rect: Rect, title: &str) {
        let left = self.titlebar_left(rect);
        let panel_header = self.panel_open() && self.current_thread().is_some();
        let mut right = if panel_header {
            rect.right() - theme::WORKSPACE_GUTTER
        } else {
            self.panel_controls(ui, rect.right())
        };
        let temporary = self.temporary_context();
        let project = self.open_chat_project();
        // A new chat can be made temporary, except in a project.
        if self.current_thread().is_none() && project.is_none() {
            let button = Rect::from_min_size(
                Pos2::new(right - 32.0, rect.center().y - 14.0),
                Vec2::splat(28.0),
            );
            if temporary {
                ui.painter()
                    .rect_filled(button, CornerRadius::same(8), theme::accent());
            }
            let tip = if temporary {
                "Turn off temporary chat"
            } else {
                "Temporary chat"
            };
            if widgets::icon_button(
                ui,
                button,
                "temporary-chat",
                "message-square-dashed",
                16.0,
                if temporary {
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                },
                tip,
            )
            .clicked()
            {
                self.toggle_temporary_chat();
            }
            right = button.left() - 4.0;
        }
        // An open chat can be exported.
        if let Some(thread) = self.current_thread() {
            let button = Rect::from_min_size(
                Pos2::new(right - 32.0, rect.center().y - 14.0),
                Vec2::splat(28.0),
            );
            if widgets::icon_button(
                ui,
                button,
                "export-chat",
                "download",
                16.0,
                theme::muted_foreground(),
                "Export as Markdown",
            )
            .clicked()
            {
                self.request_chat_export(&thread.id);
            }
            right = button.left() - 4.0;
        }
        let title = if temporary { "Temporary chat" } else { title };
        // A project's chat leads with the project, which opens its page.
        let mut left = left;
        if let Some(project) = &project {
            let draft = self.current_thread().is_none();
            let label_font = font(
                14.0,
                if draft {
                    Weight::Medium
                } else {
                    Weight::Regular
                },
            );
            let width = widgets::text_width(ui, &project.title, label_font.clone());
            let crumb = Rect::from_min_size(
                Pos2::new(left, rect.center().y - 12.0),
                Vec2::new(width + 1.0, 24.0),
            );
            let response = ui.interact(crumb, ui.id().with("chat-project-crumb"), Sense::click());
            widgets::text_in(
                ui,
                crumb,
                &project.title,
                label_font,
                if draft || response.hovered() {
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                },
            );
            if response.clicked() && !draft {
                self.open_project_page(&project.id);
            }
            if draft {
                return;
            }
            widgets::text_in(
                ui,
                Rect::from_min_size(
                    Pos2::new(crumb.right() + 8.0, rect.top()),
                    Vec2::new(12.0, rect.height()),
                ),
                "/",
                font(14.0, Weight::Regular),
                theme::muted_foreground(),
            );
            left = crumb.right() + 26.0;
        }
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(left, rect.top()),
                Pos2::new(right - 8.0, rect.bottom()),
            ),
            title,
            font(14.0, Weight::Medium),
            theme::foreground(),
        );
    }

    /// The header's Code | Chat switch, right of the wordmark.
    pub(crate) fn mode_switch(&mut self, ui: &mut Ui, rect: Rect) {
        // Pluto: a full-width segmented control under the header, its thumb
        // sliding between Code and Chat.
        let track = Rect::from_min_size(
            Pos2::new(rect.left() + 12.0, 52.0),
            Vec2::new(rect.width() - 25.0, 36.0),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(track, CornerRadius::same(10), theme::overlay(0.03));
        painter.rect_stroke(
            track,
            CornerRadius::same(10),
            egui::Stroke::new(1.0, theme::sidebar_border()),
            egui::StrokeKind::Inside,
        );
        let chat = self.chat_mode();
        let slide = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("mode-thumb"), chat, 0.18);
        let half = (track.width() - 6.0) / 2.0;
        let segment = |index: f32| {
            Rect::from_min_size(
                Pos2::new(track.left() + 3.0 + half * index, track.top() + 3.0),
                Vec2::new(half, 30.0),
            )
        };
        painter.rect_filled(segment(slide), CornerRadius::same(7), theme::row_active());
        let label_font = font(13.0, Weight::Medium);
        for (index, (label, icon)) in [("Code", "code-xml"), ("Chat", "message-circle")]
            .into_iter()
            .enumerate()
        {
            let rect = segment(index as f32);
            let active = (index == 1) == chat;
            let response = ui.interact(rect, ui.id().with(("mode", index)), Sense::click());
            widgets::name_button(&response, label);
            crate::ui::settings_parts::show_focus(ui, &response, rect.shrink(1.0), 6);
            let color = if active || response.hovered() {
                theme::sidebar_foreground()
            } else {
                theme::sidebar_muted()
            };
            let text_width = widgets::text_width(ui, label, label_font.clone());
            let start = rect.center().x - (14.0 + 7.0 + text_width) / 2.0;
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(start, rect.center().y - 7.0), Vec2::splat(14.0)),
                14.0,
                color,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(start + 21.0, rect.top()),
                    Pos2::new(start + 22.0 + text_width, rect.bottom()),
                ),
                label,
                label_font.clone(),
                color,
            );
            if response.clicked() {
                self.set_chat_mode(index == 1);
            }
        }
    }

    /// The search field under "New chat", filtering the chats by day.
    fn chat_search_row(&mut self, ui: &mut Ui, rect: Rect) {
        let left = rect.left();
        let width = rect.width() - 1.0 - 16.0;
        let search_top = crate::ui::sidebar::NEW_TOP + 34.0;
        theme::paint_icon(
            ui,
            "search",
            Rect::from_min_size(Pos2::new(left + 18.0, search_top + 9.0), Vec2::splat(16.0)),
            16.0,
            theme::sidebar_icon(),
        );
        let input_rect = Rect::from_min_size(
            Pos2::new(left + 44.0, search_top + 6.5),
            Vec2::new(width - 44.0, 21.0),
        );
        let mut search_ui = ui.new_child(egui::UiBuilder::new().max_rect(input_rect));
        search_ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font(14.0, Weight::Medium))
                .text_color(theme::sidebar_foreground())
                .hint_text(
                    egui::RichText::new("Search chats")
                        .font(font(14.0, Weight::Medium))
                        .color(theme::sidebar_muted()),
                )
                .desired_width(input_rect.width()),
        );
    }

    /// Chat mode's sidebar: a new chat, its search, and the chats by day.
    pub(crate) fn chat_sidebar(&mut self, ui: &mut Ui, rect: Rect) {
        let left = rect.left();
        if Self::sidebar_new_row(ui, rect, "New chat") {
            self.new_chat();
        }
        self.chat_search_row(ui, rect);

        // The chats, newest first, by day.
        let query = self.search.trim().to_owned();
        let roots = if query.is_empty() {
            Default::default()
        } else {
            self.version_roots()
        };
        let root = |id: &str| roots.get(id).map_or(id, String::as_str).to_owned();
        let found = self.thread_search(ui.ctx(), Seeker::ChatSidebar, &query);
        let searching = found.is_none();
        let found = found.unwrap_or_default();
        // A conversation shows its best-ranked excerpt.
        let excerpts: std::collections::HashMap<String, &(String, Match)> = found
            .iter()
            .rev()
            .map(|found| (root(&found.0), found))
            .collect();
        let chats: Vec<std::sync::Arc<Thread>> = self
            .chat_threads()
            // A project's chats live on its page, and a search finds them too.
            .filter(|t| {
                t.archived_at.is_none()
                    && t.is_listed()
                    && self.in_mode(t)
                    && !(query.is_empty() && self.is_project_chat_thread(t))
            })
            .cloned()
            .collect();
        // One entry per conversation, whatever its versions; a search keeps
        // those whose title or messages match.
        let mut conversations = self.chat_conversations(chats);
        if !query.is_empty() {
            conversations
                .retain(|(t, _)| named(&t.title, &query) || excerpts.contains_key(&root(&t.id)));
        }
        // One found by its messages alone shows the one that matched.
        let excerpts: std::collections::HashMap<String, &(String, Match)> = conversations
            .iter()
            .filter(|(t, _)| !named(&t.title, &query))
            .filter_map(|(t, _)| Some((t.id.clone(), *excerpts.get(&root(&t.id))?)))
            .collect();
        let at = |t: &Thread| {
            t.latest_user_message_at
                .clone()
                .unwrap_or_else(|| t.updated_at.clone())
        };
        // Pinned chats lead, under their own heading.
        let pinned: std::collections::HashSet<String> = conversations
            .iter()
            .filter(|(_, pinned)| *pinned)
            .map(|(t, _)| t.id.clone())
            .collect();
        let mut chats: Vec<std::sync::Arc<Thread>> =
            conversations.into_iter().map(|(t, _)| t).collect();
        chats.sort_by_key(|t| (!pinned.contains(&t.id), std::cmp::Reverse(at(t))));
        let now = chrono::Local::now();
        let list = Rect::from_min_max(
            Pos2::new(left, crate::ui::sidebar::NEW_TOP + 72.0),
            Pos2::new(rect.right() - 1.0, rect.bottom() - 48.0),
        );
        let mut open = None;
        let mut open_found = None;
        let mut menu = None;
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("chat-list")
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                // Pluto's chat projects lead the list (`chat_projects`).
                if query.is_empty() {
                    self.chat_projects_section(ui, list.width());
                }
                if chats.is_empty() {
                    let text = if query.is_empty() {
                        "No chats yet"
                    } else if searching {
                        "Searching…"
                    } else {
                        "No matching chats"
                    };
                    let (row, _) =
                        ui.allocate_exact_size(Vec2::new(list.width(), 36.0), Sense::hover());
                    widgets::text_in(
                        ui,
                        Rect::from_min_max(Pos2::new(row.left() + 16.0, row.top() + 8.0), row.max),
                        text,
                        font(13.0, Weight::Regular),
                        theme::sidebar_muted(),
                    );
                }
                let mut group = "";
                for thread in &chats {
                    let label = if pinned.contains(&thread.id) {
                        "Pinned"
                    } else {
                        day_group(&at(thread), now)
                    };
                    if label != group {
                        group = label;
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(list.width(), GROUP), Sense::hover());
                        widgets::text_in(
                            ui,
                            Rect::from_min_max(
                                Pos2::new(rect.left() + 16.0, rect.top() + 8.0),
                                rect.max,
                            ),
                            label,
                            font(12.0, Weight::Medium),
                            theme::sidebar_muted(),
                        );
                    }
                    let found = excerpts.get(&thread.id);
                    let excerpt = found.map(|(_, found)| excerpt_around(&found.snippet, &query));
                    // A chat found in a project says which.
                    let project = (!query.is_empty() && self.is_project_chat_thread(thread))
                        .then(|| self.state.project(&thread.project_id))
                        .flatten()
                        .map(|project| project.title.clone());
                    let lines = [("folder", project), ("", excerpt)];
                    let lines = lines
                        .into_iter()
                        .filter_map(|(icon, line)| Some((icon, line?)));
                    let lines: Vec<(&str, String)> = lines.collect();
                    let height = ROW + LINE * lines.len() as f32;
                    let (row, response) =
                        ui.allocate_exact_size(Vec2::new(list.width(), height), Sense::click());
                    let item = Rect::from_min_max(
                        Pos2::new(row.left() + 8.0, row.top() + 1.0),
                        Pos2::new(row.right() - 8.0, row.bottom() - 1.0),
                    );
                    let selected = self.selected.as_deref() == Some(thread.id.as_str());
                    crate::ui::settings_parts::show_focus(ui, &response, item, 8);
                    if selected {
                        crate::app::panes::mark_current(&response);
                        ui.painter()
                            .rect_filled(item, CornerRadius::same(8), theme::row_active());
                    } else if response.hovered() {
                        ui.painter().rect_filled(
                            item,
                            CornerRadius::same(8),
                            theme::alpha(theme::sidebar_foreground(), 0.06),
                        );
                    }
                    let mut text_right = item.right() - 10.0;
                    if thread.is_running() {
                        ui.painter().circle_filled(
                            Pos2::new(item.right() - 14.0, item.center().y),
                            3.0,
                            theme::primary(),
                        );
                        text_right -= 14.0;
                    }
                    // The title, above the project and the message found.
                    let band = if lines.is_empty() {
                        item
                    } else {
                        Rect::from_min_max(item.min, Pos2::new(item.right(), item.top() + 28.0))
                    };
                    let mut below = Rect::from_min_max(
                        Pos2::new(item.left() + 10.0, band.bottom() - 4.0),
                        Pos2::new(text_right, band.bottom() + 16.0),
                    );
                    let mut name = thread.title.clone();
                    for (icon, line) in &lines {
                        let mut left = below.left();
                        if !icon.is_empty() {
                            let icon_rect = Rect::from_min_size(
                                Pos2::new(left, below.center().y - 6.0),
                                Vec2::splat(12.0),
                            );
                            theme::paint_icon(ui, icon, icon_rect, 12.0, theme::sidebar_icon());
                            left += 16.0;
                        }
                        widgets::text_in(
                            ui,
                            Rect::from_min_max(Pos2::new(left, below.top()), below.max),
                            line,
                            font(12.0, Weight::Regular),
                            theme::sidebar_muted(),
                        );
                        below = below.translate(Vec2::new(0.0, LINE));
                        name.push_str(", ");
                        name.push_str(line);
                    }
                    widgets::name_button(&response, &name);
                    // "Rename thread" edits the title in place.
                    let title = Rect::from_min_max(
                        Pos2::new(band.left() + 6.0, band.top() + 2.0),
                        Pos2::new(text_right, band.bottom() - 2.0),
                    );
                    if !self.rename_editor(ui, &thread.id, title) {
                        widgets::text_in(
                            ui,
                            Rect::from_min_max(
                                Pos2::new(band.left() + 10.0, band.top()),
                                Pos2::new(text_right, band.bottom()),
                            ),
                            &thread.title,
                            font(14.0, Weight::Regular),
                            if selected {
                                theme::sidebar_foreground()
                            } else {
                                theme::alpha(theme::sidebar_foreground(), 0.85)
                            },
                        );
                    }
                    if response.clicked() {
                        match found {
                            // At the message, in the version that has it.
                            Some((
                                thread,
                                Match {
                                    message_id: Some(message),
                                    ..
                                },
                            )) => {
                                open_found = Some((thread.clone(), message.clone()));
                            }
                            _ => open = Some(thread.id.clone()),
                        }
                    }
                    if response.secondary_clicked()
                        && let Some(at) = response.interact_pointer_pos()
                    {
                        menu = Some((thread.id.clone(), at));
                    }
                }
            });
        if let Some((thread, message)) = open_found {
            self.open_found(&thread, &message, &query);
        } else if let Some(id) = open {
            self.select_thread(Some(id));
        }
        if let Some((id, at)) = menu {
            self.open_thread_menu(&id, at);
        }
        self.chat_project_menu(ui);
    }
}

/// A temporary chat left behind: not working, untouched for `STALE`.
fn stale(thread: &Thread, now: chrono::DateTime<chrono::Utc>) -> bool {
    !thread.is_running()
        && crate::timeline::parse_time(&thread.updated_at).is_some_and(|at| now - at > STALE)
}

/// Fuzzing's entry point (`crate::fuzzing::client_text`): a search hit's excerpt.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz(snippet: &str, query: &str) {
    let _ = excerpt_around(snippet, query);
}

/// Chats on a fake connection, for the tests of the chat modules.
#[cfg(test)]
pub(crate) mod fixture {
    use std::sync::mpsc::{Receiver, SyncSender};

    use super::*;
    use crate::protocol::{Action, Connection, Event};

    /// The app, what it sends, and the events' end, which keeps the
    /// connection open.
    pub(crate) type Chats = (
        egui_kittest::Harness<'static, App>,
        Receiver<Action>,
        SyncSender<Event>,
    );

    /// A synchronized app with the chat space (`chats`), the temporary chats
    /// (`temporary`), and an open and an archived chat project (`open`,
    /// `archived`).
    pub(crate) fn chats(threads: &[Value]) -> Chats {
        let mut harness = crate::app::offline_harness();
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        show(app, threads);
        let (connection, actions, events) = Connection::fake(crate::repaint(&ctx));
        app.use_connection_for_tests(connection);
        (harness, actions, events)
    }

    /// Replaces the threads the server lists.
    pub(crate) fn show(app: &mut App, threads: &[Value]) {
        let config = json!({"type": "snapshot", "config": {"scratchWorkspaceRoot": "/x/scratch"}});
        let project = |id: &str, folder: &str| json!({"id": id, "title": id, "workspaceRoot": format!("/x/{folder}")});
        let mut archived = project("archived", "chat-projects/a");
        archived["archivedAt"] = json!("2026-01-01T00:00:00.000Z");
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [project("chats", "chats"), project("temporary", "temporary-chats"),
                project("open", "chat-projects/o"), archived],
            "threads": threads}});
        app.load_offline(&config, &shell).unwrap();
    }

    /// A chat of `project`, idle and last used now; `more` replaces its
    /// fields.
    pub(crate) fn chat(id: &str, project: &str, more: Value) -> Value {
        let now = crate::model::now_iso();
        let mut chat = json!({"id": id, "projectId": project, "title": id, "status": "completed",
            "createdAt": now, "updatedAt": now, "latestUserMessageAt": now,
            "latestRunId": format!("{id}-last"), "lineage": {"rootThreadId": id}});
        for (key, value) in more.as_object().unwrap() {
            chat[key] = value.clone();
        }
        chat
    }

    /// What makes a thread a fork of `source`, at its run `run`.
    pub(crate) fn fork(source: &str, run: &str) -> Value {
        json!({"lineage": {"parentThreadId": source, "relationshipToParent": "fork",
                "rootThreadId": source},
            "forkedFrom": {"type": "run", "threadId": source, "runId": run}})
    }

    /// What makes a thread a side chat of `parent`: opened at `run`, or
    /// during the parent's first turn, which leaves nothing to fork from.
    pub(crate) fn side(parent: &str, run: Option<&str>) -> Value {
        let mut side = fork(parent, run.unwrap_or_default());
        side["lineage"]["sideChat"] = json!(true);
        if run.is_none() {
            side["forkedFrom"] = Value::Null;
        }
        side
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{chat, chats, fork, show, side};
    use super::*;
    use crate::protocol::Action;

    /// The threads the app asked the server to delete since the last look.
    fn deleted(actions: &std::sync::mpsc::Receiver<Action>) -> Vec<String> {
        let mut ids: Vec<String> = actions
            .try_iter()
            .filter_map(|action| match action {
                Action::Dispatch(command) if command["type"] == "thread.delete" => {
                    Some(command["threadId"].as_str().unwrap().to_owned())
                }
                _ => None,
            })
            .collect();
        ids.sort();
        ids
    }

    /// Opens each thread in turn, letting the app sweep after each.
    fn open(app: &mut App, ids: &[&str]) {
        for id in ids {
            app.select_thread(Some((*id).to_owned()));
            app.poll_chat_mode();
        }
    }

    #[test]
    fn a_temporary_chat_stays_while_what_it_holds_is_open() {
        let agent = |parent: &str| {
            json!({"lineage": {"parentThreadId": parent,
            "relationshipToParent": "subagent", "rootThreadId": "T"}})
        };
        let threads = [
            chat("T", "temporary", json!({})),
            // Opened during the first turn of what they were asked from.
            chat("S", "temporary", side("T", None)),
            chat("SS", "temporary", side("S", None)),
            chat("late", "temporary", side("T", Some("t1"))),
            chat("agent", "temporary", agent("SS")),
            // Ordinary forks, of the chat and of a side chat.
            chat("fork", "temporary", fork("T", "t1")),
            chat("aside-fork", "temporary", fork("SS", "s1")),
            chat("kept", "chats", json!({})),
        ];
        for id in ["S", "SS", "late", "agent", "fork", "aside-fork"] {
            let (mut harness, actions, _events) = chats(&threads);
            let app = harness.state_mut();
            open(app, &["T", id, id]);
            assert_eq!(deleted(&actions), [""; 0], "{id} is open");
            // Back to the chat, then out of it: the chats go, and the server
            // deletes their side chats and subagents with them.
            open(app, &["T"]);
            assert_eq!(deleted(&actions), [""; 0], "back from {id}");
            open(app, &[id, "kept"]);
            assert_eq!(deleted(&actions), ["T", "aside-fork", "fork"], "left {id}");
            open(app, &["kept"]);
            assert_eq!(deleted(&actions), [""; 0], "asked once");
        }
    }

    #[test]
    fn a_side_chat_whose_parent_is_unknown_holds_no_other_chat() {
        let mut lost = side("T", None);
        lost["lineage"]["parentThreadId"] = Value::Null;
        let threads = [
            chat("T", "temporary", json!({})),
            chat("lost", "temporary", lost),
            chat("orphan", "temporary", side("gone", None)),
        ];
        for id in ["lost", "orphan"] {
            let (mut harness, actions, _events) = chats(&threads);
            open(harness.state_mut(), &["T", id]);
            assert_eq!(deleted(&actions), ["T"], "{id}");
        }
    }

    #[test]
    fn a_new_version_of_a_temporary_chat_keeps_it_before_the_server_lists_it() {
        let chat_t = chat("T", "temporary", json!({}));
        let (mut harness, actions, _events) = chats(std::slice::from_ref(&chat_t));
        let app = harness.state_mut();
        open(app, &["T", "new"]);
        assert_eq!(deleted(&actions), [""; 0]);
        show(app, &[chat_t, chat("new", "temporary", fork("T", "t1"))]);
        open(app, &["new"]);
        assert_eq!(deleted(&actions), [""; 0]);
    }

    #[test]
    fn a_temporary_chat_is_left_behind_only_with_all_it_holds() {
        let old = "2026-01-01T00:00:00.000Z";
        let parent = chat("T", "temporary", json!({"updatedAt": old}));
        let aside = |more: Value| {
            let mut aside = chat("S", "temporary", side("T", None));
            for (key, value) in more.as_object().unwrap() {
                aside[key] = value.clone();
            }
            aside
        };
        for (more, gone) in [
            // Another client uses the side chat now, or it still works.
            (json!({}), false),
            (json!({"updatedAt": old, "status": "running"}), false),
            (json!({"updatedAt": old}), true),
        ] {
            let (mut harness, actions, _events) = chats(&[parent.clone(), aside(more)]);
            harness.state_mut().poll_chat_mode();
            let left: &[&str] = if gone { &["T"] } else { &[] };
            assert_eq!(deleted(&actions), left);
        }
    }

    #[test]
    fn only_idle_temporary_chats_are_stale() {
        let now = chrono::Utc::now();
        let at = |hours: i64| {
            (now - chrono::Duration::hours(hours))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        };
        let mut thread = Thread {
            updated_at: at(13),
            status: "idle".into(),
            ..Default::default()
        };
        assert!(stale(&thread, now));
        thread.updated_at = at(1);
        assert!(!stale(&thread, now));
    }

    #[test]
    fn excerpts_start_near_the_match() {
        let snippet = "…à Osaka, goûte les crêpes japonaises soufflées chez Gram";
        assert_eq!(
            excerpt_around(snippet, "crêpe"),
            "…goûte les crêpes japonaises soufflées chez Gram"
        );
        assert_eq!(excerpt_around("Une crêpe", "CRÊPE"), "Une crêpe");
        assert_eq!(excerpt_around("ab", "abc"), "ab");
        // Several words, and an accent left out.
        assert_eq!(
            excerpt_around(snippet, "japonaises crepes"),
            "…goûte les crêpes japonaises soufflées chez Gram"
        );
    }

    #[test]
    fn only_the_temporary_profile_leaves_memory_out() {
        let profile = |space: Space| serde_json::from_str::<Value>(space.profile()).unwrap();
        assert_eq!(profile(Space::Chats), json!({"version": 1}));
        assert_eq!(
            profile(Space::Temporary),
            json!({"version": 1, "temporary": true})
        );
        assert_ne!(Space::Chats.folder(), Space::Temporary.folder());
    }

    #[test]
    fn chats_group_by_day() {
        let now = chrono::Local::now();
        let ago = |days: i64| (now - chrono::Duration::days(days)).to_rfc3339();
        assert_eq!(day_group(&ago(0), now), "Today");
        assert_eq!(day_group(&ago(1), now), "Yesterday");
        assert_eq!(day_group(&ago(5), now), "Previous 7 days");
        assert_eq!(day_group(&ago(20), now), "Previous 30 days");
        assert_eq!(day_group(&ago(90), now), "Older");
    }
}
