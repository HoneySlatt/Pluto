use std::sync::Arc;

use eframe::egui::{self, Pos2, Rect};
use pluto_core::repositories;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::highlight::Highlighter;
use crate::model::{Project, State, Thread};
use crate::protocol::{Action, Event, Route};
use crate::theme;
use crate::timeline::Expansion;
use layout::{Layout, Place};
use pluto_core::server_link::{REQUEST_ENDED, ServerLink, TOO_MANY};

mod layout;
pub(crate) mod panes;
mod replies;
mod waiting;
pub(crate) use replies::not_done;

/// How many times a thread whose subscription failed is subscribed to again.
const THREAD_RETRIES: u8 = 3;

/// Why nothing leaves while the server refuses the key: no try is on its way to wait for.
pub(crate) const KEY_REFUSED: &str = "The server refused this client's key. Message not sent.";

/// How long a server is out of reach before the composer's notice says so.
pub(crate) const LOST_SHOWS: std::time::Duration = std::time::Duration::from_secs(2);
/// And before the notice offers another server.
pub(crate) const LOST_OFFERS_ANOTHER: std::time::Duration = std::time::Duration::from_secs(20);

fn reconnected_toast() -> crate::ui::toasts::Toast {
    let mut toast = crate::ui::toasts::Toast::new(crate::ui::toasts::Kind::Success, "Reconnected");
    toast.timeout = Some(3.0);
    toast
}

/// "192.168.1.20:3774" from "http://192.168.1.20:3774/".
pub(crate) fn server_host(server: &str) -> String {
    let server = server.trim();
    server
        .split_once("://")
        .map_or(server, |(_, rest)| rest)
        .trim_end_matches('/')
        .to_owned()
}

const NOT_CONNECTED: &str = "Not connected: message not sent. Reconnecting to the environment; try again once it is connected.";

pub struct App {
    /// The thread shown in the right panel beside the main one (`app/panes.rs`).
    pub(crate) panes: panes::Panes,
    /// The side chats being started or deleted (`ui/side_chat.rs`).
    pub(crate) side_chats: crate::ui::side_chat::SideChats,
    /// The Subagents surface (`ui/subagents.rs`).
    pub(crate) subagents: crate::ui::subagents::SubagentsPanel,
    pub(crate) screen: Screen,
    pub(crate) connect: ConnectForm,
    /// The server in use, the connection to it and when a lost one is tried
    /// again. Until it synchronized, commands fail at once and subscriptions
    /// wait (`send`).
    pub(crate) link: ServerLink,
    /// A sidebar row being dragged, this frame's sections and the
    /// composer's rect (`ui/sidebar_drag.rs`).
    pub(crate) sidebar_drag: Option<crate::ui::sidebar_drag::Drag>,
    pub(crate) sidebar_zones: Vec<(crate::ui::sidebar_drag::Zone, Rect)>,
    /// The action sweep, and this frame's rows in sidebar order.
    pub(crate) sidebar_sweep: Option<crate::ui::sidebar_sweep::Sweep>,
    pub(crate) sidebar_rows: Vec<(String, crate::ui::sidebar_drag::Zone, Rect)>,
    pub(crate) composer_rect: Option<Rect>,
    /// `subscribeProjectClones`: whether it is open, and the snapshots.
    pub(crate) clones_streaming: bool,
    /// Prompt links: from later launches, and those waiting to connect.
    pub(crate) link_inbox: Option<std::sync::mpsc::Receiver<String>>,
    pub(crate) pending_links: Vec<String>,
    /// `subscribeWorktreeSetup`: the held snapshot by thread, and the
    /// threads subscribed.
    pub(crate) worktree_setups:
        std::collections::HashMap<String, crate::worktree_setup::WorktreeSetup>,
    pub(crate) worktree_streams: std::collections::HashSet<String>,
    /// The messages whose worktree could not be made, by run.
    pub(crate) resent: std::collections::HashMap<String, crate::ui::worktree_setup::Resent>,
    /// Threads whose Compact chip is turned off (`fullHistoryThreadKeys`).
    pub(crate) keep_full_history: std::collections::HashSet<String>,
    pub(crate) clones: Vec<Value>,
    /// `ProjectCloneToastCoordinator`'s toasts: by project, the toast, what
    /// it shows and its phase.
    pub(crate) clone_toasts: std::collections::HashMap<String, (u64, String, String)>,
    /// The permission notices shown this run.
    permission_notice_shown: std::collections::HashSet<String>,
    /// Panel tabs closed, newest first, with their thread.
    /// Closed panel tabs by thread, newest first; a browser tab keeps its
    /// page's address.
    pub(crate) closed_views: Vec<(String, PanelTab, Option<String>)>,
    /// Ctrl+Q's hold (`ui/quit_hold.rs`).
    pub(crate) quit_hold: crate::ui::quit_hold::QuitHold,
    /// What the last parks can undo (`ui/undo.rs`).
    pub(crate) undo: crate::ui::undo::Undo,
    /// Commands whose receipt something waits on (`ui/park.rs`).
    pub(crate) pending_commands: std::collections::HashMap<String, crate::ui::park::Continuation>,
    /// The open thread's move once its park shows (`ui/park.rs`).
    pub(crate) advance: Option<crate::ui::park::Advance>,
    /// "Some requests are slow" while any is.
    slow_toast: Option<u64>,
    /// "Restoring your threads…" while the server migrates them.
    migration_toast: Option<u64>,
    /// When "Keybindings updated" last showed (a 2 s cooldown).
    keybindings_toast_at: Option<std::time::Instant>,
    /// The server the shell came from: connecting to another one clears it.
    shell_server: Option<String>,
    /// Whether the window had the focus last frame: coming back checks the
    /// connection (`Action::Ping`).
    pub(crate) focused: bool,
    /// The window's size when not maximized, and whether it is: written at
    /// exit for the next start (`saved_window`).
    window: Option<([f32; 2], bool)>,
    /// The streams open, by key, opened again after a reconnection.
    pub(crate) streams: Vec<(String, &'static str, Value)>,
    /// Failures of what was not sent: without a synchronized connection, or to
    /// a thread that left. Handled with the server's events.
    local_failures: Vec<Event>,
    pub(crate) state: State,
    pub(crate) selected: Option<String>,
    /// The open and followed threads whose subscription failed before the
    /// server had created them (a launch and its subscription race), with the
    /// attempts made and whether a new one is due once the shell lists the
    /// thread.
    thread_retry: std::collections::BTreeMap<String, (u8, bool)>,
    /// Which composer each request and command on its way came from.
    replies: replies::Replies,
    /// Project of the open new-thread draft; `None` follows the latest project.
    pub(crate) draft_project_id: Option<String>,
    /// The open new-thread draft's composer key (`draft`, `draft:<id>`), and
    /// whether it was opened from the sidebar's draft rows.
    pub(crate) draft_key: String,
    pub(crate) draft_listed: bool,
    /// A draft row's menu, by draft key.
    pub(crate) draft_menu: Option<(String, crate::ui::context_menu::State)>,
    /// `draftFanoutStateAtom`: the models a draft starts at once, by draft
    /// key (two or more; in memory only), and whether the open picker takes
    /// Shift+click for them.
    pub(crate) fanout: std::collections::HashMap<String, Vec<crate::model::ModelSelection>>,
    pub(crate) fanout_picking: bool,
    /// Where the open draft starts, when picked (`DraftThreadEnvMode`):
    /// `local` or `worktree`, by project.
    pub(crate) draft_env_mode: Option<(String, String)>,
    pub(crate) draft_workspace: Option<crate::ui::branch_picker::DraftWorkspace>,
    pub(crate) branch_picker: crate::ui::branch_picker::BranchPicker,
    pub(crate) composer: String,
    /// The composer (`composer_key`) that what is being written is for:
    /// `send_message` sends it nowhere else.
    pub(crate) composer_owner: String,
    /// Images attached to the composer, sent with the next message.
    pub(crate) composer_images: Vec<crate::ui::attachments::ComposerImage>,
    /// Files attached to the composer, uploading or uploaded.
    pub(crate) composer_files: Vec<crate::ui::attachments::ComposerFile>,
    pub(crate) file_uploads: crate::ui::attachments::Uploads,
    /// Uploads that no message will send, until the server says that they are gone.
    pub(crate) unwanted_uploads: std::collections::HashSet<String>,
    /// The prompt recalled with the arrows, and the thread it came from.
    pub(crate) prompt_recall: Option<(String, crate::ui::prompt_history::Position)>,
    /// Clipboard and dropped images read off the UI thread.
    pub(crate) incoming_images: crate::ui::attachments::Incoming,
    /// Settings → Appearance typography.
    pub(crate) typography: crate::ui::typography::Typography,
    /// The expanded image preview.
    pub(crate) lightbox: Option<crate::ui::lightbox::Lightbox>,
    /// A video attachment opened large (its player key and name).
    pub(crate) video_overlay: Option<(String, String)>,
    /// Messages on their way: waiting for their images to persist
    /// (`persist:<message id>`) or for a command's receipt (`after:<command id>`).
    pub(crate) turn_sends: std::collections::HashMap<String, crate::ui::composer::TurnSend>,
    /// The drafts of the composers not open, and of the messages on their way.
    pub(crate) drafts: crate::ui::drafts::Drafts,
    /// Writes the client's own files beside its settings, off this thread.
    pub(crate) file_writer: crate::persist::Writer,
    block_turn_starts: bool,
    /// The next toast: its kind and text (`notify`).
    pub(crate) status: Option<(crate::ui::toasts::Kind, String)>,
    pub(crate) expansion: Expansion,
    pub(crate) settled_expanded: bool,
    pub(crate) snoozed_expanded: bool,
    pub(crate) keep_scroll: bool,
    pub(crate) timeline_view: crate::ui::timeline_view::TimelineView,
    pub(crate) open_menu: Option<String>,
    /// The docked sidebar is shown (`SidebarProvider`'s `open`).
    pub(crate) sidebar_open: bool,
    /// Below `md` the sidebar is a sheet over the workspace (`openMobile`).
    pub(crate) sidebar_sheet_open: bool,
    /// The window is narrower than `md` (768px, `useIsMobile`).
    pub(crate) mobile: bool,
    pub(crate) composer_selection: std::collections::HashMap<String, crate::model::ModelSelection>,
    /// The options a draft's fallback model was given, by composer key: that picks no model.
    pub(crate) fallback_options: std::collections::HashMap<String, crate::model::ModelSelection>,
    /// The last models picked, for new drafts (`stickyModelSelectionByProvider`
    /// and `stickyActiveProvider`), by space: `code`, or Pluto's `chat`.
    pub(crate) sticky_models: std::collections::HashMap<String, crate::ui::pickers::StickyModel>,
    pub(crate) composer_runtime: std::collections::HashMap<String, String>,
    /// The composer's interaction mode (plan or default) by composer key.
    pub(crate) composer_interaction: std::collections::HashMap<String, String>,
    /// The running turn's task drawer is open, for this thread.
    /// The composer's "/", "@" and "$" menu.
    pub(crate) command_menu: crate::ui::command_menu::MenuState,
    /// The composer's context records (terminal excerpts), by context id.
    pub(crate) composer_contexts: Vec<serde_json::Value>,
    /// A sent terminal excerpt's popover: its chip's rect and record.
    pub(crate) bubble_popover: Option<(eframe::egui::Rect, serde_json::Value)>,
    /// User messages opened past their fold, and their measured text sizes
    /// by (message, text length, width).
    pub(crate) expanded_user_messages: std::collections::HashSet<String>,
    pub(crate) user_text_sizes: std::collections::HashMap<(String, usize, u32), eframe::egui::Vec2>,
    /// The source hosts of each run's answer in the open thread, for the
    /// state revision and the thread they were read at (`answer_sources`).
    pub(crate) answer_sources: (
        u64,
        Option<String>,
        std::collections::HashMap<String, Arc<std::collections::HashSet<String>>>,
    ),
    pub(crate) tasks_open: bool,
    /// The queued messages' banner above the composer.
    pub(crate) queue: crate::ui::queue::QueueUi,
    /// MCP apps hosted in the chat.
    pub(crate) mcp_apps: crate::ui::mcp_apps::McpApps,
    /// The thread details card's paging and folds.
    pub(crate) thread_details: crate::ui::thread_details::DetailsState,
    /// The threads' messages searched (`orchestration.searchThreads`), by the
    /// palette and by the chats' sidebar.
    pub(crate) thread_search: [crate::ui::thread_search::ThreadSearch; 2],
    /// Storage cleanup's last report (`server.getStorageCleanupReport`), the
    /// stream asked, and a manual run in flight.
    pub(crate) storage_report: Option<serde_json::Value>,
    /// Settings → Scheduled Tasks.
    pub(crate) scheduled: crate::ui::scheduled_tasks::ScheduledTasks,
    pub(crate) storage_stream: bool,
    pub(crate) storage_running: bool,
    pub(crate) tasks_thread: Option<String>,
    pub(crate) picker_provider: Option<String>,
    pub(crate) picker_query: String,
    pub(crate) picker_legacy_open: bool,
    /// A `modelPicker.jump.N` press (1-based) for the open model picker.
    pub(crate) picker_jump: Option<usize>,
    /// A `modelPicker.previousProvider` (-1) or `nextProvider` (1) press.
    pub(crate) picker_cycle: Option<i32>,
    /// The composer's mode and effort controls as last drawn (their menu
    /// ids), for `composer.mode` and `composer.effort`.
    pub(crate) composer_controls: (Option<&'static str>, Option<&'static str>),
    /// The threads opened before and after the open one (`navigation.back`
    /// and `navigation.forward`, the browser history upstream).
    pub(crate) nav_back: Vec<Option<String>>,
    pub(crate) recent: crate::ui::recent_threads::RecentThreads,
    pub(crate) nav_forward: Vec<Option<String>>,
    pub(crate) navigating: bool,
    /// Edit from here: its dialog, then the rollback on its way.
    pub(crate) rewind: Option<crate::ui::rewind::Rewind>,
    /// The rewinds other threads still wait for, one each at most.
    pub(crate) other_rewinds: Vec<crate::ui::rewind::Rewind>,
    /// Composer notices dismissed for the run, by id.
    pub(crate) dismissed_notices: std::collections::HashSet<String>,
    /// Branch notices shown once (they stay while the mismatch lasts), and
    /// the thread whose branch is being restored.
    pub(crate) revealed_notices: std::cell::RefCell<std::collections::HashSet<String>>,
    /// The way the next send goes, from its keys.
    pub(crate) send_intent: Option<crate::ui::composer::SendIntent>,
    /// Threads started in the background, until the server takes them.
    pub(crate) background_launches: std::collections::HashSet<String>,
    /// Secret request cards' fields (`ui/secret_request.rs`).
    pub(crate) secrets: crate::ui::secret_request::Secrets,
    /// The API keys kept out of the composers' texts, each with its composer and server.
    pub(crate) pasted_keys: crate::ui::composer::pasted_keys::PastedKeys,
    /// Link, move and report requests' cards (`ui/agent_requests.rs`).
    pub(crate) agent_requests: crate::ui::agent_requests::AgentRequests,
    /// The sign-in to an MCP server under way (`ui/chat/mcp_sign_in.rs`).
    pub(crate) mcp_sign_ins: crate::ui::chat::mcp_sign_in::McpSignIns,
    /// Settings → Tools: the MCP servers (`ui/tools_settings.rs`).
    pub(crate) tools: crate::ui::tools_settings::ToolsSettings,
    /// Groups, tags and snooze options, and the sidebar's rows (`ui/organize.rs`).
    pub(crate) organize: crate::ui::organize::Organize,
    pub(crate) deleted_threads: crate::ui::deleted_threads::DeletedThreads,
    /// Adding projects and moving threads between them (`ui/project_requests.rs`).
    pub(crate) projects: crate::ui::project_requests::ProjectRequests,
    /// The folders of each project beside its own (`ui/project_folders.rs`).
    pub(crate) folders: crate::ui::project_folders::ProjectFolders,
    /// The commands that make a project's worktrees, and their approval (`ui/worktree_layout.rs`).
    pub(crate) worktree_layout: crate::ui::worktree_layout::WorktreeLayout,
    /// What each project's new worktrees were last made of (`ui/new_worktree.rs`).
    pub(crate) new_worktrees: crate::ui::new_worktree::NewWorktrees,
    /// Settings → Connections: who may use the server (`ui/access_settings.rs`).
    pub(crate) access: crate::ui::access_settings::AccessSettings,
    /// Settings → Connections: the linked machines (`ui/links_settings.rs`).
    pub(crate) links: crate::ui::links_settings::PeerLinks,
    /// The threads that move to another machine (`ui/thread_handoff.rs`).
    pub(crate) handoffs: crate::ui::thread_handoff::Handoffs,
    /// Settings → Diagnostics (`ui/diagnostics_settings.rs`).
    pub(crate) diagnostics: crate::ui::diagnostics_settings::DiagnosticsSettings,
    /// Settings → Providers: the text generators (`ui/providers/text_generators.rs`).
    pub(crate) text_generators: crate::ui::providers::TextGenerators,
    /// Dictation, and Settings → Voice (`ui/voice.rs`).
    pub(crate) voice: crate::ui::voice::Voice,
    pub(crate) read_aloud: crate::ui::read_aloud::ReadAloud,
    /// The changes of `ui/server_settings.rs` on their way.
    pub(crate) unsaved_settings: crate::ui::server_settings::Unsaved,
    /// The sign-in of the provider on its settings page (`ui/providers/sign_in.rs`).
    pub(crate) provider_sign_in: crate::ui::providers::ProviderSignIn,
    pub(crate) provider_install: crate::ui::providers::ProviderInstall,
    pub(crate) acp_agents: crate::ui::providers::AcpAgents,
    /// Prompts put aside (`ui/stash.rs`).
    pub(crate) stash: crate::ui::stash::Stash,
    /// Holds a request back while the user types (`ui/typing_guard.rs`).
    pub(crate) typing_guard: crate::ui::typing_guard::TypingGuard,
    /// Gives the keyboard to the composer's field (`ui/composer_focus.rs`).
    pub(crate) composer_focus: crate::ui::composer_focus::ComposerFocus,
    /// The composer's prompt-length alert, once a send was refused.
    pub(crate) prompt_length_error: Option<String>,
    /// The provider status banner dismissed, by provider instance: its key.
    pub(crate) dismissed_provider_status: std::collections::HashMap<String, String>,
    pub(crate) restoring_branch: Option<String>,
    /// Notices whose command is on its way ("Stopping...", "Saving...").
    pub(crate) notice_busy: std::collections::HashSet<String>,
    /// The Stops that the threads on screen have not finished.
    pub(crate) run_stops: panes::PerThread<Option<crate::ui::force_stop::RunStop>>,
    /// What the context of the threads on screen holds.
    pub(crate) context_readings: panes::PerThread<Option<crate::ui::context_meter::Reading>>,
    /// Thread errors dismissed for the run, by thread and message.
    pub(crate) dismissed_thread_errors: std::collections::HashSet<String>,
    pub(crate) favorite_models: std::collections::BTreeSet<String>,
    /// Right panel per thread (`rightPanelStore.ts`, in memory).
    pub(crate) panels: std::collections::HashMap<String, Panel>,
    /// Surface launcher keyboard state: highlighted row, focus taken once.
    pub(crate) launcher_highlight: Option<usize>,
    pub(crate) launcher_focused: bool,
    pub(crate) palette: crate::ui::palette::PaletteState,
    pub(crate) browse: std::collections::HashMap<String, crate::ui::palette::Browse>,
    pub(crate) thread_menu: Option<(String, crate::ui::context_menu::State)>,
    /// `threadLastVisitedAtById` (in memory; upstream persists it).
    pub(crate) last_visited: std::collections::HashMap<String, String>,
    /// The (thread, completion) last stamped as visited.
    visited_turn: Option<(String, String)>,
    /// Sidebar project filter (`sidebarProjectScopeKey`); `None` shows all projects.
    pub(crate) project_scope: Option<String>,
    pub(crate) scope_menu: crate::ui::project_scope::ScopeMenu,
    pub(crate) renaming: Option<(String, String)>,
    pub(crate) rename_focus: bool,
    pub(crate) last_row_click: Option<(String, f64)>,
    /// The draft hero's project picker, while open.
    pub(crate) hero_project_menu: Option<crate::ui::context_menu::State>,
    /// Toasts, newest last.
    pub(crate) toasts: crate::ui::toasts::Toasts,
    pub(crate) thread_notifications: crate::ui::thread_notifications::ThreadNotifications,
    pub(crate) regenerated_titles: crate::ui::regenerated_titles::RegeneratedTitles,
    pub(crate) announcer: crate::ui::announcer::Announcer,
    /// The header's git actions: what runs, its menu and dialogs.
    pub(crate) git: crate::ui::git_actions::GitActions,
    /// Proposed plan cards: folds, menu and save dialog.
    pub(crate) plans: crate::ui::plan_card::PlanState,
    /// The "Publish repository" wizard, while open.
    pub(crate) publish: Option<crate::ui::publish::PublishDialog>,
    /// The editor last opened with (`t3code:last-editor`), persisted.
    pub(crate) last_editor: Option<String>,
    /// The "Open in" editor list and the path it opens.
    pub(crate) open_in_menu: Option<(String, crate::ui::context_menu::State)>,
    /// An image a file link opens once it has loaded.
    pub(crate) media_pending: Option<crate::ui::media::Source>,
    /// An image's right-click menu, while open.
    pub(crate) media_menu: Option<(crate::ui::media::Source, crate::ui::context_menu::State)>,
    /// A Scratch project asked for, until it is in the shell.
    pub(crate) scratch: Option<crate::ui::scratch::Pending>,
    /// Selected sidebar threads, the range anchor and the selection's menu
    /// (`threadSelectionStore`).
    pub(crate) selection: std::collections::HashSet<String>,
    pub(crate) selection_anchor: Option<String>,
    pub(crate) selection_menu: Option<crate::ui::context_menu::State>,
    /// `subscribeTerminalMetadata`: terminal summaries by (thread, terminal).
    pub(crate) terminal_metadata: std::collections::HashMap<(String, String), Value>,
    /// `subscribeDiscoveredLocalServers`: the latest server list.
    pub(crate) discovered_servers: Vec<Value>,
    pub(crate) local_servers: crate::ui::thread_servers::LocalServers,
    pub(crate) thread_repositories: crate::ui::thread_repositories::ThreadRepositories,
    /// Whether `subscribeTerminalMetadata` runs.
    pub(crate) terminal_metadata_open: bool,
    /// The text menu (Electron's context menu) and the link under it.
    /// The text menu (Electron's context menu): its state, the link under it
    /// and whether Copy applies, both read when it opened.
    pub(crate) text_menu: Option<(crate::ui::context_menu::State, Option<String>, bool)>,
    pub(crate) pending_copy: bool,
    /// Citing assistant text (`cite`).
    pub(crate) cite: crate::ui::cite::CiteState,
    /// Find in thread, this frame's marks, and the passes spent bringing
    /// the active match into view.
    pub(crate) find: crate::ui::thread_find::ThreadFind,
    pub(crate) find_paint: Option<crate::ui::thread_find::FindPaint>,
    pub(crate) find_attempts: u32,
    /// How many searches were sent, whichever thread they are in: each has a key of its own, and a
    /// late answer to one meets no other.
    pub(crate) find_keys: u64,
    /// Opened tool calls' fetched images, by item and revision.
    pub(crate) tool_outputs: std::collections::HashMap<String, crate::ui::tool_images::ToolOutput>,
    /// The live outputs of the open command rows, by command.
    pub(crate) command_outputs: crate::ui::command_output::CommandOutputs,
    /// The Browser surface's preview browser (`ui::preview`).
    pub(crate) preview: crate::ui::preview::PreviewUi,
    pub(crate) html_renders: crate::ui::html_render::HtmlRenders,
    pub(crate) design: crate::ui::design::DesignState,
    pub(crate) design_home: crate::ui::design_home::DesignHome,
    pub(crate) chat_mode: crate::ui::chat_mode::ChatMode,
    pub(crate) chat_files: pluto_core::chat_files::ChatFiles,
    pub(crate) chat_versions: crate::ui::chat_versions::ChatVersions,
    pub(crate) chat_projects: crate::ui::chat_projects::ChatProjects,
    /// A chat to export as Markdown once its history is loaded.
    pub(crate) pending_chat_export: Option<String>,
    pub(crate) memory: crate::ui::memory_settings::MemorySettings,
    pub(crate) confirm: Option<crate::ui::thread_menu::Confirm>,
    pub(crate) snooze_dialog: Option<crate::ui::snooze_dialog::SnoozeDialog>,
    /// The Linked pull requests surface's menu and the Link dialog.
    pub(crate) linked_prs: crate::ui::linked_pull_requests::LinkedPullRequests,
    pub(crate) prices_dialog: Option<crate::ui::usage_prices::PricesDialog>,
    /// The custom model being added: instance, typed slug and its error.
    pub(crate) custom_model_input: Option<(String, String, Option<String>)>,
    /// The open provider accent color picker.
    pub(crate) accent_picker: Option<crate::ui::accent_picker::AccentPicker>,
    /// The open custom model editor.
    pub(crate) custom_model_editor: Option<crate::ui::custom_model_editor::CustomModelEditor>,
    /// Environment variable drafts per provider instance.
    pub(crate) env_drafts: std::collections::HashMap<String, crate::ui::providers::EnvDraft>,
    /// The provider instances sent to the server and not confirmed yet.
    pub(crate) provider_saves: crate::ui::providers::ProviderSaves,
    /// The open "Add provider instance" wizard.
    pub(crate) add_instance: Option<crate::ui::providers::AddInstance>,
    /// Source control rows with their details open (by kind).
    pub(crate) source_control_expanded: std::collections::HashSet<String>,
    /// The settings scope ("Applying settings for <project> across …").
    pub(crate) settings_scope: crate::ui::settings_scope::SettingsScope,
    /// The open Add/Edit Action dialog.
    pub(crate) action_editor: Option<crate::ui::action_editor::ActionEditor>,
    /// The last action run per project (`lastInvokedScriptByProjectId`).
    pub(crate) last_script: std::collections::HashMap<String, String>,
    /// The open "Choose project icon" dialog.
    pub(crate) icon_picker: Option<crate::ui::icon_picker::IconPicker>,
    /// The UI context, for work finishing off the UI thread (favicon fetches).
    pub(crate) egui_ctx: Option<egui::Context>,
    /// The bottom terminal drawer per thread.
    pub(crate) drawers: std::collections::HashMap<String, crate::ui::terminal_drawer::Drawer>,
    pub(crate) keybinding_edit: Option<crate::ui::keybindings::KeybindingEdit>,
    pub(crate) new_keybinding: Option<crate::ui::keybindings::KeybindingEdit>,
    /// The open keybinding search and whether it still needs focus.
    pub(crate) keybinding_search: Option<String>,
    pub(crate) keybinding_search_focus: bool,
    pub(crate) panel_width: f32,
    /// Diff scope per thread (`diffPanelStore.ts`), Changes (the branch) by default.
    pub(crate) diff_scopes: std::collections::HashMap<String, crate::ui::diff_panel::DiffScope>,
    pub(crate) diff_scope_menu: Option<crate::ui::context_menu::State>,
    /// The branch's commits, listed while the scope menu is open.
    pub(crate) diff_commits: crate::ui::diff_panel::Commits,
    /// The repositories the diff can show, and the ones chosen.
    pub(crate) diff_repositories: crate::ui::diff_panel::Repositories,
    pub(crate) diff_find: crate::ui::diff_panel::DiffFind,
    pub(crate) diff_reading: crate::ui::diff_panel::Reading,
    /// The diff file header whose file menu is open.
    pub(crate) diff_file_menu: Option<(String, crate::ui::context_menu::State)>,
    /// Git previews whose patch was cut: their files load one by one.
    pub(crate) diff_lazy: std::collections::HashSet<String>,
    /// Those files' patches by `diff-file:<preview key>\0<path>`: asked
    /// (`None`), or the file and whether its own patch was cut.
    #[allow(clippy::type_complexity)]
    pub(crate) diff_file_patches: std::collections::HashMap<
        String,
        Option<(Result<Arc<crate::ui::diff_panel::LoadedFile>, String>, bool)>,
    >,
    /// The workspace mutation each surface last refreshed for.
    pub(crate) workspace_refreshes: std::collections::HashMap<String, String>,
    /// Files open in the editor.
    pub(crate) edits: crate::ui::file_editor::Edits,
    /// Review comments on the diff panel's lines.
    pub(crate) review: crate::ui::diff_review::Review,
    /// The panel tab whose right-click menu is open.
    pub(crate) panel_tab_menu: Option<(usize, crate::ui::context_menu::State)>,
    /// The panels last written to `ui-state.json`, and the server's Browser tabs they named.
    saved_panels: Option<(
        std::collections::HashMap<String, Panel>,
        crate::server_browser::Addresses,
    )>,
    /// What proactive panels last saw of each thread.
    pub(crate) proactive: crate::ui::proactive_panels::Proactive,
    /// The server's browser tabs, and the threads whose tabs were listed.
    pub(crate) server_browser: crate::server_browser::ServerBrowser,
    pub(crate) server_previews_listed: std::collections::HashSet<String>,
    /// Head and base refs of loaded branch diffs, by request key.
    pub(crate) diff_branch_refs: std::collections::HashMap<String, (String, String)>,
    /// Full new-side files of git previews, by `diff-contents:` key.
    pub(crate) diff_contents: std::collections::HashMap<String, Result<Arc<Vec<String>>, String>>,
    /// Rows each wrapped diff cell takes, by its text and wrap width.
    pub(crate) diff_rows: std::collections::HashMap<u64, usize>,
    /// Revealed context per (file key, gap): lines after the previous hunk
    /// and before the next.
    pub(crate) diff_expanded: std::collections::HashMap<(String, usize), (u32, u32)>,
    /// The branch scope's chosen base ref per thread (absent: Automatic).
    pub(crate) diff_base_refs: std::collections::HashMap<String, String>,
    pub(crate) base_ref_query: String,
    /// `vcs.listRefs` results by `refs:` key.
    pub(crate) diff_refs: std::collections::HashMap<String, Result<Value, String>>,
    pub(crate) diff_tree_open: bool,
    /// Whether the diff file list overflowed (and showed a scrollbar) last frame.
    pub(crate) diff_list_overflows: bool,
    /// The file selected in the diff file tree.
    pub(crate) diff_tree_selected: Option<String>,
    /// Folders collapsed in the diff file tree (all start open).
    pub(crate) diff_tree_collapsed: std::collections::BTreeSet<String>,
    pub(crate) diff_scope_menu_suppress: bool,
    pub(crate) diffs: std::collections::HashMap<String, crate::ui::diff_panel::DiffLoad>,
    pub(crate) diff_open_files: std::collections::BTreeSet<String>,
    pub(crate) diff_wrap: bool,
    pub(crate) diff_split: bool,
    pub(crate) diff_ignore_whitespace: bool,
    pub(crate) diff_reveal: Option<String>,
    /// The question shown of the request in front (`ui/question_answers.rs`).
    pub(crate) question_index: usize,
    /// A single-select pick waiting its 200 ms before the next question.
    pub(crate) question_advance: Option<(String, std::time::Instant)>,
    pub(crate) question_collapsed: Option<String>,
    /// Where a question or an approval scrolls, over the timeline.
    pub(crate) request_scroll: Option<Rect>,
    /// Of the thread being drawn, told before it is.
    pub(crate) requests_ready: crate::ui::request_wait::Ready,
    pub(crate) responding: std::collections::HashSet<String>,
    pub(crate) reply_commands: std::collections::HashMap<String, String>,
    pub(crate) search: String,
    /// The open settings page (index into `settings::PAGES`), if any.
    pub(crate) settings_page: Option<usize>,
    /// The settings model row whose picker is open, and its button.
    pub(crate) settings_picker: Option<(String, eframe::egui::Rect)>,
    /// The page that replaces the workspace, if any.
    pub(crate) page: Option<Page>,
    pub(crate) workflows: crate::ui::workflows::Workflows,
    /// `server.discoverSourceControl` for the Source Control settings.
    pub(crate) discovery: crate::ui::source_control::Discovery,
    /// The instance open in the Providers settings editor.
    pub(crate) providers_selected: Option<String>,
    /// A `server.refreshProviders` from the Providers page is in flight.
    pub(crate) providers_refreshing: bool,
    pub(crate) usage: crate::ui::usage::UsageState,
    pub(crate) prs: crate::ui::pull_requests::PullRequestsState,
    pub(crate) issues: crate::ui::issues::IssuesState,
    /// The Files surface's reads and view state.
    pub(crate) files: crate::ui::files::FilesState,
    pub(crate) content_search: crate::ui::content_search::ContentSearch,
    /// Terminal sessions of the Terminal surface.
    pub(crate) terminals: crate::ui::terminal_surface::Terminals,
    /// Client settings (`ClientSettings`), in memory.
    pub(crate) client_settings: Value,
    pub(crate) client_settings_path: Option<std::path::PathBuf>,
    pub(crate) settings_search: String,
    pub(crate) settings_search_active: usize,
    pub(crate) settings_target: Option<crate::ui::settings_search::Target>,
    /// The archived shell snapshot for the Archive page; `None` while loading.
    pub(crate) archived: Option<Result<Value, String>>,
    pub(crate) archive_menu: Option<(String, crate::ui::context_menu::State)>,
    /// Settings text fields being edited, by row id.
    pub(crate) settings_edits: std::collections::HashMap<String, String>,
    /// What is typed in the settings' secret fields.
    pub(crate) secret_fields: crate::ui::secret_field::SecretFields,
    pub(crate) highlighter: Highlighter,
    pub(crate) now: chrono::DateTime<chrono::Utc>,
    pub(crate) vcs: Option<(String, Value)>,
    watched_vcs: Option<String>,
    /// Workspace whose `vcs.init` is in flight.
    pub(crate) vcs_init: Option<String>,
}

/// `ThreadRightPanelState`, reduced to the surfaces this client renders.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Panel {
    pub open: bool,
    /// The panel takes the chat column's width too (`maximized`).
    pub maximized: bool,
    /// Open surfaces, as tabs, and the active one.
    pub tabs: Vec<PanelTab>,
    pub active: usize,
    /// Saved tabs of a kind this version does not know, with their place: not shown, and saved
    /// again as they were.
    pub(crate) unknown: Vec<(usize, Value)>,
}

/// One right-panel surface tab.
#[derive(Clone, PartialEq)]
pub(crate) enum PanelTab {
    Diff,
    /// The file browser, with the file it previews.
    Files {
        file: Option<String>,
    },
    /// The thread's linked pull requests.
    PullRequests,
    /// One pull request, to read (`crate::ui::pull_requests`).
    PullRequest(crate::ui::pull_requests::Opened),
    /// One issue, to read (`crate::ui::issues`).
    Issue(crate::ui::issues::Opened),
    /// A Browser tab and its page in the preview browser.
    Browser {
        id: u64,
    },
    /// The thread's published pages (`crate::ui::design`).
    Design,
    /// The thread's subagents (`crate::ui::subagents`).
    Subagents,
    /// A subagent or a side chat, live (`crate::ui::thread_pane`).
    Thread {
        id: String,
    },
    /// A terminal group (`terminalIds`), shown as "Terminal N": its first
    /// session, the sessions split beside it, the active one and whether
    /// the split stacks them (`splitDirection: "vertical"`).
    Terminal {
        id: String,
        number: usize,
        split: Vec<String>,
        active: usize,
        vertical: bool,
    },
}

/// The panels as `ui-state.json` keeps them (`rightPanelStore`): open,
/// maximized, the tabs and the active one per thread. A server's Browser tab
/// is kept with its address; one whose page lives in this run's browser is
/// left out.
pub(crate) fn panels_to_json(
    panels: &std::collections::HashMap<String, Panel>,
    server: &crate::server_browser::ServerBrowser,
) -> serde_json::Value {
    use serde_json::json;
    panels
        .iter()
        .map(|(thread, panel)| {
            let mut tabs: Vec<serde_json::Value> = panel
                .tabs
                .iter()
                .filter_map(|tab| {
                    Some(match tab {
                        PanelTab::Diff => json!({"kind": "diff"}),
                        PanelTab::Files { file } => json!({"kind": "files", "file": file}),
                        PanelTab::PullRequests => json!({"kind": "pull-requests"}),
                        PanelTab::PullRequest(opened) => opened.to_json(),
                        PanelTab::Issue(opened) => opened.to_json(),
                        PanelTab::Design => json!({"kind": "design"}),
                        PanelTab::Subagents => json!({"kind": "subagents"}),
                        PanelTab::Thread { id } => json!({"kind": "thread", "threadId": id}),
                        PanelTab::Terminal { id, number, split, active, vertical } => json!({
                            "kind": "terminal", "id": id, "number": number, "split": split,
                            "active": active, "vertical": vertical,
                        }),
                        PanelTab::Browser { id } => server.saved(*id)?,
                    })
                })
                .collect();
            let kept = |t: &PanelTab| match t {
                PanelTab::Browser { id } => server.owns(*id),
                _ => true,
            };
            let mut active = panel
                .active_tab()
                .and_then(|a| panel.tabs.iter().filter(|t| kept(t)).position(|t| t == a))
                .unwrap_or(0);
            for (at, tab) in &panel.unknown {
                let at = (*at).min(tabs.len());
                tabs.insert(at, tab.clone());
                active += usize::from(at <= active);
            }
            (
                thread.clone(),
                json!({"open": panel.open, "maximized": panel.maximized, "tabs": tabs, "active": active}),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

pub(crate) fn panels_from_json(
    value: &serde_json::Value,
) -> std::collections::HashMap<String, Panel> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(thread, panel)| {
            // An Agents tab, which Pluto no longer has, is dropped. One that a newer Pluto saved is kept for it.
            let mut unknown = Vec::new();
            let saved = panel["tabs"].as_array().into_iter().flatten();
            let parsed: Vec<Option<PanelTab>> = saved
                .enumerate()
                .map(|(at, tab)| {
                    Some(match tab["kind"].as_str()? {
                        "subagents" => PanelTab::Subagents,
                        // T3 saved a side chat's tab under its own kind once.
                        "thread" | "side-chat" => PanelTab::Thread {
                            id: tab["threadId"]
                                .as_str()
                                // A thread is not shown beside itself.
                                .filter(|id| !id.is_empty() && id != thread)?
                                .to_owned(),
                        },
                        "diff" => PanelTab::Diff,
                        "files" => PanelTab::Files {
                            file: tab["file"].as_str().map(str::to_owned),
                        },
                        "pull-requests" => PanelTab::PullRequests,
                        "pull-request" => {
                            let opened = crate::ui::pull_requests::Opened::from_json(tab);
                            if opened.is_none() {
                                unknown.push((at, tab.clone()));
                            }
                            PanelTab::PullRequest(opened?)
                        }
                        "issue" => {
                            let opened = crate::ui::issues::Opened::from_json(tab);
                            if opened.is_none() {
                                unknown.push((at, tab.clone()));
                            }
                            PanelTab::Issue(opened?)
                        }
                        "design" => PanelTab::Design,
                        "terminal" => PanelTab::Terminal {
                            id: tab["id"].as_str()?.to_owned(),
                            number: tab["number"].as_u64().unwrap_or(1) as usize,
                            split: tab["split"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|s| s.as_str().map(str::to_owned))
                                .collect(),
                            active: tab["active"].as_u64().unwrap_or(0) as usize,
                            vertical: tab["vertical"] == true,
                        },
                        "agents" | "server-browser" => return None,
                        _ => {
                            unknown.push((at, tab.clone()));
                            return None;
                        }
                    })
                })
                .collect();
            let saved_active = panel["active"].as_u64().unwrap_or(0) as usize;
            let dropped_before = parsed
                .iter()
                .take(saved_active)
                .filter(|tab| tab.is_none())
                .count();
            let tabs: Vec<PanelTab> = parsed.into_iter().flatten().collect();
            let active = (saved_active - dropped_before).min(tabs.len().saturating_sub(1));
            (
                thread.clone(),
                Panel {
                    open: panel["open"] == true && !tabs.is_empty(),
                    maximized: panel["maximized"] == true,
                    tabs,
                    active,
                    unknown,
                },
            )
        })
        .collect()
}

impl Panel {
    pub(crate) fn active_tab(&self) -> Option<&PanelTab> {
        self.tabs.get(self.active).or(self.tabs.last())
    }

    /// Activates the first tab matching `matches`, or opens `tab`.
    pub(crate) fn show(&mut self, tab: PanelTab, matches: impl Fn(&PanelTab) -> bool) {
        match self.tabs.iter().position(matches) {
            Some(index) => self.active = index,
            None => {
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
            }
        }
    }

    pub(crate) fn close(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.tabs.remove(index);
        }
        if self.active >= index && self.active > 0 {
            self.active -= 1;
        }
    }
}

#[derive(PartialEq)]
pub(crate) enum Screen {
    Connect,
    Main,
}

/// What may stand in the workspace in place of the open thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Page {
    Usage,
    PullRequests,
    Issues,
    Design,
    Workflows,
}

#[derive(Default)]
pub(crate) struct ConnectForm {
    pub server: String,
    pub token: Zeroizing<String>,
    pub error: Option<String>,
    pub busy: bool,
}

pub struct Options {
    pub server: Option<String>,
    pub token: Option<Zeroizing<String>>,
    /// Where client settings persist; `None` keeps them in memory (tests).
    pub client_settings_path: Option<std::path::PathBuf>,
    /// Drops every `thread.turn.start`, so automated runs never start a
    /// provider turn.
    pub block_turn_starts: bool,
}

impl App {
    /// Prompt links given on the command line, opened once connected.
    pub fn queue_links(&mut self, links: Vec<String>) {
        self.pending_links.extend(links);
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        theme::install(&cc.egui_ctx);
        cc.egui_ctx
            .add_plugin(crate::ui::widgets::CopyCleanup::default());
        cc.egui_ctx
            .add_plugin(crate::ui::key_order::KeyOrder::default());
        let drafts = crate::ui::drafts::saved(options.client_settings_path.as_deref());
        let mut app = Self {
            panes: Default::default(),
            side_chats: Default::default(),
            subagents: Default::default(),
            screen: Screen::Connect,
            connect: ConnectForm {
                server: options
                    .server
                    .clone()
                    .unwrap_or_else(|| "http://127.0.0.1:3774".into()),
                ..Default::default()
            },
            // Nobody watches this computer's network: it always counts as there.
            link: ServerLink::new(Some(0)),
            pending_commands: Default::default(),
            undo: Default::default(),
            quit_hold: Default::default(),
            closed_views: Vec::new(),
            permission_notice_shown: Default::default(),
            clones_streaming: false,
            // Only the app proper takes links (not tests or the bench).
            link_inbox: options
                .client_settings_path
                .is_some()
                .then(|| crate::ui::prompt_links::listen(cc.egui_ctx.clone()))
                .flatten(),
            pending_links: Vec::new(),
            worktree_setups: Default::default(),
            worktree_streams: Default::default(),
            resent: Default::default(),
            keep_full_history: Default::default(),
            question_advance: None,
            clones: Vec::new(),
            clone_toasts: Default::default(),
            sidebar_drag: None,
            sidebar_zones: Vec::new(),
            sidebar_sweep: None,
            sidebar_rows: Vec::new(),
            composer_rect: None,
            advance: None,
            migration_toast: None,
            slow_toast: None,
            keybindings_toast_at: None,
            shell_server: None,
            focused: true,
            window: None,
            streams: Vec::new(),
            local_failures: Vec::new(),
            state: State::default(),
            selected: None,
            thread_retry: Default::default(),
            replies: Default::default(),
            draft_project_id: None,
            draft_key: "draft".into(),
            draft_listed: false,
            draft_menu: None,
            fanout: Default::default(),
            fanout_picking: false,
            draft_env_mode: None,
            draft_workspace: None,
            branch_picker: Default::default(),
            composer: String::new(),
            composer_owner: "draft".into(),
            composer_images: Vec::new(),
            composer_files: Vec::new(),
            file_uploads: Default::default(),
            unwanted_uploads: Default::default(),
            prompt_recall: None,
            incoming_images: Default::default(),
            turn_sends: Default::default(),
            drafts: crate::ui::drafts::Drafts::read(&drafts),
            file_writer: crate::persist::Writer::new({
                let ctx = cc.egui_ctx.clone();
                move || ctx.request_repaint()
            }),
            lightbox: None,
            video_overlay: None,
            typography: Default::default(),
            block_turn_starts: options.block_turn_starts,
            status: None,
            expansion: Expansion::default(),
            settled_expanded: false,
            snoozed_expanded: false,
            keep_scroll: false,
            timeline_view: Default::default(),
            open_menu: None,
            sidebar_open: true,
            sidebar_sheet_open: false,
            mobile: false,
            composer_selection: Default::default(),
            fallback_options: Default::default(),
            sticky_models: serde_json::from_value(
                read_ui_state(options.client_settings_path.as_deref())["stickyModels"].clone(),
            )
            .unwrap_or_default(),
            composer_runtime: Default::default(),
            composer_interaction: Default::default(),
            command_menu: Default::default(),
            composer_contexts: Vec::new(),
            bubble_popover: None,
            expanded_user_messages: Default::default(),
            user_text_sizes: Default::default(),
            answer_sources: Default::default(),
            tasks_open: false,
            queue: Default::default(),
            mcp_apps: Default::default(),
            thread_details: Default::default(),
            thread_search: Default::default(),
            storage_report: None,
            scheduled: Default::default(),
            storage_stream: false,
            storage_running: false,
            tasks_thread: None,
            picker_provider: None,
            picker_query: String::new(),
            picker_legacy_open: false,
            picker_jump: None,
            picker_cycle: None,
            composer_controls: (None, None),
            nav_back: Vec::new(),
            recent: Default::default(),
            nav_forward: Vec::new(),
            navigating: false,
            rewind: None,
            other_rewinds: Vec::new(),
            dismissed_notices:
                read_ui_state(options.client_settings_path.as_deref())["dismissedNotices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
            revealed_notices: Default::default(),
            dismissed_provider_status: Default::default(),
            prompt_length_error: None,
            typing_guard: Default::default(),
            composer_focus: Default::default(),
            stash: crate::ui::stash::load(options.client_settings_path.as_deref()),
            send_intent: None,
            secrets: Default::default(),
            pasted_keys: Default::default(),
            agent_requests: Default::default(),
            mcp_sign_ins: Default::default(),
            tools: Default::default(),
            organize: Default::default(),
            deleted_threads: crate::ui::deleted_threads::DeletedThreads::read(
                &read_ui_state(options.client_settings_path.as_deref())["seenThreads"],
            ),
            projects: Default::default(),
            folders: Default::default(),
            worktree_layout: Default::default(),
            new_worktrees: crate::ui::new_worktree::NewWorktrees::from_saved(
                &read_ui_state(options.client_settings_path.as_deref())["newWorktrees"],
            ),
            access: Default::default(),
            links: Default::default(),
            handoffs: Default::default(),
            diagnostics: Default::default(),
            text_generators: Default::default(),
            voice: Default::default(),
            read_aloud: Default::default(),
            unsaved_settings: Default::default(),
            provider_sign_in: Default::default(),
            provider_install: Default::default(),
            acp_agents: Default::default(),
            background_launches: Default::default(),
            restoring_branch: None,
            notice_busy: Default::default(),
            run_stops: Default::default(),
            context_readings: Default::default(),
            dismissed_thread_errors: Default::default(),
            favorite_models: Default::default(),
            panels: panels_from_json(
                &read_ui_state(options.client_settings_path.as_deref())["panels"],
            ),
            launcher_highlight: None,
            launcher_focused: false,
            palette: Default::default(),
            browse: Default::default(),
            thread_menu: None,
            last_visited: load_visits(options.client_settings_path.as_deref()),
            visited_turn: None,
            project_scope: None,
            scope_menu: Default::default(),
            renaming: None,
            rename_focus: false,
            last_row_click: None,
            hero_project_menu: None,
            scratch: None,
            media_menu: None,
            media_pending: None,
            toasts: Default::default(),
            thread_notifications: Default::default(),
            regenerated_titles: Default::default(),
            announcer: Default::default(),
            git: Default::default(),
            plans: Default::default(),
            publish: None,
            last_editor: read_ui_state(options.client_settings_path.as_deref())["lastEditor"]
                .as_str()
                .map(str::to_owned),
            open_in_menu: None,
            selection: Default::default(),
            selection_anchor: None,
            selection_menu: None,
            terminal_metadata: Default::default(),
            discovered_servers: Vec::new(),
            terminal_metadata_open: false,
            local_servers: Default::default(),
            thread_repositories: Default::default(),
            text_menu: None,
            pending_copy: false,
            cite: Default::default(),
            find: Default::default(),
            find_paint: None,
            find_attempts: 0,
            find_keys: 0,
            tool_outputs: Default::default(),
            command_outputs: Default::default(),
            preview: Default::default(),
            html_renders: Default::default(),
            design: Default::default(),
            design_home: Default::default(),
            chat_mode: Default::default(),
            chat_files: Default::default(),
            chat_versions: Default::default(),
            chat_projects: Default::default(),
            pending_chat_export: None,
            memory: Default::default(),
            confirm: None,
            snooze_dialog: None,
            linked_prs: Default::default(),
            prices_dialog: None,
            custom_model_input: None,
            accent_picker: None,
            custom_model_editor: None,
            env_drafts: Default::default(),
            provider_saves: Default::default(),
            add_instance: None,
            source_control_expanded: Default::default(),
            settings_scope: Default::default(),
            action_editor: None,
            last_script: Default::default(),
            icon_picker: None,
            egui_ctx: None,
            drawers: crate::ui::terminal_drawer::drawers_from_json(
                &read_ui_state(options.client_settings_path.as_deref())["terminalDrawers"],
            ),
            keybinding_edit: None,
            new_keybinding: None,
            keybinding_search: None,
            keybinding_search_focus: false,
            panel_width: 540.0,
            diff_scopes: Default::default(),
            diff_scope_menu: None,
            diff_commits: Default::default(),
            diff_repositories: Default::default(),
            diff_find: Default::default(),
            diff_reading: Default::default(),
            diff_file_menu: None,
            diff_lazy: Default::default(),
            diff_file_patches: Default::default(),
            workspace_refreshes: Default::default(),
            edits: Default::default(),
            review: Default::default(),
            panel_tab_menu: None,
            saved_panels: None,
            proactive: Default::default(),
            server_browser: Default::default(),
            server_previews_listed: Default::default(),
            diff_branch_refs: Default::default(),
            diff_contents: Default::default(),
            diff_rows: Default::default(),
            diff_expanded: Default::default(),
            diff_base_refs: Default::default(),
            base_ref_query: String::new(),
            diff_refs: Default::default(),
            diff_tree_open: false,
            diff_list_overflows: false,
            diff_tree_selected: None,
            diff_tree_collapsed: Default::default(),
            diff_scope_menu_suppress: false,
            diffs: Default::default(),
            diff_open_files: Default::default(),
            diff_wrap: true,
            diff_split: false,
            diff_ignore_whitespace: true,
            diff_reveal: None,
            question_index: 0,
            question_collapsed: None,
            request_scroll: None,
            requests_ready: Default::default(),
            responding: Default::default(),
            settings_page: None,
            settings_picker: None,
            page: None,
            workflows: crate::ui::workflows::Workflows::read(&drafts),
            discovery: Default::default(),
            providers_selected: None,
            providers_refreshing: false,
            usage: Default::default(),
            prs: {
                let saved = read_ui_state(options.client_settings_path.as_deref());
                crate::ui::pull_requests::PullRequestsState::read(&saved)
            },
            issues: {
                let saved = read_ui_state(options.client_settings_path.as_deref());
                crate::ui::issues::IssuesState::read(&saved)
            },
            files: {
                let saved = read_ui_state(options.client_settings_path.as_deref());
                let mut files = crate::ui::files::FilesState::default();
                files.render_markdown = saved["renderMarkdown"].as_bool().unwrap_or(false);
                files.render_table = saved["renderTable"].as_bool().unwrap_or(true);
                files
            },
            content_search: Default::default(),
            terminals: Default::default(),
            client_settings: crate::ui::settings::load_client_settings(
                options.client_settings_path.as_deref(),
            ),
            client_settings_path: options.client_settings_path.clone(),
            settings_search: String::new(),
            settings_search_active: 0,
            settings_target: None,
            archived: None,
            archive_menu: None,
            settings_edits: Default::default(),
            secret_fields: Default::default(),
            vcs_init: None,
            reply_commands: Default::default(),
            search: String::new(),
            highlighter: Highlighter::new(cc.egui_ctx.clone()),
            now: chrono::Utc::now(),
            vcs: None,
            watched_vcs: None,
        };
        // The diff panel starts from the saved client defaults.
        app.diff_split = app.client_settings["diffLayout"] == "split";
        app.diff_ignore_whitespace = app.client_settings["diffIgnoreWhitespace"] != false;
        app.diff_wrap = app.client_settings["wordWrap"] != false;
        app.files.wrap = app.diff_wrap;
        app.load_favorites();
        app.restore_server_tabs(&read_ui_state(options.client_settings_path.as_deref())["panels"]);
        if let (Some(_), Some(token)) = (options.server, options.token) {
            app.connect.token = token;
            app.connect_now(&cc.egui_ctx);
        }
        app
    }

    /// Shows `text` as the next toast, of `kind` (success, warning, error…).
    pub(crate) fn notify(&mut self, kind: crate::ui::toasts::Kind, text: impl Into<String>) {
        self.status = Some((kind, text.into()));
    }

    pub(crate) fn connected(&self) -> bool {
        self.link.synced() && self.screen == Screen::Main
    }

    /// A connection open but not yet synced.
    pub(crate) fn connecting(&self) -> bool {
        self.link.connection().is_some() && !self.connected()
    }

    pub(crate) fn poll_events(&mut self) {
        let mut events = std::mem::take(&mut self.local_failures);
        let mut disconnected = None;
        events.extend(self.link.events());
        if self.link.connection().is_none() && events.is_empty() {
            return;
        }
        for event in events {
            match event {
                Event::Data(route, value) => match route {
                    Route::Config => {
                        let snapshot = value["type"] == "snapshot";
                        if self.link.synced() && value["type"] == "keybindingsUpdated" {
                            self.keybindings_reloaded(&value["payload"]);
                        }
                        self.state.config_event(&value);
                        if let Some(synced) = self.link.config(&value) {
                            // The session's permissions, for the notice.
                            if let Some(connection) = self.link.connection() {
                                connection.load_auth_session("auth-session");
                            }
                            // The connection screen may also bring back the server it had
                            // left: `forget_server` ran for any other.
                            if synced.back {
                                self.toasts.add(reconnected_toast());
                            }
                            let server = self.connect.server.trim().to_owned();
                            if self.shell_server.replace(server).is_some() || synced.back {
                                self.reconnected();
                            }
                        }
                        if self.connect.busy && snapshot {
                            self.connect.busy = false;
                            self.screen = Screen::Main;
                            self.restore_open_draft();
                        }
                        if matches!(value["type"].as_str(), Some("snapshot" | "settingsUpdated")) {
                            self.provider_settings_told();
                            self.server_settings_told();
                            self.turn_off_provider_update_checks();
                        }
                    }
                    Route::Shell => {
                        // The open thread deleted elsewhere: its draft takes
                        // the screen, in the same project.
                        let removed = value["kind"] == "thread.removed"
                            && self
                                .selected
                                .as_deref()
                                .is_some_and(|id| value["threadId"] == id);
                        let followed = value["threadId"]
                            .as_str()
                            .filter(|_| value["kind"] == "thread.removed")
                            .filter(|id| self.state.followed().any(|followed| followed == *id));
                        let project = self.current_thread().map(|t| t.project_id.clone());
                        if let Some(id) = followed {
                            let unfollowed = self.state.unfollow(id);
                            self.send(unfollowed);
                            // The others launched a workflow: followed only while they are listed.
                            if self.panel_thread().as_deref() == Some(id) {
                                self.thread_gone(id);
                            }
                        }
                        let about = value["threadId"].as_str();
                        let about = about.or(value["thread"]["id"].as_str()).and_then(|id| {
                            let mut threads = self.state.threads.iter();
                            let listed = threads.find(|thread| thread.id == id)?;
                            Some((id, listed.project_id.clone()))
                        });
                        let whole = value["kind"] == "snapshot";
                        if whole {
                            // By the list that this one replaces.
                            self.note_kept_threads(false);
                        }
                        let read = self.shell_event(&value);
                        let is_read = read.is_ok();
                        if let Err(error) = read {
                            self.notify(crate::ui::toasts::Kind::Error, error);
                        }
                        if let Some((thread, project)) = &about {
                            self.rehouse_messages_of(thread, project.clone());
                        }
                        if removed {
                            self.start_draft(project);
                            self.notify(
                                crate::ui::toasts::Kind::Warning,
                                "This thread was deleted elsewhere.",
                            );
                        }
                        // The open thread has left the composer to the draft.
                        if State::lists_all(&value) && is_read {
                            self.find_deleted_threads(&value);
                        } else if let Some((thread, project)) =
                            about.filter(|(thread, _)| self.listed_thread(thread).is_none())
                        {
                            self.thread_left(thread, &project);
                        }
                        self.clean_after_the_gone();
                        self.forget_ended_secrets();
                        self.ask_removal_again();
                        self.tell_titles();
                    }
                    Route::Thread(id) => {
                        self.thread_retry.remove(&id);
                        if let Err(error) = self.state.thread(&id, &value) {
                            self.notify(crate::ui::toasts::Kind::Error, error);
                        }
                        self.forget_ended_secrets();
                    }
                    Route::Vcs(cwd) => self.vcs_event(cwd, &value),
                    Route::Lifecycle => self.lifecycle_event(&value),
                    Route::Command(id) => self.answer_for(&id, |app| {
                        app.title_command_taken(&id, &value);
                        app.link_pull_request_settled(&id, None);
                        app.issue_link_settled(&id, None);
                        app.organize_settled(&id, None);
                        app.side_chat_settled(&id, None);
                        app.command_settled(&id, None);
                        app.finish_reply(&id, None);
                        app.rewind_done(&id, None);
                        app.sent_done(&format!("command:{id}"));
                        app.version_taken(&format!("command:{id}"));
                        app.edit_saved(&id);
                        app.turn_command_done(&id, true);
                    }),
                    Route::Rpc(key) => self.answer_rpc(key, Ok(value)),
                    Route::History {
                        thread_id,
                        cursor,
                        complete,
                    } => {
                        if let Err(error) = self
                            .state
                            .history_page(&thread_id, &cursor, &value, complete)
                        {
                            self.state.history_failed(&thread_id, &cursor, error);
                        }
                    }
                },
                Event::Failed(
                    Route::History {
                        thread_id, cursor, ..
                    },
                    message,
                ) => {
                    self.state.history_failed(&thread_id, &cursor, message);
                }
                Event::Failed(Route::Vcs(_), _) => self.vcs = None,
                // A server without the lifecycle stream: nothing to show.
                Event::Failed(Route::Lifecycle, _) => {}
                Event::Failed(Route::Rpc(key), message) => {
                    // A stream that failed is not opened again.
                    self.streams.retain(|(open, ..)| *open != key);
                    self.answer_rpc(key, Err(message))
                }
                Event::Failed(Route::Command(id), message) => {
                    self.answer_for(&id, |app| app.command_refused(&id, message));
                }
                // Left meanwhile: nothing here waits for it.
                Event::Failed(Route::Thread(id), _) if !self.state.is_open(&id) => {}
                Event::Failed(Route::Thread(id), message) => {
                    let attempts = self.thread_retry.get(&id).map_or(0, |(made, _)| *made);
                    // `orchestration.launchThread` and the new thread's
                    // subscription go out together, and the server can load
                    // the thread before it has created it: subscribe again
                    // once the shell lists it.
                    let retried = attempts < THREAD_RETRIES;
                    self.thread_retry
                        .insert(id, (attempts.saturating_add(1), retried));
                    if !retried {
                        self.notify(crate::ui::toasts::Kind::Error, message);
                    }
                }
                Event::Failed(_, message) => self.notify(crate::ui::toasts::Kind::Error, message),
                Event::Disconnected(message) => disconnected = Some(message),
                Event::Slow(requests) => self.slow_requests(&requests),
            }
        }
        self.retry_threads();
        self.poll_scratch();
        self.poll_chat_mode();
        self.poll_advance();
        self.poll_side_chat();
        if let Some(message) = disconnected {
            self.slow_requests(&[]);
            // What was on its way may not have arrived: it comes back.
            self.replies_lost();
            self.files.connection_lost();
            self.edits.connection_lost();
            self.side_chats_lost();
            self.answers_lost();
            self.provider_saves_lost();
            self.mcp_sign_ins.connection_lost();
            self.tools_connection_lost();
            self.organize_connection_lost();
            self.projects_connection_lost();
            self.folders.connection_lost();
            self.layout_connection_lost();
            self.diagnostics.connection_lost();
            self.text_generators_lost();
            self.server_settings_lost();
            self.workflows_lost();
            self.pull_requests_lost();
            self.issues_lost();
            self.links_connection_lost();
            self.moves_connection_lost();
            self.command_outputs_lost();
            self.local_servers_lost();
            self.thread_repositories_lost();
            self.thread_searches_lost();
            self.git_connection_lost();
            self.publish_connection_lost();
            self.work_locally_lost();
            self.session_restarts_lost();
            self.deleted_threads.connection_lost();
            self.commands_lost();
            self.chat_files_lost();
            self.terminals.connection_lost();
            self.titles_connection_lost();
            if self.screen == Screen::Main && !self.connect.busy {
                // A session lost after it was established comes back by itself;
                // the composer's notice says so meanwhile.
                self.link.ended(message);
            } else {
                self.link.close();
                self.connect.error = Some(message);
                self.connect.busy = false;
                self.screen = Screen::Connect;
            }
        }
        // The state holds what was said: what was cut goes again, or is given up.
        for given_up in self.link.deliver(&self.state) {
            self.fail_locally(given_up);
        }
    }

    /// Handled like the server's own as the next frame begins.
    fn fail_locally(&mut self, failure: Event) {
        self.local_failures.push(failure);
        if let Some(ctx) = &self.egui_ctx {
            ctx.request_repaint();
        }
    }

    /// The reply to a request, handled for the composer that asked.
    fn answer_rpc(&mut self, key: String, result: Result<Value, String>) {
        let asked = key.clone();
        self.answer_for(&asked, |app| app.rpc_result(key, result));
    }

    fn command_refused(&mut self, id: &str, message: String) {
        self.setup_retry_refused(id);
        if self.link_pull_request_settled(id, Some(&message))
            || self.issue_link_settled(id, Some(&message))
            || self.organize_settled(id, Some(&message))
            || self.title_command_refused(id, &message)
            || self.side_chat_settled(id, Some(&message))
            || self.command_settled(id, Some(&message))
            || self.version_refused(&format!("command:{id}"), &message)
        {
            return;
        }
        let told = self.finish_reply(id, Some(&message));
        // A message was declining what its thread asked, which asks nothing any more: there is
        // nothing left to decline, whatever the conversation on screen still shows.
        let step = format!("after:{id}");
        if message == REQUEST_ENDED
            && let Some(send) = self.turn_sends.get_mut(&step)
        {
            send.redirect = None;
            self.turn_command_done(id, true);
            return;
        }
        let unconfirmed = self.rewind_done(id, Some(&message));
        if self.turn_command_done(id, false) {
            // It never left: it waited on this command.
            self.refused(format!("Message not sent: {message}"), true);
        } else if self.give_back(&format!("command:{id}")) {
            self.refused(not_done("Message not sent", &message), true);
        } else if self.edit_refused(id) {
            self.refused(not_done("Queued message not updated", &message), true);
        } else if unconfirmed {
            self.refused(crate::ui::rewind::UNCONFIRMED.into(), true);
        } else if !told {
            self.refused(message, false);
        }
    }

    /// Subscribes again to the open and followed threads whose subscription
    /// failed, once the shell lists them.
    fn retry_threads(&mut self) {
        let state = &self.state;
        self.thread_retry.retain(|id, _| state.is_open(id));
        let mut listed = Vec::new();
        for (id, (_, due)) in &mut self.thread_retry {
            if *due && state.threads.iter().any(|thread| thread.id == *id) {
                *due = false;
                listed.push(id.clone());
            }
        }
        for id in listed {
            // Selected first: selecting it once it is followed would subscribe twice.
            if self.selected.as_deref() == Some(id.as_str()) {
                self.send(Action::Select(Some(id.clone())));
            }
            if self.state.followed().any(|followed| followed == id) {
                self.send(Action::Follow(id));
            }
        }
    }

    /// Subscribes again to the thread `id`, whose attempts all failed.
    pub(crate) fn retry_thread(&mut self, id: &str) {
        self.thread_retry.insert(id.to_owned(), (0, true));
    }

    /// Opens the next try of a lost server once it is due, and asks for the
    /// frames it needs: that one, and those where the composer's notice
    /// changes. The tries may be minutes apart, and nothing else draws.
    fn poll_reconnect(&mut self, ctx: &egui::Context) {
        let Some(since) = self.link.lost().map(|lost| lost.since) else {
            return;
        };
        // The machine wakes up: the wait would last as long as if it had not slept.
        if self.link.slept() {
            self.link.hurry();
        }
        let now = std::time::Instant::now();
        if self.link.next_try().is_some_and(|at| at <= now)
            && let Err(error) = self.link.open(crate::repaint(ctx))
        {
            self.link.ended(error);
        }
        let changes = [LOST_SHOWS, LOST_OFFERS_ANOTHER].map(|after| since + after);
        let changes = changes.into_iter().filter(|at| *at > now);
        if let Some(next) = changes.chain(self.link.next_try()).min() {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
    }

    /// The server synchronized again: the streams open again, the open and
    /// followed threads and the VCS status are followed again.
    pub(crate) fn reconnected(&mut self) {
        for (key, method, payload) in self.streams.clone() {
            self.send(Action::Stream {
                key,
                method,
                payload,
            });
        }
        self.delete_unwanted_uploads();
        self.watched_vcs = None;
        // The server may have restarted, without its browser's tabs.
        self.server_previews_listed.clear();
        self.preview.reopening.clear();
        self.preview.clearing_profile = false;
        // A link may be dead without a word: those of the browser's tabs start again too.
        self.server_browser.detach_all();
        let followed = self.state.followed().map(str::to_owned);
        self.thread_retry = followed
            .chain(self.selected.clone())
            .map(|id| (id, (0, true)))
            .collect();
    }

    /// A synchronized fake connection, for the tests of other modules.
    #[cfg(test)]
    pub(crate) fn use_connection_for_tests(&mut self, connection: crate::protocol::Connection) {
        // Lost, it is tried again at an address where nothing listens: the form's default is the
        // server that this machine may run.
        let key = self.connect.token.clone();
        self.link.aim("http://127.0.0.1:1".into(), Some(key));
        self.link.hold(connection);
        self.link.config(&json!({"type": "snapshot"}));
    }

    /// Lets messages leave, for a test whose connection is a fake.
    #[cfg(test)]
    pub(crate) fn allow_turn_starts(&mut self) {
        self.block_turn_starts = false;
    }

    /// `PermissionUpdateNotice`: a connection paired with the old
    /// permissions says so, once per run until dismissed.
    fn auth_session_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if key != "auth-session" {
            return false;
        }
        self.access.set_session(result);
        self.workflows.set_session(result);
        self.prs.set_session(result);
        let Ok(session) = result else {
            return true;
        };
        const LEGACY: [&str; 8] = [
            "orchestration:read",
            "orchestration:operate",
            "terminal:operate",
            "review:write",
            "access:read",
            "access:write",
            "relay:read",
            "relay:write",
        ];
        const PARENTS: [&str; 3] = [
            "orchestration:read",
            "orchestration:operate",
            "terminal:operate",
        ];
        let Some(permissions) = session["permissions"].as_array() else {
            return true;
        };
        let names: Vec<&str> = permissions.iter().filter_map(Value::as_str).collect();
        self.tools.set_permissions(&names);
        let legacy = session["authenticated"] == true
            && names.iter().all(|p| LEGACY.contains(p))
            && names.iter().any(|p| PARENTS.contains(p));
        let environment = self.state.config["environment"]["environmentId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let id = format!("permission-update:{environment}");
        if !legacy
            || self.dismissed_notices.contains(&id)
            || !self.permission_notice_shown.insert(id)
        {
            return true;
        }
        let label = self.state.config["environment"]["label"]
            .as_str()
            .unwrap_or("this server")
            .to_owned();
        let mut toast = crate::ui::toasts::Toast::new(
            crate::ui::toasts::Kind::Plain,
            format!("Permissions have changed for {label}"),
        )
        .description(
            "This connection still uses the old permissions, so some actions may no longer be available. Pair again using a new link with the permissions you need.",
        );
        toast.timeout = None;
        toast.action = Some((
            "Open Connections".into(),
            crate::ui::toasts::Action::PermissionNotice(true),
        ));
        toast.secondary.push((
            "Dismiss".into(),
            crate::ui::toasts::Action::PermissionNotice(false),
        ));
        self.toasts.add(toast);
        true
    }

    /// `KeybindingsUpdateToast`: the server reloaded `keybindings.json`.
    fn keybindings_reloaded(&mut self, payload: &Value) {
        use crate::ui::toasts::{Action, Kind, Toast};
        let issue = payload["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|issue| {
                issue["kind"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("keybindings."))
            });
        if let Some(issue) = issue {
            let mut toast = Toast::new(Kind::Warning, "Invalid keybindings configuration")
                .description(issue["message"].as_str().unwrap_or_default());
            if let Some(path) = self.state.config["keybindingsConfigPath"].as_str()
                && self.preferred_editor().is_some()
            {
                toast.secondary.push((
                    "Open keybindings.json".into(),
                    Action::OpenInEditor(path.to_owned()),
                ));
            }
            self.toasts.add(toast);
            return;
        }
        if self
            .keybindings_toast_at
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(2))
        {
            return;
        }
        self.keybindings_toast_at = Some(std::time::Instant::now());
        self.toasts.add(
            Toast::new(Kind::Success, "Keybindings updated")
                .description("Keybindings configuration reloaded successfully."),
        );
    }

    /// `SlowRpcRequestToastCoordinator`: one toast while requests are slow.
    fn slow_requests(&mut self, requests: &[crate::protocol::SlowRequest]) {
        use crate::ui::toasts::{Kind, Toast};
        let Some(threshold) = requests.iter().map(|r| r.threshold).min() else {
            if let Some(id) = self.slow_toast.take() {
                self.toasts.close(id);
            }
            return;
        };
        let count = requests.len();
        let mut toast = Toast::new(Kind::Warning, "Some requests are slow").description(format!(
            "{count} request{} waiting longer than {}s.",
            if count == 1 { "" } else { "s" },
            threshold.as_secs()
        ));
        toast.timeout = None;
        toast.details = Some(
            requests
                .iter()
                .map(|r| {
                    let started: chrono::DateTime<chrono::Local> = r.started.into();
                    format!("{}\nStarted {}", r.method, started.format("%X"))
                })
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
        toast.details_labels = ("Show requests", "Hide requests");
        match self.slow_toast {
            Some(id) => self.toasts.update(id, toast),
            None => self.slow_toast = Some(self.toasts.add(toast)),
        }
    }

    /// `LegacyThreadMigrationToast`: the server imports the previous
    /// version's threads; a loading toast says so until it is done.
    fn lifecycle_event(&mut self, value: &Value) {
        use crate::ui::toasts::{Kind, Toast};
        if value["type"] != "legacyThreadMigration" {
            return;
        }
        let payload = &value["payload"];
        if payload["status"] != "running" {
            if let Some(id) = self.migration_toast.take() {
                self.toasts.close(id);
            }
            return;
        }
        if self.migration_toast.is_some() {
            return;
        }
        let count = payload["totalThreadCount"].as_u64().unwrap_or(0);
        let description = format!(
            "Migrating {} {} from the previous version. You can keep working while this finishes.",
            group_digits(count),
            if count == 1 { "thread" } else { "threads" }
        );
        self.migration_toast = Some(
            self.toasts
                .add(Toast::new(Kind::Loading, "Restoring your threads…").description(description)),
        );
    }

    /// Follows the workspace's VCS status again, for a fresh snapshot.
    pub(crate) fn refresh_vcs(&mut self) {
        self.watched_vcs = None;
    }

    /// Tries the connection again now (the notice's "Retry now").
    pub(crate) fn reconnect_now(&mut self) {
        self.link.hurry();
    }

    /// Gives up on a server that does not answer, for the connection screen.
    pub(crate) fn change_server(&mut self) {
        self.leave_provider_page();
        self.link.close();
        self.screen = Screen::Connect;
    }

    fn vcs_event(&mut self, cwd: String, value: &Value) {
        let known = self.vcs.take().filter(|(old, _)| *old == cwd);
        let status = known.map_or(Value::Null, |(_, status)| status);
        self.vcs = Some((cwd, repositories::status_after(status, value)));
    }

    /// Shows `id` in the main view, or a new thread's draft. Asked by the panel's thread while it is
    /// drawn, it waits for the main thread to be back: the composer and its draft are that one's.
    pub(crate) fn select_thread(&mut self, id: Option<String>) {
        if self.in_panel() {
            self.in_main_view(move |app| app.select_thread(id));
            return;
        }
        self.activate_main();
        self.page = None;
        if self.selected == id {
            self.thread_opened();
            return;
        }
        // Opening another thread is a step the history can go back over.
        if !self.navigating {
            self.nav_back.push(self.selected.clone());
            if self.nav_back.len() > 100 {
                self.nav_back.remove(0);
            }
            self.nav_forward.clear();
        }
        // The composer keeps each thread's draft.
        let from = self.composer_key(false);
        if self.selected.is_none() {
            self.note_draft_session();
        }
        let to = id.clone().unwrap_or_else(|| self.draft_key.clone());
        self.swap_drafts(&from, &to);
        self.selected = id.clone();
        self.leave_found();
        let selected = self.state.select(id.as_deref());
        self.expansion = Expansion::default();
        if id.is_some() {
            self.draft_project_id = None;
        }
        self.thread_opened();
        self.send(selected);
    }

    /// Leaves the settings and the page that stand in place of the open thread.
    pub(crate) fn uncover_thread(&mut self) {
        self.settings_page = None;
        self.page = None;
    }

    /// The threads in sight are read, the panel's like the main one (`SideThreadPane.tsx` shows a
    /// whole `ChatView`), as long as somebody looks at this window (`viewingAtom`).
    fn mark_threads_visited(&mut self) {
        if !self.focused {
            return;
        }
        let [main, beside] = self.threads_in_sight();
        if let Some(thread) = main {
            self.mark_open_thread_visited(&thread);
        }
        // One that the list does not have is not marked (`threadVisits.ts`).
        if let Some(thread) = beside {
            self.in_panel_pane(|app| app.mark_open_thread_visited(&thread));
        }
    }

    /// Reading a thread clears its Done badge. A server that tracks visits
    /// takes the thread's time as the watermark (`thread.visit`, once per
    /// time, not while a turn streams); otherwise the visit is stamped
    /// locally at the run's completion time (`ChatView.tsx`).
    fn mark_open_thread_visited(&mut self, thread: &crate::model::Thread) {
        if thread.last_visited_at.is_some() {
            let key = (thread.id.clone(), thread.updated_at.clone());
            if thread.is_running() || self.visited_turn.as_ref() == Some(&key) {
                return;
            }
            self.visited_turn = Some(key);
            let mut command = crate::model::command("thread.visit", &thread.id);
            command["visitedAt"] = json!(thread.updated_at);
            self.dispatch(command);
            return;
        }
        let Some(completed_at) = thread
            .latest_run
            .as_ref()
            .and_then(|r| r.completed_at.clone())
        else {
            return;
        };
        let key = (thread.id.clone(), completed_at.clone());
        if self.visited_turn.as_ref() == Some(&key) {
            return;
        }
        self.visited_turn = Some(key);
        self.mark_visited(&thread.id, &completed_at);
    }

    /// `resolveThreadLastVisitedAt`: the server's watermark when it tracks
    /// visits, else the local one.
    pub(crate) fn last_visited(&self, thread: &crate::model::Thread) -> Option<String> {
        match &thread.last_visited_at {
            Some(server) => server.clone(),
            None => self.last_visited.get(&thread.id).cloned(),
        }
    }

    /// `markThreadVisited`: never moves a visit backwards.
    pub(crate) fn mark_visited(&mut self, thread_id: &str, at: &str) {
        let Some(visited) = crate::timeline::parse_time(at) else {
            return;
        };
        let newer = self
            .last_visited
            .get(thread_id)
            .and_then(|previous| crate::timeline::parse_time(previous))
            .is_none_or(|previous| visited > previous);
        if newer {
            self.last_visited
                .insert(thread_id.to_owned(), at.to_owned());
            self.save_visits();
        }
    }

    /// Visits persist beside the client settings (upstream keeps them in
    /// its UI state store), so a reply that lands while the app is closed
    /// still reads as Done.
    fn save_visits(&self) {
        let Some(path) = visits_path(self.client_settings_path.as_deref()) else {
            return;
        };
        if let Ok(text) = serde_json::to_string(&self.last_visited) {
            self.file_writer
                .write(crate::persist::File::Visits, path, text);
        }
    }

    /// The client's files that could not be written, shown; the drafts are written again at
    /// their next change.
    fn show_write_failures(&mut self) {
        for failure in self.file_writer.take_failures() {
            if failure.file == crate::persist::File::Drafts {
                self.drafts_not_written();
            }
            self.toasts.notice(
                crate::ui::toasts::Kind::Error,
                format!(
                    "{} could not be saved: {}",
                    failure.file.label(),
                    failure.error
                ),
            );
        }
    }

    /// The Woke signal: woke after the last visit and not settled.
    pub(crate) fn woke_at(&self, thread: &crate::model::Thread) -> Option<String> {
        let woke = crate::snooze::woke_at(thread, self.now)?;
        let woke_time = crate::timeline::parse_time(&woke)?;
        let seen = self
            .last_visited(thread)
            .and_then(|at| crate::timeline::parse_time(&at))
            .is_some_and(|visited| visited >= woke_time);
        (!seen && thread.settled_override.as_deref() != Some("settled")).then_some(woke)
    }

    /// `thread.pin`, at the top of the pinned block on servers that order
    /// pins (`threadPinReorder`).
    pub(crate) fn pin_command(&self, thread_id: &str) -> Value {
        let mut command = crate::model::command("thread.pin", thread_id);
        if self.capability("threadPinReorder")
            && let Some(key) = crate::ui::sidebar::top_pin_key(&self.state.threads)
        {
            command["orderKey"] = json!(key);
        }
        command
    }

    /// `useAcknowledgeThreadWoke`: the wake at `at` was seen, on the server
    /// when it tracks visits (it keeps the later time), else here.
    pub(crate) fn acknowledge_woke(&mut self, thread_id: &str, at: &str) {
        let tracked = self
            .state
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .is_some_and(|t| t.last_visited_at.is_some());
        if tracked {
            let mut command = crate::model::command("thread.visit", thread_id);
            command["visitedAt"] = json!(at);
            self.dispatch(command);
        } else {
            self.mark_visited(thread_id, at);
        }
    }

    /// `markThreadUnread`: the visit moves to just before the latest
    /// completion, on the server when it tracks visits.
    pub(crate) fn mark_unread(&mut self, thread: &crate::model::Thread) {
        if thread.last_visited_at.is_some() {
            self.dispatch(crate::model::command("thread.mark-unread", &thread.id));
            return;
        }
        let Some(completed) = thread
            .latest_run
            .as_ref()
            .and_then(|r| r.completed_at.as_deref())
            .and_then(crate::timeline::parse_time)
        else {
            return;
        };
        let visited = (completed - chrono::Duration::milliseconds(1))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        self.last_visited.insert(thread.id.clone(), visited);
        self.save_visits();
    }

    pub(crate) fn is_unread(&self, thread: &crate::model::Thread) -> bool {
        pluto_core::notifications::is_unread(thread, self.last_visited(thread).as_deref())
    }

    pub(crate) fn start_draft(&mut self, project_id: Option<String>) {
        if self.in_panel() {
            self.in_main_view(move |app| app.start_draft(project_id));
            return;
        }
        let project_id = project_id
            .or_else(|| self.current_thread().map(|t| t.project_id.clone()))
            .or_else(|| self.draft_project().map(|p| p.id));
        self.leave_draft();
        self.select_thread(None);
        // A draft clears the sidebar's selection.
        self.selection.clear();
        self.selection_anchor = None;
        self.draft_project_id = project_id;
        // A new draft starts from its project's default or the last model
        // picked (`applyStickyState`), not from the last draft's pick.
        self.composer_selection.remove(&self.draft_key);
        self.fallback_options.remove(&self.draft_key);
        self.draft_env_mode = None;
        self.draft_workspace = None;
    }

    /// Dispatches a request reply; the request stays "responding" until the
    /// server receipt (or failure) for this command arrives.
    pub(crate) fn dispatch_reply(&mut self, command: Value, request_id: &str) {
        if let Some(id) = command["commandId"].as_str() {
            self.reply_commands
                .insert(id.to_owned(), request_id.to_owned());
        }
        self.responding.insert(request_id.to_owned());
        self.dispatch(command);
    }

    /// The server runs on this machine (a loopback URL), so its paths are
    /// this machine's paths.
    pub(crate) fn server_is_local(&self) -> bool {
        url::Url::parse(self.connect.server.trim())
            .ok()
            .and_then(|url| match url.host()? {
                url::Host::Domain(host) => Some(host == "localhost"),
                url::Host::Ipv4(ip) => Some(ip.is_loopback()),
                url::Host::Ipv6(ip) => Some(ip.is_loopback()),
            })
            .unwrap_or(false)
    }

    /// Sends a command: project mutations go to `projects.mutate`, thread
    /// commands to `orchestration.dispatchCommand`.
    pub(crate) fn dispatch(&mut self, command: Value) {
        // An opposite action expires what could be undone.
        if let (Some(kind), Some(thread)) = (command["type"].as_str(), command["threadId"].as_str())
        {
            self.undo.invalidate(kind, thread);
        }
        if self.block_turn_starts && command["type"] == "message.dispatch" {
            self.notify(
                crate::ui::toasts::Kind::Warning,
                "Turn starts are blocked in this run",
            );
            return;
        }
        if command["type"]
            .as_str()
            .is_some_and(|t| t.starts_with("project."))
        {
            let key = format!(
                "project-mutation:{}",
                command["commandId"].as_str().unwrap_or_default()
            );
            self.send_request(key, "projects.mutate", command);
            return;
        }
        if self.provider_act_confirmed(&command) {
            return;
        }
        self.send(Action::Dispatch(command));
    }

    /// Loads the open thread's turns before its loaded window.
    pub(crate) fn load_earlier_history(&mut self) {
        self.load_earlier_history_through(None);
    }

    /// Loads older turns, through `entry` (a message or plan) when it is
    /// further back than one page.
    pub(crate) fn load_earlier_history_through(&mut self, entry: Option<&str>) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(cursor) = self.state.begin_history_load(&id) else {
            return;
        };
        match self.link.connection() {
            Some(connection) => connection.load_history(&id, &cursor, entry),
            None => self
                .state
                .history_failed(&id, &cursor, "Environment is not connected.".into()),
        }
    }

    /// Why nothing can leave for the server now.
    pub(crate) fn send_block(&self) -> Option<&'static str> {
        if self.link.lost().is_some_and(|lost| lost.refused) {
            Some(KEY_REFUSED)
        } else {
            (!self.link.synced()).then_some(NOT_CONNECTED)
        }
    }

    pub(crate) fn send(&mut self, action: Action) {
        match &action {
            Action::Stream {
                key,
                method,
                payload,
            } => {
                self.streams.retain(|(open, ..)| open != key);
                self.streams.push((key.clone(), method, payload.clone()));
            }
            Action::StopStream(key) => {
                self.streams.retain(|(open, ..)| open != key);
                // A request may be stopped too (a search): no reply will come.
                self.replies.asked.remove(key);
            }
            _ => {}
        }
        // Without a synchronized server a command fails at once (sent
        // early it would end the connection); subscriptions open once it is.
        // With no session at all (the connection screen), nothing goes.
        let session = self.link.connection().is_some() || self.link.lost().is_some();
        if session {
            self.note_asked(&action);
        }
        // What is for the agent of a thread that left for another machine fails here too,
        // whatever sends it.
        let refusal = self.send_block().or_else(|| match &action {
            Action::Dispatch(command) => self.departure_refusal(command),
            _ => None,
        });
        let route = match &action {
            _ if !session => None,
            Action::Dispatch(command) => {
                let id = command["commandId"].as_str();
                id.map(|id| Route::Command(id.to_owned()))
            }
            Action::Request { key, .. } => Some(Route::Rpc(key.clone())),
            _ => None,
        };
        // What a message goes after waits like the message, whatever it is.
        let step = |id: &String| self.turn_sends.contains_key(&format!("after:{id}"));
        let sent = match (refusal, &route) {
            (Some(reason), _) => Err(reason),
            (None, Some(Route::Command(id))) if step(id) => Ok(self.link.send_kept(action)),
            (None, _) => Ok(self.link.send(action)),
        };
        let failure = sent.map_or_else(Some, |sent| (!sent).then_some(TOO_MANY));
        if let (Some(why), Some(route)) = (failure, route) {
            self.fail_locally(Event::Failed(route, why.into()));
        }
    }

    /// Compares the panels themselves: every thread that ever had one is there, and this runs at
    /// each frame.
    fn save_changed_panels(&mut self) {
        let tabs = self.server_browser.addresses();
        let same = |(panels, saved_tabs): &(_, _)| *panels == self.panels && *saved_tabs == tabs;
        if self.saved_panels.as_ref().is_some_and(same) {
            return;
        }
        self.note_kept_threads(false);
        if self.saved_panels.is_some() {
            save_ui_state(self);
        }
        self.saved_panels = Some((self.panels.clone(), tabs));
    }

    /// The thread `id` as the list has it.
    pub(crate) fn listed_thread(&self, id: &str) -> Option<&Arc<Thread>> {
        self.state.threads.get(id)
    }

    /// The open thread's shell row, or for a thread the shell does not
    /// list (an archived one) the row its projection gives.
    pub(crate) fn current_thread(&self) -> Option<Arc<Thread>> {
        self.thread_row(self.selected.as_deref()?)
    }

    /// The same for `id`, one of the threads on screen.
    pub(crate) fn thread_row(&self, id: &str) -> Option<Arc<Thread>> {
        self.listed_thread(id).cloned().or_else(|| {
            self.open_detail(id)
                .and_then(|d| d.shell_thread())
                .map(Arc::new)
        })
    }

    /// The open thread's projection, once its subscription has delivered it.
    pub(crate) fn current_detail(&self) -> Option<Arc<crate::model::Detail>> {
        self.open_detail(self.selected.as_deref()?)
    }

    pub(crate) fn blocks_turn_starts(&self) -> bool {
        self.block_turn_starts
    }

    /// The project a new thread starts in: the explicit draft project, else
    /// the open project of the most recently created thread the lists hold.
    pub(crate) fn draft_project(&self) -> Option<Project> {
        if self.selected.is_some() {
            return None;
        }
        if let Some(id) = &self.draft_project_id
            && let Some(project) = self.state.project(id)
        {
            return Some(project.clone());
        }
        // Pluto: a draft follows the sidebar's mode. Chat opens a new chat;
        // Code takes the latest code thread's project, never a chat space,
        // which would show "How can I help?" in Code.
        if self.chat_mode() {
            return self.new_chats_project();
        }
        let code_project = |p: &&Project| {
            p.archived_at.is_none()
                && !self.is_chats(p)
                && !self.is_temporary_chats(p)
                && !self.is_chat_project(p)
        };
        let projects = || self.state.projects.iter().filter(code_project);
        let threads = &self.state.threads;
        let latest = threads.newest_of(projects().map(|p| p.id.as_str()));
        latest
            .and_then(|t| self.state.project(&t.project_id))
            .or_else(|| projects().next())
            .cloned()
    }

    /// Where `thread` works: its worktree, else its project's folder.
    fn cwd_of(&self, thread: &Thread) -> Option<String> {
        if let Some(path) = &thread.worktree_path {
            return Some(path.clone());
        }
        self.state
            .project(&thread.project_id)
            .map(|p| p.workspace_root.clone())
    }

    /// Where the thread `id` works, while it is listed or open.
    pub(crate) fn thread_cwd(&self, id: &str) -> Option<String> {
        let open = || self.current_thread().filter(|thread| thread.id == id);
        let thread = self.listed_thread(id).cloned().or_else(open)?;
        self.cwd_of(&thread)
    }

    /// Whether the thread being drawn works in the folder that the panel's files and the
    /// terminals are of: always, but for one in the panel with a folder of its own.
    pub(crate) fn shares_main_folder(&self) -> bool {
        if !self.in_panel() {
            return true;
        }
        let main = self.main_thread_id();
        let main = main.and_then(|main| self.listed_thread(main));
        let main = main.and_then(|main| self.cwd_of(main));
        main.is_some() && main == self.workspace_cwd()
    }

    pub(crate) fn workspace_cwd(&self) -> Option<String> {
        if let Some(thread) = self.current_thread() {
            return self.cwd_of(&thread);
        }
        if let Some(path) = self.draft_workspace().and_then(|w| w.worktree.clone()) {
            return Some(path);
        }
        self.draft_project().map(|p| p.workspace_root)
    }

    pub(crate) fn connect_now(&mut self, ctx: &egui::Context) {
        if self
            .shell_server
            .as_deref()
            .is_some_and(|server| server != self.connect.server.trim())
        {
            self.forget_server();
        }
        self.connect.error = None;
        self.connect.busy = true;
        let key = self.connect.token.clone();
        self.link.aim(self.connect.server.clone(), Some(key));
        if let Err(error) = self.link.open(crate::repaint(ctx)) {
            self.connect.error = Some(error);
            self.connect.busy = false;
        }
    }

    /// Another server: nothing of the last one's shell stays, and the
    /// streams the sidebar and the preview keep open are asked for again.
    pub(crate) fn forget_server(&mut self) {
        // What was written in the panel is a draft of that server's thread, not of the next one's.
        let left = self.shell_server.take();
        let left = left.unwrap_or_else(|| self.connect.server.clone());
        let next = std::mem::replace(&mut self.connect.server, left.clone());
        self.leave_file_edits(left.trim(), next.trim());
        self.files.forget_server();
        self.close_pane();
        self.forget_side_chats();
        // What waited for that server goes to no other: its words are drafts there again.
        self.give_back_all();
        self.link.forget_server();
        self.connect.server = next;
        self.forget_requests();
        self.state = State::default();
        self.selected = None;
        // What was being written stays in the composer, now a new thread's.
        self.composer_owner = self.draft_key.clone();
        self.forget_replies();
        // What was to follow their receipts is not for another server.
        self.commands_lost();
        self.panes = Default::default();
        self.recent = Default::default();
        self.subagents = Default::default();
        self.run_stops = Default::default();
        self.context_readings = Default::default();
        self.announcer.forget_server();
        self.thread_retry.clear();
        self.streams.clear();
        self.vcs = None;
        self.watched_vcs = None;
        self.terminal_metadata.clear();
        self.terminal_metadata_open = false;
        self.forget_local_servers();
        self.thread_search = Default::default();
        self.forget_thread_repositories();
        self.forget_git();
        self.server_browser.leave();
        self.leave_pages();
        self.server_previews_listed.clear();
        self.preview.reopening.clear();
        self.preview.clearing_profile = false;
        self.resent.clear();
        // It deletes by itself what no thread takes.
        self.unwanted_uploads.clear();
        self.mcp_sign_ins.forget_server();
        self.command_outputs.forget_server();
        self.tools.forget_server();
        self.organize = Default::default();
        self.deleted_threads.forget_server();
        self.forget_projects();
        self.folders.forget_server();
        self.worktree_layout.forget_server();
        self.add_instance = None;
        // Its question was about that server.
        self.confirm = None;
        self.access.forget_server();
        self.links.forget_server();
        self.handoffs.forget_server();
        self.diagnostics.forget_server();
        self.scheduled.forget_server();
        self.text_generators.forget_server();
        self.voice.forget_server();
        self.read_aloud.forget_server();
        self.workflows.forget_server();
        self.forget_pull_requests();
        self.forget_issues();
        self.unsaved_settings = Default::default();
        self.settings_edits.clear();
        self.provider_saves = Default::default();
        self.forget_chat_files();
    }

    fn sync_vcs_watch(&mut self) {
        let cwd = self.workspace_cwd();
        if cwd != self.watched_vcs {
            self.watched_vcs = cwd.clone();
            self.send(Action::WatchVcs(cwd));
        }
    }

    /// Status messages join the toasts, which draw at the top right.
    fn status_toast(&mut self, ui: &mut egui::Ui, rect: Rect) {
        if let Some((kind, message)) = self.status.take() {
            self.toasts.notice(kind, message);
        }
        self.tick_git_toast(ui.ctx());
        let open = self.selected.clone();
        match self.toasts.show(ui, rect, open.as_deref()) {
            Some(crate::ui::toasts::Action::GitAction(run)) => self.run_git_action(*run),
            Some(crate::ui::toasts::Action::OpenUrl(url)) => {
                self.open_pull_request_at(&url, false);
            }
            Some(crate::ui::toasts::Action::OpenThread(thread_id)) => {
                self.settings_page = None;
                self.open_thread_route(thread_id);
            }
            Some(crate::ui::toasts::Action::OpenInEditor(path)) => {
                if let Some(editor) = self.preferred_editor() {
                    self.open_in_editor(&path, editor);
                }
            }
            Some(crate::ui::toasts::Action::PermissionNotice(open)) => {
                let environment = self.state.config["environment"]["environmentId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.dismissed_notices
                    .insert(format!("permission-update:{environment}"));
                save_ui_state(self);
                if open {
                    self.open_settings_page(crate::ui::settings::CONNECTIONS_PAGE);
                }
            }
            Some(crate::ui::toasts::Action::Clone { project, action }) => {
                self.clone_action(&project, action);
            }
            Some(crate::ui::toasts::Action::ReviewLayout(project)) => {
                self.review_refused_layout(&project);
            }
            Some(crate::ui::toasts::Action::ReplaceDraft(prompt)) => {
                self.replace_draft(prompt);
            }
            Some(crate::ui::toasts::Action::Copy(text)) => ui.ctx().copy_text(text),
            Some(crate::ui::toasts::Action::SaveDownload(tab, id)) => {
                self.save_download(tab, &id, ui.ctx());
            }
            Some(crate::ui::toasts::Action::DropDownloads(tab)) => self.drop_downloads(tab),
            Some(crate::ui::toasts::Action::OpenProject(project)) => {
                self.settings_page = None;
                self.start_draft(Some(project));
            }
            Some(crate::ui::toasts::Action::Dismiss) | None => {}
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self) {
        self.voice.stop();
        self.read_aloud.stop();
        self.last_thread_notifications();
        self.rewinds_lost();
        self.save_drafts();
        if self.prs.unsaved() || self.issues.unsaved() {
            save_ui_state(self);
        }
        if let (Some(path), Some(([width, height], maximized))) = (
            window_path(self.client_settings_path.as_deref()),
            self.window,
        ) {
            let value =
                serde_json::json!({"width": width, "height": height, "maximized": maximized});
            self.file_writer
                .write(crate::persist::File::Window, path, value.to_string());
        }
        // No window is left to show a failure in: it goes to the log.
        for failure in self.file_writer.finish() {
            eprintln!(
                "pluto: {} could not be saved: {}",
                failure.file.label(),
                failure.error
            );
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        theme::set_blue_orange_diffs(self.client_setting("diffColorScheme") == "blue-orange");
        crate::ui::widgets::set_time_format(
            self.client_setting("timestampFormat")
                .as_str()
                .unwrap_or("locale"),
        );
        // The text menu's Copy lands as a copy event for this pass.
        if std::mem::take(&mut self.pending_copy) {
            ui.ctx().input_mut(|i| i.events.push(egui::Event::Copy));
        }
        self.now = chrono::Utc::now();
        // Back in the window: a connection that died meanwhile (a suspend,
        // a network change) shows within seconds rather than 45.
        let focused = ui.ctx().input(|i| i.focused);
        let (inner, maximized, fullscreen) = ui.ctx().input(|i| {
            let viewport = i.viewport();
            (viewport.inner_rect, viewport.maximized, viewport.fullscreen)
        });
        if let Some(maximized) = maximized {
            let size = match (maximized || fullscreen == Some(true), inner) {
                (false, Some(inner)) => Some([inner.width(), inner.height()]),
                _ => self.window.map(|(size, _)| size),
            };
            self.window = size.map(|size| (size, maximized));
        }
        let back = focused && !self.focused;
        self.focused = focused;
        if back {
            // A server out of reach is tried at once, one that refused the key too: this and the
            // notice's button are all that tries it again.
            if self.link.waits() {
                self.link.hurry();
            }
            self.link.ping();
        }
        if back {
            self.folders.window_back();
        }
        self.next_turn(ui.ctx());
        self.watch_side_chat_start(ui.ctx());
        self.poll_events();
        self.follow_rewinds(ui.ctx());
        self.take_finished_uploads();
        self.poll_thread_find(ui.ctx());
        self.thread_notifications(ui.ctx());
        self.egui_ctx = Some(ui.ctx().clone());
        self.follow_keyboard(ui.ctx());
        self.apply_typography(ui.ctx());
        if self.connected() {
            self.request_favicons();
        }
        self.show_write_failures();
        self.save_drafts_when_idle(ui.ctx());
        self.watch_project_clones();
        self.poll_prompt_links();
        crate::ui::video::sweep();
        self.poll_reconnect(ui.ctx());
        let rect = ui.max_rect();
        self.quit_hold(ui, rect);
        self.flush_file_edits(ui.ctx());
        self.proactive_panels();
        self.sync_server_previews();
        self.sync_panes(ui.ctx(), rect);
        self.watch_worktree_setups();
        // The panels are saved when they change.
        self.save_changed_panels();
        // Whatever led away from it: a notification, a link, a toast.
        if self.settings_page != Some(crate::ui::tools_settings::TOOLS_PAGE) {
            self.tools.leave();
        }
        self.watch_access();
        self.watch_diagnostics();
        self.watch_voice(ui.ctx());
        self.watch_read_aloud(ui.ctx());
        self.watch_workflows();
        self.watch_pull_requests(ui.ctx());
        self.watch_issues(ui.ctx());
        self.watch_links();
        self.watch_move();
        self.watch_recent_threads(ui.ctx());
        // These dialogs take their keys before the rest of the window.
        let over_window =
            self.links.dialog_open() || self.handoffs.dialog_open() || self.layout_dialog_open();
        if self.screen == Screen::Main {
            self.layout_dialog(ui, rect);
            self.links_dialog(ui, rect);
            self.handoff_dialog(ui, rect);
        }
        match self.screen {
            Screen::Connect => self.connect_screen(ui, rect),
            Screen::Main if self.settings_page.is_some() => {
                self.settings_shortcuts(ui);
                self.settings_screen(ui, rect);
                self.status_toast(ui, rect);
                self.memory_edit_dialog(ui, rect);
                self.confirm_dialog(ui, rect);
                self.rewind_dialog(ui, rect);
                self.snooze_dialog(ui, rect);
                self.link_pull_request_dialog(ui, rect);
                self.add_instance_dialog(ui, rect);
                self.action_editor_dialog(ui, rect);
                self.scheduled_task_editor(ui, rect);
                self.icon_picker_dialog(ui, rect);
                self.command_palette(ui, rect);
            }
            Screen::Main => {
                self.sync_vcs_watch();
                // The image preview takes its keys before the rest of the
                // window; its layer stays on top.
                self.lightbox_dialog(ui, rect);
                self.video_dialog(ui, rect);
                if !over_window {
                    self.palette_shortcuts(ui);
                }
                self.pull_request_keys(ui);
                if self.page != Some(Page::Design) {
                    self.apply_studio();
                }
                // A key may have opened another thread or its panel since: the ones pressed with it
                // are for what is drawn now.
                self.sync_panes(ui.ctx(), rect);
                self.mark_threads_visited();
                let Layout {
                    sidebar,
                    docked,
                    workspace,
                    main,
                    place,
                } = self.layout(rect);
                let covering = place == Place::Over;
                // What lies under the panel is not there for the pointer either, whether a row
                // asks for its clicks and the wheel or reads them itself.
                let whole = ui.clip_rect();
                if covering {
                    let edge = rect.right() - self.panel_width;
                    let in_sight = Rect::from_min_max(whole.min, Pos2::new(edge, whole.bottom()));
                    ui.set_clip_rect(in_sight);
                }
                if let Some(page) = self.page {
                    match page {
                        Page::Usage => self.usage_page(ui, main),
                        Page::PullRequests => self.pull_requests_page(ui, main),
                        Page::Issues => self.issues_page(ui, main),
                        Page::Design => self.design_home_page(ui, main),
                        Page::Workflows => self.workflows_page(ui, main),
                    }
                } else if place == Place::Alone {
                } else if let Some(height) = self
                    .drawer_height(main.height())
                    .filter(|_| self.current_thread().is_some())
                {
                    let split = main.bottom() - height;
                    self.main_area(
                        ui,
                        Rect::from_min_max(main.min, Pos2::new(main.right(), split)),
                    );
                    self.terminal_drawer(
                        ui,
                        Rect::from_min_max(Pos2::new(main.left(), split), main.max),
                    );
                } else {
                    self.main_area(ui, main);
                }
                ui.set_clip_rect(whole);
                if place != Place::Closed {
                    let left = if covering {
                        rect.right() - self.panel_width
                    } else {
                        main.right()
                    };
                    let panel = Rect::from_min_max(Pos2::new(left, rect.top()), rect.max);
                    self.panel_drawn_at(panel);
                    if covering {
                        // Over the chat: a shadow on its edge.
                        let shadow = egui::epaint::Shadow {
                            offset: [0, 0],
                            blur: 24,
                            spread: 0,
                            color: egui::Color32::from_black_alpha(90),
                        };
                        ui.painter()
                            .add(shadow.as_shape(panel, egui::CornerRadius::ZERO));
                        ui.painter().rect_filled(panel, 0.0, theme::background());
                    }
                    self.diff_panel(ui, panel);
                }
                if docked {
                    self.sidebar(ui, sidebar);
                    self.sidebar_resize_handle(ui, sidebar);
                } else {
                    self.sidebar_sheet(ui, rect, sidebar);
                }
                self.thread_menu(ui);
                self.text_menu(ui);
                self.cite_overlays(ui);
                self.in_panel_pane(|app| app.cite_overlays(ui));
                self.poll_media_open();
                self.media_menu(ui);
                self.open_in_menu(ui);
                self.git_menu(ui);
                self.git_dialogs(ui, rect);
                self.plan_menu(ui);
                self.plan_save_dialog(ui, rect);
                self.publish_dialog(ui, rect);
                self.bubble_context_popover(ui);
                self.preview_end_frame(ui.ctx());
                self.html_renders_end_frame(ui.input(|i| i.time));
                self.mcp_apps_end_frame(ui.input(|i| i.time));
                self.design_end_frame();
                self.status_toast(ui, workspace);
                self.command_palette(ui, rect);
                self.recent_threads_list(ui, rect);
                self.chat_project_dialog(ui, rect);
                self.memory_edit_dialog(ui, rect);
                self.confirm_dialog(ui, rect);
                self.rewind_dialog(ui, rect);
                self.snooze_dialog(ui, rect);
                self.link_pull_request_dialog(ui, rect);
                self.pull_request_dialog(ui, rect);
                self.prices_dialog(ui, rect);
                self.action_editor_dialog(ui, rect);
                self.scheduled_task_editor(ui, rect);
                self.voice_setup_dialog(ui, rect);
            }
        }
        if self.screen == Screen::Main {
            self.follow_areas(ui, rect);
        }
        self.announce(ui.ctx());
        // On every screen: what no longer shows a command's output, the local servers or the state
        // of a thread's repositories no longer asks for them.
        self.command_outputs_end_frame();
        self.discovered_servers_end_frame();
        self.thread_repositories_end_frame();
        crate::ui::question_previews::end_frame(ui.ctx());
        self.settle_keyboard(ui.ctx());
        self.settle_provider_page(ui.ctx());
        self.settle_server_settings();
        // Relative times tick; repaint at least once a minute.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(30));
    }
}

impl App {
    /// Opens the first thread whose title starts with `prefix` (tests and the bench).
    pub fn open_thread_titled(&mut self, prefix: &str) -> bool {
        let id = self
            .state
            .threads
            .iter()
            .find(|t| t.title.starts_with(prefix))
            .map(|t| t.id.clone());
        let found = id.is_some();
        if found {
            self.select_thread(id);
        }
        found
    }

    /// The id, project and title of the first thread whose title starts
    /// with `prefix` (dev benches).
    pub fn thread_titled(&self, prefix: &str) -> Option<(String, String, String)> {
        self.state
            .threads
            .iter()
            .find(|t| t.title.starts_with(prefix))
            .map(|t| (t.id.clone(), t.project_id.clone(), t.title.clone()))
    }

    /// Asks for the open thread's next page of older turns; whether some are
    /// still to load or loading (dev benches).
    pub fn load_earlier_turns(&mut self) -> bool {
        self.load_earlier_history();
        self.current_detail()
            .is_some_and(|d| d.history.has_more || d.history.loading)
    }

    /// How many messages of the open thread are loaded (dev benches).
    pub fn loaded_messages(&self) -> usize {
        self.current_detail().map_or(0, |d| {
            d.turn_items
                .iter()
                .filter(|i| i.kind == "user_message" || i.kind == "assistant_message")
                .count()
        })
    }

    /// Opens the diff panel on the open thread's last run (dev benches).
    pub fn open_last_diff(&mut self) {
        let run = self
            .current_detail()
            .and_then(|d| d.checkpoints.iter().rev().find_map(|c| c.run_id.clone()));
        if let Some(run) = run {
            self.open_diff(&run, None);
        }
    }

    /// Starts a draft in a project and returns its composer model as
    /// "instance/model" (tests).
    pub fn draft_model_in(&mut self, project_id: &str) -> String {
        self.start_draft(Some(project_id.to_owned()));
        let selection = self.composer_model_selection(true);
        format!("{}/{}", selection.instance_id, selection.model)
    }

    /// Opens a workspace file in the right panel (dev benches).
    pub fn show_file(&mut self, path: &str) {
        self.open_file(path.to_owned());
    }

    /// Opens a workspace file with Markdown rendered (dev benches).
    pub fn show_rendered_file(&mut self, path: &str) {
        self.files.render_markdown = true;
        self.open_file(path.to_owned());
    }

    /// Shows a settings page, or closes settings (dev benches).
    pub fn show_settings(&mut self, page: Option<usize>) {
        match page {
            Some(page) => self.open_settings_page(page),
            None => self.settings_page = None,
        }
    }

    /// Whether the shell (and the selected thread, if any) has loaded.
    pub fn is_loaded(&self) -> bool {
        self.connected()
            && !self.state.projects.is_empty()
            && self
                .selected
                .as_ref()
                .is_none_or(|id| self.state.detail.as_ref().is_some_and(|d| d.id() == id))
    }
}

impl App {
    /// Applies an item of the shell's stream. What was worked out from the projects is dropped,
    /// unless the item is about a thread, as nearly all of them are.
    fn shell_event(&mut self, item: &Value) -> Result<(), String> {
        let kind = item["kind"].as_str().unwrap_or_default();
        if !kind.starts_with("thread.") {
            self.issues.cache.projects_changed();
        }
        self.state.shell(item)
    }

    /// Shows `config`/`shell` stream items without a server (tests, previews).
    pub fn load_offline(&mut self, config: &Value, shell: &Value) -> Result<(), String> {
        self.state.config_event(config);
        self.shell_event(shell)?;
        self.screen = Screen::Main;
        Ok(())
    }

    /// Answers an RPC request without a server (`key` as the client asked).
    pub fn load_offline_reply(&mut self, key: &str, value: Value) {
        self.rpc_result(key.to_owned(), Ok(value));
    }

    /// Applies a shell stream item without a server (benches).
    pub fn load_offline_shell(&mut self, item: &Value) -> Result<(), String> {
        self.shell_event(item)
    }

    /// Applies a thread stream item for the selected thread without a server.
    pub fn load_offline_thread(&mut self, item: &Value) -> Result<(), String> {
        let selected = self.selected.clone().unwrap_or_default();
        self.state.thread(&selected, item)
    }

    /// Opens the first thread whose title starts with `prefix` in the right panel, beside the
    /// selected one, and gives its id (dev benches).
    pub fn open_beside_titled(&mut self, prefix: &str) -> Option<String> {
        let (id, ..) = self.thread_titled(prefix)?;
        self.open_related_thread(&id, Some(crate::ui::thread_pane::OpenIntent::Primary));
        Some(id)
    }

    /// The same as `loaded_messages`, of the thread in the right panel (dev benches).
    pub fn loaded_beside(&mut self) -> usize {
        self.in_panel_pane(|app| app.loaded_messages()).unwrap_or(0)
    }

    /// Applies a thread stream item for the thread in the right panel without a server.
    pub fn load_offline_beside(&mut self, item: &Value) -> Result<(), String> {
        self.in_panel_pane(|app| app.load_offline_thread(item))
            .unwrap_or_else(|| Err("no thread in the panel".into()))
    }

    pub fn selected_thread_id(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn expanded_turns(&self) -> usize {
        self.expansion.turns.len()
    }
}

impl App {
    /// Opens the diff panel on a run's changes, revealing (expanding) `file`.
    pub(crate) fn open_diff(&mut self, run_id: &str, file: Option<String>) {
        // A repository's checkpoint has no turn: the run's own one tells it.
        let count = self.current_detail().and_then(|d| {
            d.checkpoints
                .iter()
                .filter(|c| c.run_id.as_deref() == Some(run_id))
                .find_map(|c| c.app_run_ordinal)
        });
        if let (Some(count), Some(thread)) = (count, self.selected.clone()) {
            self.diff_scopes
                .insert(thread, crate::ui::diff_panel::DiffScope::Turn(count));
        }
        if let Some(panel) = self.panel_mut() {
            panel.open = true;
            panel.show(PanelTab::Diff, |t| *t == PanelTab::Diff);
        }
        if let Some(file) = file {
            if let Some(thread) = &self.selected {
                self.diff_repositories.show_all(thread);
            }
            self.diff_tree_selected = Some(file.clone());
            self.diff_reveal = Some(file);
        }
    }

    /// The main thread's right panel. What the thread in it opens goes there too.
    pub(crate) fn panel(&self) -> Panel {
        self.main_thread_id()
            .and_then(|id| self.panels.get(id))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn panel_mut(&mut self) -> Option<&mut Panel> {
        let id = self.main_thread_id()?.clone();
        Some(self.panels.entry(id).or_default())
    }

    pub(crate) fn panel_open(&self) -> bool {
        self.panel().open
    }

    pub(crate) fn send_request(&mut self, key: String, method: &'static str, payload: Value) {
        self.send(Action::Request {
            key,
            method,
            payload,
        });
    }

    fn rpc_result(&mut self, key: String, result: Result<Value, String>) {
        if self.thread_find_result(&key, &result)
            || self.command_output_result(&key, &result)
            || self.local_servers_result(&key, &result)
            || self.thread_repositories_result(&key, &result)
            || self.turn_item_result(&key, &result)
            || self.work_locally_result(&key, &result)
            || self.turn_send_result(&key, &result)
            || self.scratch_result(&key, &result)
            || self.open_in_result(&key, &result)
            || self.deleted_threads_result(&key, &result)
            || self.file_menu_result(&key, &result)
            || self.file_save_result(&key, &result)
            || self.server_preview_result(&key, &result)
            || self.markdown_task_result(&key, &result)
            || self.git_result(&key, &result)
            || self.plan_result(&key, &result)
            || self.publish_result(&key, &result)
            || self.command_menu_result(&key, &result)
            || self.html_render_url_result(&key, &result)
            || self.mcp_app_result(&key, &result)
            || self.design_home_result(&key, &result)
            || self.design_result(&key, &result)
            || self.chat_project_result(&key, &result)
            || self.chat_mode_result(&key, &result)
            || self.thread_search_result(&key, &result)
            || self.branch_result(&key, &result)
            || self.scheduled_result(&key, &result)
            || self.chat_file_result(&key, &result)
            || self.terminal_write_result(&key, &result)
            || self.file_upload_result(&key, &result)
            || self.notice_result(&key, &result)
            || self.secret_result(&key, &result)
            || self.pasted_key_result(&key, &result)
            || self.agent_request_result(&key, &result)
            || self.mcp_sign_in_result(&key, &result)
            || self.tools_result(&key, &result)
            || self.organize_settings_result(&key, &result)
            || self.access_result(&key, &result)
            || self.links_result(&key, &result)
            || self.folders_result(&key, &result)
            || self.layout_result(&key, &result)
            || self.move_result(&key, &result)
            || self.diagnostics_result(&key, &result)
            || self.text_generators_result(&key, &result)
            || self.workflows_result(&key, &result)
            || self.pull_request_result(&key, &result)
            || self.issue_result(&key, &result)
            || self.server_settings_result(&key, &result)
            || self.provider_sign_in_result(&key, &result)
            || self.provider_install_result(&key, &result)
            || self.acp_agents_result(&key, &result)
            || self.acp_registry_result(&key, &result)
            || self.auth_session_result(&key, &result)
            || self.project_result(&key, &result)
            || self.clone_result(&key, &result)
            || self.worktree_setup_result(&key, &result)
            || self.commit_result(&key, &result)
            || self.diff_folders_result(&key, &result)
            || self.answer_file_result(&key, &result)
            || self.rewind_folder_result(&key, &result)
        {
            return;
        }
        if let Some(ctx) = self.egui_ctx.clone()
            && self.preview_url_result(&key, &result, &ctx)
        {
            return;
        }
        if let Some(project) = key.strip_prefix("favicon:") {
            if let Some(ctx) = self.egui_ctx.clone() {
                self.favicon_url(project, result, &ctx);
            }
        } else if let Some(video) = key.strip_prefix("video-url:") {
            let base = url::Url::parse(self.connect.server.trim()).ok();
            let url = result.ok().and_then(|r| {
                let relative = r["relativeUrl"].as_str()?.to_owned();
                Some(base?.join(&relative).ok()?.to_string())
            });
            crate::ui::video::set_source(video, url);
        } else if let Some(id) = key.strip_prefix("attachment:") {
            if let Some(ctx) = self.egui_ctx.clone() {
                self.attachment_url(id, result, &ctx);
            }
        } else if key.starts_with("diff:") {
            self.diffs
                .insert(key, crate::ui::diff_panel::DiffLoad::from_result(result));
        } else if let Some(rest) = key.strip_prefix("preview:") {
            // "preview:<kind>:..." — one source of `review.getDiffPreview`.
            let kind = rest.split(':').next().unwrap_or_default().to_owned();
            if let Ok(value) = &result
                && let Some(source) = value["sources"]
                    .as_array()
                    .and_then(|s| s.iter().find(|s| s["kind"] == kind.as_str()))
                && let (Some(head), Some(base)) =
                    (source["headRef"].as_str(), source["baseRef"].as_str())
            {
                self.diff_branch_refs
                    .insert(key.clone(), (head.to_owned(), base.to_owned()));
            }
            let (load, lazy) = crate::ui::diff_panel::DiffLoad::from_preview(result, &kind);
            // A new comparison: its files' patches load again.
            let prefix = format!("diff-file:{key}\0");
            self.diff_file_patches
                .retain(|k, _| !k.starts_with(&prefix));
            if lazy {
                self.diff_lazy.insert(key.clone());
            } else {
                self.diff_lazy.remove(&key);
            }
            self.diffs.insert(key, load);
        } else if key.starts_with("diff-file:") {
            let path = key.rsplit('\0').next().unwrap_or_default().to_owned();
            let kind = key
                .strip_prefix("diff-file:preview:")
                .and_then(|rest| rest.split(':').next())
                .unwrap_or_default()
                .to_owned();
            let truncated = result.as_ref().ok().is_some_and(|value| {
                value["sources"]
                    .as_array()
                    .and_then(|s| s.iter().find(|s| s["kind"] == kind.as_str()))
                    .is_some_and(|s| s["truncated"] == true)
            });
            let file = match crate::ui::diff_panel::DiffLoad::from_preview(result, &kind).0 {
                crate::ui::diff_panel::DiffLoad::Loaded(loaded) => loaded
                    .files
                    .into_iter()
                    .find(|f| f.diff.path == path)
                    .ok_or_else(|| "Diff no longer available. Refresh the comparison.".to_owned()),
                crate::ui::diff_panel::DiffLoad::Failed(error) => Err(error),
                crate::ui::diff_panel::DiffLoad::Loading => return,
            };
            self.diff_file_patches.insert(key, Some((file, truncated)));
        } else if key.starts_with("usage-summary:") {
            self.usage.summaries.insert(key, result);
        } else if let Some(summary) = key.strip_prefix("usage-rates:") {
            // Pricing refreshed (or not): rescan the window either way.
            let window = self.usage.window.clone().unwrap_or_default();
            if summary == crate::ui::usage_summary::summary_key(&window) {
                self.send_request(summary.to_owned(), "server.getUsageSummary", window);
            }
        } else if let Some(id) = key.strip_prefix("settings:providerInstances:") {
            self.provider_instance_saved(id, result);
        } else if key.starts_with("project-mutation:") {
            if let Err(error) = result {
                self.notify(crate::ui::toasts::Kind::Error, error);
            }
        } else if key == "usage-limits" {
            self.usage.now = chrono::Utc::now();
        } else if key.starts_with("term") {
            self.terminals.receive(&key, result);
        } else if key.starts_with("files-") {
            self.files.receive(&key, result);
        } else if key.starts_with("refs:") {
            self.diff_refs.insert(key, result);
        } else if key.starts_with("diff-contents:") {
            let lines = result.map(|value| {
                let text = value["newContents"].as_str().unwrap_or_default();
                let text = text.strip_suffix('\n').unwrap_or(text);
                Arc::new(text.split('\n').map(str::to_owned).collect())
            });
            self.diff_contents.insert(key, lines);
        } else if key.starts_with("keybinding-") {
            if let Err(error) = result {
                self.notify(
                    crate::ui::toasts::Kind::Error,
                    format!("Could not save the keybinding: {error}"),
                );
            }
        } else if key.starts_with("content-search:") {
            self.content_search.receive(&key, result);
        } else if key == "providers-refresh" {
            self.providers_refreshing = false;
        } else if key.starts_with(crate::ui::command_menu::workspace_catalog::ANSWER) {
            self.workspace_catalog_answered(&key, &result);
        } else if key == crate::ui::session_restart::REFRESH {
            self.restart_refreshed(result);
        } else if key == "sidebar-terminal-metadata" {
            if let Ok(event) = result {
                self.terminal_metadata_event(&event);
            }
        } else if key.starts_with("stop-workflow:") {
            if result.is_err() {
                self.toasts.add(crate::ui::toasts::Toast::new(
                    crate::ui::toasts::Kind::Error,
                    "Could not stop workflow",
                ));
            }
        } else if key == "storage-cleanup-report" {
            if let Ok(report) = result {
                self.storage_report = (!report.is_null()).then_some(report);
            }
        } else if key == "storage-cleanup-run" {
            self.storage_running = false;
            match result {
                Ok(report) => {
                    if let Some(failure) = report["entries"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|e| e["outcome"] == "failed")
                    {
                        self.toasts.add(
                            crate::ui::toasts::Toast::new(
                                crate::ui::toasts::Kind::Error,
                                "Cleanup failed",
                            )
                            .description(failure["reason"].as_str().unwrap_or_default()),
                        );
                    }
                    self.storage_report = Some(report);
                }
                Err(error) => {
                    self.toasts.add(
                        crate::ui::toasts::Toast::new(
                            crate::ui::toasts::Kind::Error,
                            "Could not run cleanup",
                        )
                        .description(error),
                    );
                }
            }
        } else if key == "source-control-discovery" {
            self.discovery.pending = false;
            self.discovery.result = Some(result);
        } else if key == "archived" {
            self.archived = Some(result);
        } else if key.starts_with("vcs-init:") {
            self.vcs_init = None;
            match result {
                // Re-subscribe so the header picks up the new repository.
                Ok(_) => self.watched_vcs = None,
                Err(error) => self.notify(
                    crate::ui::toasts::Kind::Error,
                    format!("Could not initialize Git: {error}"),
                ),
            }
        }
    }

    /// False once the workspace status says it is not a repository
    /// (`gitStatus?.isRepo ?? true`).
    pub(crate) fn workspace_is_repo(&self) -> bool {
        let Some(cwd) = self.workspace_cwd() else {
            return true;
        };
        self.vcs
            .as_ref()
            .filter(|(c, _)| *c == cwd)
            .is_none_or(|(_, status)| status["isRepo"] != false)
    }

    /// Makes a repository of the folder `cwd`, one at a time.
    pub(crate) fn initialize_git(&mut self, cwd: String) {
        if self.vcs_init.is_some() || !self.connected() {
            return;
        }
        self.vcs_init = Some(cwd.clone());
        self.send_request(
            format!("vcs-init:{cwd}"),
            "vcs.init",
            serde_json::json!({ "cwd": cwd }),
        );
    }
}

impl App {
    /// Thread whose title is being edited inline, if any.
    pub fn renaming_thread(&self) -> Option<&str> {
        self.renaming.as_ref().map(|(id, _)| id.as_str())
    }
}

/// `toLocaleString()`'s digit groups: 1234 → "1,234".
fn group_digits(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `window.json` beside the client settings file.
fn window_path(settings: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    Some(settings?.with_file_name("window.json"))
}

/// The window's size and maximized state at the last exit.
pub fn saved_window(settings: Option<&std::path::Path>) -> Option<([f32; 2], bool)> {
    let value = crate::persist::read_json(&window_path(settings)?)?;
    let size = [
        value["width"].as_f64()? as f32,
        value["height"].as_f64()? as f32,
    ];
    let sane = size.iter().all(|side| (100.0..=16384.0).contains(side));
    sane.then_some((size, value["maximized"] == true))
}

/// `visited.json` beside the client settings file.
fn visits_path(settings: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    Some(settings?.with_file_name("visited.json"))
}

fn ui_state_path(settings: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    Some(settings?.with_file_name("ui-state.json"))
}

fn read_ui_state(settings: Option<&std::path::Path>) -> serde_json::Value {
    ui_state_path(settings)
        .and_then(|path| crate::persist::read_json(&path))
        .unwrap_or_default()
}

pub(crate) fn save_ui_state(app: &App) {
    if let Some((path, text)) = ui_state(app) {
        let file = crate::persist::File::InterfaceState;
        app.file_writer.write(file, path, text);
    }
}

/// The same, for what may only happen once it is on the disk (`Writer::write_told`); `None` for an
/// app without a settings file, which writes nothing.
pub(crate) fn save_ui_state_told(
    app: &App,
) -> Option<std::sync::mpsc::Receiver<crate::persist::Ended>> {
    let (path, text) = ui_state(app)?;
    let file = crate::persist::File::InterfaceState;
    Some(app.file_writer.write_told(file, path, text))
}

fn ui_state(app: &App) -> Option<(std::path::PathBuf, String)> {
    let path = ui_state_path(app.client_settings_path.as_deref())?;
    let value = serde_json::json!({
        "lastEditor": app.last_editor,
        "renderMarkdown": app.files.render_markdown,
        "renderTable": app.files.render_table,
        "terminalDrawers": crate::ui::terminal_drawer::drawers_to_json(&app.drawers),
        "panels": panels_to_json(&app.panels, &app.server_browser),
        "seenThreads": app.deleted_threads.saved(),
        "stickyModels": app.sticky_models,
        "pullRequestWords": app.prs.unsent(),
        "pullRequestMergeMethod": app.prs.merge_method(),
        "issueFilters": app.issues.filters(),
        "newWorktrees": app.new_worktrees.saved(),
        "issueWords": app.issues.unsent(),
        // Only these are kept across runs: the server version, the permissions, and the model of
        // few languages that the person keeps for dictation.
        "dismissedNotices": app
            .dismissed_notices
            .iter()
            .filter(|id| {
                id.starts_with("server-version:")
                    || id.starts_with("permission-update:")
                    || id.starts_with(crate::ui::voice::KEPT_MODEL)
            })
            .collect::<Vec<_>>(),
    });
    Some((path, value.to_string()))
}

/// The persisted thread visits (empty without a settings path).
fn load_visits(settings: Option<&std::path::Path>) -> std::collections::HashMap<String, String> {
    visits_path(settings)
        .and_then(|path| crate::persist::read_json(&path))
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// An app with no server and no settings file, in a test harness.
#[cfg(test)]
pub(crate) fn offline_harness() -> egui_kittest::Harness<'static, App> {
    let mut harness = egui_kittest::Harness::builder().build_eframe(|cc| {
        App::new(
            cc,
            Options {
                server: None,
                token: None,
                client_settings_path: None,
                block_turn_starts: true,
            },
        )
    });
    // Nothing listens there: the default is the server that this machine may run.
    harness.state_mut().connect.server = "http://127.0.0.1:1".into();
    harness
}

#[cfg(test)]
mod reply_tests;

#[cfg(test)]
mod write_tests {
    use super::*;

    /// A file of the client's that cannot be written says so, rather than the change being lost
    /// unseen: here the settings' folder is a file.
    #[test]
    fn a_write_that_fails_is_shown() {
        let root = std::env::temp_dir().join(format!("pluto-write-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let blocker = root.join("not-a-folder");
        std::fs::write(&blocker, "").unwrap();
        let mut harness = offline_harness();
        harness.state_mut().client_settings_path = Some(blocker.join("settings.json"));
        harness.state_mut().save_visits();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let shown = loop {
            harness.step();
            let titles = harness.state().toasts.titles().join("\n");
            if titles.contains("could not be saved") {
                break true;
            }
            if std::time::Instant::now() > deadline {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        // A write still waiting would make the folder again under the removal.
        harness.state_mut().client_settings_path = None;
        harness.state().file_writer.wait_idle();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(shown, "no toast said the visits were not saved");
    }
}

#[cfg(test)]
mod draft_project_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_draft_starts_in_the_open_project_of_the_latest_listed_thread() {
        let mut harness = offline_harness();
        let app = harness.state_mut();
        let at = |day: u32| format!("2026-01-{day:02}T00:00:00.000Z");
        let archived = json!({"id": "archived", "workspaceRoot": "/w/archived",
            "archivedAt": at(1)});
        let idle = json!({"id": "idle", "workspaceRoot": "/w/idle"});
        let used = json!({"id": "used", "workspaceRoot": "/w/used", "archivedAt": null});
        let thread = |id: &str, project: &str, day: u32, lineage: Value| {
            json!({"id": id, "projectId": project, "title": id, "createdAt": at(day),
                "updatedAt": at(day), "lineage": lineage})
        };
        let mut start = |projects: Value, threads: Value| {
            let config = json!({"type": "snapshot", "config": {"providers": []}});
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
                "projects": projects, "threads": threads}});
            app.load_offline(&config, &shell).unwrap();
            app.draft_project().map(|project| project.id)
        };
        let projects = json!([archived, idle, used]);
        let main = thread("main", "used", 1, json!({}));
        // Later threads that no list holds, or whose project is archived.
        let side = thread("side", "idle", 2, json!({"sideChat": true}));
        let step = thread("step", "idle", 3, json!({"workflowStep": true}));
        let agent = thread(
            "agent",
            "idle",
            4,
            json!({"relationshipToParent": "subagent"}),
        );
        let gone = thread("gone", "archived", 5, json!({}));
        assert_eq!(
            start(projects.clone(), json!([main, side, step, agent, gone])).as_deref(),
            Some("used")
        );
        // No thread to follow: the first open project, if there is one.
        assert_eq!(start(projects, json!([gone])).as_deref(), Some("idle"));
        assert_eq!(start(json!([archived]), json!([gone])), None);
        // An archived project the user picked is still theirs to draft in.
        app.draft_project_id = Some("archived".into());
        assert_eq!(app.draft_project().unwrap().id, "archived");
    }
}

#[cfg(test)]
mod thread_retry_tests {
    use super::*;
    use crate::protocol::{Action, Connection, Event, Route};

    #[test]
    fn a_launched_thread_is_subscribed_again_once_the_server_lists_it() {
        let mut harness = egui_kittest::Harness::builder().build_eframe(|cc| {
            App::new(
                cc,
                Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: true,
                },
            )
        });
        let ctx = harness.ctx.clone();
        let (connection, actions, events) = Connection::fake(crate::repaint(&ctx));
        let app = harness.state_mut();
        app.link.hold(connection);
        app.link.config(&json!({"type": "snapshot"}));
        app.select_thread(Some("new".into()));
        assert!(matches!(actions.try_recv(), Ok(Action::Select(Some(id))) if id == "new"));

        // The subscription failed: the server had not created the thread yet.
        events
            .send(Event::Failed(
                Route::Thread("new".into()),
                "Failed to load orchestration V2 thread new".into(),
            ))
            .unwrap();
        app.poll_events();
        assert!(app.status.is_none());
        assert!(actions.try_recv().is_err());

        // The shell lists it: one new subscription.
        app.state.threads.push(Arc::new(crate::model::Thread {
            id: "new".into(),
            ..Default::default()
        }));
        app.poll_events();
        assert!(matches!(actions.try_recv(), Ok(Action::Select(Some(id))) if id == "new"));
        app.poll_events();
        assert!(actions.try_recv().is_err());
    }

    #[test]
    fn provider_update_checks_are_turned_off_once_per_settings_arrival() {
        let mut harness = egui_kittest::Harness::builder().build_eframe(|cc| {
            App::new(
                cc,
                Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: false,
                },
            )
        });
        let ctx = harness.ctx.clone();
        let (connection, actions, events) = Connection::fake(crate::repaint(&ctx));
        let app = harness.state_mut();
        app.link.hold(connection);
        let turn_off_requests = |app: &mut App, event: serde_json::Value| {
            events.send(Event::Data(Route::Config, event)).unwrap();
            app.poll_events();
            let mut found = Vec::new();
            while let Ok(action) = actions.try_recv() {
                if let Action::Request {
                    method: "server.updateSettings",
                    payload,
                    ..
                } = action
                {
                    found.push(payload);
                }
            }
            found
        };
        let off = serde_json::json!({"patch": {"enableProviderUpdateChecks": false}});
        let updated = |settings: serde_json::Value| serde_json::json!({"type": "settingsUpdated", "payload": {"settings": settings}});

        // The key absent, as in a server that never set it: one request.
        let snapshot = serde_json::json!({"type": "snapshot", "config": {"settings": {}}});
        assert_eq!(turn_off_requests(app, snapshot), std::slice::from_ref(&off));
        assert_eq!(
            app.state.config["settings"]["enableProviderUpdateChecks"],
            false
        );
        // True: one request; false: none; absent again: one.
        let on = updated(serde_json::json!({"enableProviderUpdateChecks": true}));
        assert_eq!(turn_off_requests(app, on), std::slice::from_ref(&off));
        let already_off = updated(serde_json::json!({"enableProviderUpdateChecks": false}));
        assert!(turn_off_requests(app, already_off).is_empty());
        let absent = updated(serde_json::json!({"theme": "dark"}));
        assert_eq!(turn_off_requests(app, absent), [off]);
        // Other config events carry no settings.
        let providers =
            serde_json::json!({"type": "providerStatuses", "payload": {"providers": []}});
        assert!(turn_off_requests(app, providers).is_empty());
    }

    fn app() -> egui_kittest::Harness<'static, App> {
        egui_kittest::Harness::builder().build_eframe(|cc| {
            App::new(
                cc,
                Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: false,
                },
            )
        })
    }

    #[test]
    fn each_thread_keeps_its_draft() {
        let mut harness = app();
        let app = harness.state_mut();
        app.select_thread(Some("a".into()));
        app.composer = "for a".into();
        app.select_thread(Some("b".into()));
        assert!(app.composer.is_empty());
        app.composer = "for b".into();
        app.select_thread(None);
        app.composer = "a new thread".into();
        app.select_thread(Some("a".into()));
        assert_eq!(app.composer, "for a");
        app.select_thread(Some("b".into()));
        assert_eq!(app.composer, "for b");
        app.select_thread(None);
        assert_eq!(app.composer, "a new thread");
    }

    #[test]
    fn a_refused_message_comes_back_and_a_lost_session_reconnects() {
        let mut harness = app();
        let ctx = harness.ctx.clone();
        let (connection, actions, events) = Connection::fake(crate::repaint(&ctx));
        let app = harness.state_mut();
        app.link.hold(connection);
        app.link.config(&json!({"type": "snapshot"}));
        app.screen = Screen::Main;
        app.select_thread(Some("t".into()));
        while actions.try_recv().is_ok() {}
        app.composer = "hello".into();
        let draft = app.take_composer();
        app.hold_sent("command:c1".into(), "t".into(), draft);
        events
            .send(Event::Failed(
                Route::Command("c1".into()),
                "Refused.".into(),
            ))
            .unwrap();
        app.poll_events();
        assert_eq!(app.composer, "hello");
        assert!(
            app.status
                .as_ref()
                .is_some_and(|(_, s)| s.contains("back in the composer"))
        );

        // A stream is open, then the connection drops.
        app.send(Action::Stream {
            key: "scheduled-tasks".into(),
            method: "scheduledTasks.subscribe",
            payload: serde_json::json!({}),
        });
        events.send(Event::Disconnected("gone".into())).unwrap();
        app.poll_events();
        assert!(app.screen == Screen::Main);
        assert!(app.link.lost().is_some() && !app.connected());
        // The notice waits 2 s before it shows.
        assert_eq!(app.composer_notices(true).len(), 0);
        app.link.lose_earlier(LOST_SHOWS);
        assert_eq!(app.composer_notices(true).len(), 1);
        // Meanwhile a command fails at once instead of ending the next connection.
        app.send(Action::Request {
            key: "mutation:x".into(),
            method: "server.getSettings",
            payload: serde_json::json!({}),
        });
        assert_eq!(app.local_failures.len(), 1);

        // The next connection synchronizes: the stream and the thread come back.
        let (connection, actions, events) = Connection::fake(crate::repaint(&ctx));
        app.link.hold(connection);
        events
            .send(Event::Data(
                Route::Config,
                serde_json::json!({"type": "snapshot", "config": {}}),
            ))
            .unwrap();
        app.poll_events();
        assert!(app.link.lost().is_none() && app.link.synced());
        assert!(
            matches!(actions.try_recv(), Ok(Action::Stream { key, .. }) if key == "scheduled-tasks")
        );
        app.state.threads.push(Arc::new(crate::model::Thread {
            id: "t".into(),
            ..Default::default()
        }));
        app.poll_events();
        let mut selected = false;
        while let Ok(action) = actions.try_recv() {
            selected |= matches!(action, Action::Select(Some(ref id)) if id == "t");
        }
        assert!(selected);
    }

    #[test]
    fn the_terminal_badges_stream_opens_once_per_server() {
        let mut harness = app();
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        let opened = |app: &mut App| {
            let (connection, actions, _events) = Connection::fake(crate::repaint(&ctx));
            app.link.hold(connection);
            app.link.config(&json!({"type": "snapshot"}));
            app.screen = Screen::Main;
            app.watch_terminal_metadata();
            app.watch_terminal_metadata();
            std::iter::from_fn(|| actions.try_recv().ok())
                .filter(|action| {
                    matches!(action, Action::Stream { key, .. } if key == "sidebar-terminal-metadata")
                })
                .count()
        };
        assert_eq!(opened(app), 1);
        app.terminal_metadata
            .insert(("e".into(), "t".into()), serde_json::json!({}));
        app.forget_server();
        assert!(app.terminal_metadata.is_empty());
        assert_eq!(opened(app), 1);
    }

    #[test]
    fn a_saved_agents_tab_is_dropped_and_the_rest_of_the_panel_loads() {
        let saved = serde_json::json!({
            "thread-1": {
                "open": true,
                "maximized": false,
                "tabs": [{"kind": "agents"}, {"kind": "diff"}, {"kind": "pull-requests"}],
                "active": 1,
            }
        });
        let panels = panels_from_json(&saved);
        let panel = &panels["thread-1"];
        assert!(panel.tabs == [PanelTab::Diff, PanelTab::PullRequests]);
        assert!(panel.open);
        // The saved active tab, Diff, stays the active one.
        assert_eq!(panel.active, 0);
    }
}
