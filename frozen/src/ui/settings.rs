//! Settings (`routes/settings.tsx`, `SettingsSidebarNav.tsx`,
//! `settingsLayout.tsx`, `SettingsPanels.tsx` `GeneralSettingsPanel`,
//! `ProjectDefaultsSettings.tsx`, `NotificationSettings.tsx`).
//!
//! Ported: the settings sidebar and header, and the General page for the
//! "All projects / All environments" scope. Server settings save through
//! `server.updateSettings`; client settings live in memory (upstream keeps
//! them in local storage). Not ported: the other pages, settings search, the
//! scope pickers, the default model pickers, the token-streaming warning and
//! the background activity details dialog.
use std::sync::LazyLock;

use eframe::egui::{
    self, Color32, CornerRadius, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::snooze_presets::{self, SnoozePreset};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::context_menu;
use crate::ui::diagnostics_settings::DIAGNOSTICS_PAGE;
use crate::ui::fallback_model;
use crate::ui::keybindings::{NEW_BINDING_LINE, new_binding_lines};
use crate::ui::memory_settings::MEMORY_PAGE;
use crate::ui::projects_page::PROJECT_PAGE;
use crate::ui::scheduled_tasks::SCHEDULED_TASKS_PAGE;
use crate::ui::secret_field::{REDACTED, field_id};
use crate::ui::server_browser::profile;
use crate::ui::server_settings::Place;
use crate::ui::settings_parts::{follow_keyboard, paint_text, told};
use crate::ui::shown_items::{Choice, DETAILS, ROW_LAYOUT};
use crate::ui::tools_settings::TOOLS_PAGE;
use crate::ui::voice_settings::VOICE_PAGE;
use crate::ui::widgets::{self, MenuEntry, MenuItem};

mod layout;

pub(crate) use layout::{
    Flow, Split, TEXT_MAX, TEXT_MIN, control_middle, page_width, row_height, split,
};
use layout::{GUTTER, RowLayout, SLOT, row_mark, scrolls_sideways, title_height, version_font};

/// `SETTINGS_SECTION_LABELS` with their icons (`SETTINGS_SECTION_ICONS`). The sidebar gives a
/// place of their own to those past Archive.
pub const PAGES: [(&str, &str); 16] = [
    ("General", "settings-2"),
    ("Appearance", "palette"),
    ("Keybindings", "keyboard"),
    ("SnapShots", "snap-shot"),
    ("Providers", "bot"),
    ("Integrations", "blocks"),
    ("Source Control", "git-branch"),
    ("Storage", "hard-drive"),
    ("Connections", "link-2"),
    ("Archive", "archive"),
    ("Project", "panels-top-left"),
    ("Personalization", "user-round"),
    ("Scheduled Tasks", "calendar-clock"),
    ("Tools", "wrench"),
    // Behind General's "View diagnostics".
    ("Diagnostics", "gauge"),
    ("Voice", "mic"),
];

#[cfg(test)]
thread_local! {
    /// How many times this thread built the defaults.
    static DEFAULTS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a client setting is until it is chosen.
fn client_default(key: &str) -> &'static Value {
    static DEFAULTS: LazyLock<Value> = LazyLock::new(default_client_settings);
    &DEFAULTS[key]
}

/// `DEFAULT_CLIENT_SETTINGS` for the client keys the General page edits.
pub fn default_client_settings() -> Value {
    #[cfg(test)]
    DEFAULTS_BUILT.set(DEFAULTS_BUILT.get() + 1);
    let mut settings = json!({
        "notificationMode": "off",
        "inAppNotificationsEnabled": false,
        "timestampFormat": "locale",
        "diffIgnoreWhitespace": true,
        "diffFilesCollapsed": true,
        "diffLayout": "stacked",
        "proactivePanelsEnabled": false,
        "showSkillsInSlashMenu": true,
        "composerRichTextEnabled": true,
        "composerCollapseOnScroll": true,
        "sendShortcut": "enter",
        "followUpBehavior": "steer",
        "toolCallVisibility": "showAll",
        "openThreadsAtLastUserMessage": false,
        "chatWidth": "comfortable",
        "diffColorScheme": "red-green",
        "confirmThreadUnpin": false,
        "confirmThreadArchive": false,
        "confirmThreadDelete": true,
        "confirmQuit": "hold",
        "planModeEnabled": false,
        "contextWindowMeterEnabled": true,
        "favorites": [],
        "providerModelPreferences": {},
        "sidebarThreadGroupTint": false,
        // What the sidebar's cards and the details card show (Settings → Appearance).
        "sidebarRowLayout": {},
        "threadDetailsItems": {},
        // Typography (Settings → Appearance).
        "fontFamilySans": "",
        "fontSizeInterface": 16,
        "fontFamilyCode": "",
        "fontSizeCode": 13,
        "wordWrap": true,
        // Dictation (Settings → Voice).
        "speechLanguage": "auto",
        "voiceShortcutMode": "auto",
        "speechTranslateToEnglish": false,
        "speechRemoveFillerWords": true,
        "speechSilenceFiltering": true,
        "speechCleanup": false,
        "speechPostProcessingPrompt": {"mode": "default", "customInstructions": ""},
    });
    // `json!` takes no more keys at once.
    settings["mathRenderingEnabled"] = json!(false);
    settings["chatMathRenderingEnabled"] = json!(true);
    settings
}

/// Pluto's client state kept with the settings but not a setting: the
/// Code | Chat mode, the sidebar's width and its folded groups; and what the person
/// agreed to or wrote for the dictation and for what reads aloud. Loaded back, left alone
/// by Restore device defaults.
const KEPT_STATE: [&str; 6] = [
    "plutoMode",
    "plutoSidebarWidth",
    crate::ui::sidebar_layout::FOLDS,
    "voiceDestination",
    "speechCustomWords",
    pluto_core::read_aloud::SETTING,
];

/// Client settings saved at `path`, over the defaults; a missing or
/// unreadable file falls back to the defaults, one that does not parse is set
/// aside first ([`crate::persist::read_json`]).
pub fn load_client_settings(path: Option<&std::path::Path>) -> Value {
    let mut settings = default_client_settings();
    let saved = path.and_then(crate::persist::read_json);
    if let (Some(Value::Object(saved)), Some(defaults)) = (saved, settings.as_object_mut()) {
        for (key, value) in saved {
            if defaults.contains_key(&key) || KEPT_STATE.contains(&key.as_str()) {
                defaults.insert(key, value);
            }
        }
    }
    settings
}

/// `DEFAULT_SERVER_SETTINGS` for the keys of the ported settings rows.
pub(crate) fn default_server_setting(key: &str) -> Value {
    match key {
        "responseStreamingMode" => json!("paragraph"),
        "continueThreadsAfterServerUpdate" => json!(false),
        "sidebarAutoSettleOnMerge" => json!(true),
        "sidebarAutoSettleAfterDays" => json!(3),
        "newWorktreesStartFromOrigin" => json!(true),
        "addProjectBaseDirectory" => json!(""),
        "defaultRuntimeMode" => json!("full-access"),
        "defaultAutoPull" => json!(false),
        "enableAgentBrowserAccess" => json!(true),
        "defaultProjectScripts" => json!([]),
        "backgroundActivity" => json!({"schemaVersion": 1, "profile": "balanced", "overrides": {}}),
        "textGenerationModelSelection" => json!({
            "instanceId": "codex",
            "model": "gpt-6-luna",
            "options": [{"id": "reasoningEffort", "value": "low"}],
        }),
        "sourceControlWritingStyle" => json!({
            "mode": "repo_conventions",
            "customInstructions": "",
            "followChangeRequestTemplates": true,
        }),
        "workflowSkippedRunsKept" => json!(500),
        "keepAwakeWhileAgentsWork" => json!(true),
        // Pluto's server has the suggested prompt off, where T3's has it on (its `PLUTO.md`).
        "promptSuggestionsEnabled"
        | "sidebarAutoSettleKeepPullRequests"
        | "autoResumeLimitedThreads"
        | "snoozeLimitedThreads"
        | "fastWorktreeCheckout"
        | "removeAgentCreditsOnMerge"
        | "backgroundCompactionEnabled"
        | "threadGroupsEnabled"
        | "hideTaggedThreads" => json!(false),
        "snoozePresets" => snooze_presets::defaults()
            .iter()
            .map(SnoozePreset::to_value)
            .collect(),
        "branchNamingMode" => json!("static"),
        "branchNamePrefix" => json!("t3"),
        "threadTitleInstructions" | "branchNameInstructions" | "worktreesDirectory" => json!(""),
        "usageHistoryRetentionDays" => json!(92),
        _ => Value::Null,
    }
}

const NOTIFICATION_MODES: [(&str, &str); 4] = [
    ("off", "Off"),
    ("notifications", "Notifications only"),
    ("sound", "Sound only"),
    ("notifications-and-sound", "Notifications with sound"),
];
/// `confirmQuit`.
const QUIT_MODES: [(&str, &str); 3] = [
    ("direct", "Direct"),
    ("hold", "Hold"),
    ("double-click", "Double press"),
];
const TIMESTAMP_FORMATS: [(&str, &str); 3] = [
    ("locale", "System default"),
    ("12-hour", "12-hour"),
    ("24-hour", "24-hour"),
];
/// `ResponseStreamingMode` (v0.1.0 dropped v0.0.45's `token`).
const RESPONSE_STREAMING: [(&str, &str, &str); 2] = [
    (
        "turn",
        "Wait for the full response",
        "Text appears once the agent finishes its turn.",
    ),
    (
        "paragraph",
        "Show finished paragraphs",
        "Each paragraph or code block appears as soon as it is complete.",
    ),
];
const DIFF_FILE_STATES: [(&str, &str); 2] = [("expanded", "Expanded"), ("collapsed", "Collapsed")];
const DIFF_LAYOUTS: [(&str, &str); 2] = [("stacked", "Stacked"), ("split", "Split")];
const SEND_SHORTCUTS: [(&str, &str); 3] = [
    ("enter", "Enter"),
    ("mod-enter-multiline", "Ctrl + Enter for multiline prompts"),
    ("mod-enter", "Ctrl + Enter always"),
];
const FOLLOW_UPS: [(&str, &str); 2] = [("queue", "Queue"), ("steer", "Steer")];
/// `TOOL_CALL_VISIBILITY_LABELS`.
const TOOL_CALLS: [(&str, &str); 4] = [
    ("showAll", "Show all"),
    ("hideSuccessful", "Hide successful"),
    ("hideAll", "Hide all"),
    ("zen", "Zen"),
];
const BACKGROUND_PROFILES: [(&str, &str, &str); 3] = [
    (
        "balanced",
        "Balanced",
        "Pauses probes for idle clients, locked hosts, or low power mode.",
    ),
    (
        "performance",
        "Performance",
        "Allows scoped background probes while any subscribed client remains connected.",
    ),
    (
        "battery-saver",
        "Battery saver",
        "Also pauses background probes when the host or client is on battery.",
    ),
];
const ENV_MODES: [(&str, &str); 2] = [("local", "Current checkout"), ("worktree", "New worktree")];
const SUBMODULES: [(&str, &str); 3] = [
    ("recursive", "Recursive"),
    ("top-level", "Top level only"),
    ("none", "Skip"),
];

/// Index of the Keybindings page in `PAGES`.
pub const KEYBINDINGS_PAGE: usize = 2;
/// Index of the Storage page in `PAGES`.
pub const STORAGE_PAGE: usize = 7;
/// Pages with a native port; the others show a notice.
const PORTED_PAGES: [usize; 10] = [
    0,
    1,
    KEYBINDINGS_PAGE,
    SNAP_SHOT_PAGE,
    STORAGE_PAGE,
    CONNECTIONS_PAGE,
    ARCHIVE_PAGE,
    SOURCE_CONTROL_PAGE,
    INTEGRATIONS_PAGE,
    PROVIDERS_PAGE,
];
/// Index of the Source Control page in `PAGES`.
pub const SOURCE_CONTROL_PAGE: usize = 6;
/// Index of the Providers page in `PAGES`.
pub const PROVIDERS_PAGE: usize = 4;
/// Index of the Integrations page in `PAGES`.
pub const INTEGRATIONS_PAGE: usize = 5;
/// Index of the Connections page in `PAGES`.
pub const CONNECTIONS_PAGE: usize = 8;
/// Index of the SnapShots page in `PAGES`.
pub const SNAP_SHOT_PAGE: usize = 3;
/// Index of the Archive page in `PAGES`.
pub const ARCHIVE_PAGE: usize = 9;
/// A select trigger sized to its label (`w-auto`).
const AUTO_WIDTH: f32 = 0.0;
/// What the switch after a model's buttons takes, with the gap before it.
const MODEL_SWITCH: f32 = 38.0;
const ROW_PAD_X: f32 = 16.0;
const ROW_PAD_Y: f32 = 12.0;
/// Where the notice of an unavailable group starts, past its icon.
const NOTICE_LEFT: f32 = 38.0;
/// `bg-card/40` over the page.
pub(crate) fn card_fill() -> Color32 {
    theme::mix(theme::background(), theme::card(), 0.4)
}
/// `border-border/60`.
pub(crate) fn card_border() -> Color32 {
    theme::mix(theme::background(), theme::border(), 0.6)
}
/// `border-border/50` between rows.
pub(crate) fn row_divider() -> Color32 {
    theme::mix(theme::background(), theme::border(), 0.5)
}

/// Where a setting lives.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Store {
    Client,
    Server,
}

pub(crate) enum Control {
    Switch(bool),
    /// Options as (value, label); `width` is the trigger width.
    Select {
        value: String,
        options: Vec<(String, String)>,
        width: f32,
        icon: Option<&'static str>,
    },
    /// The items to show or not, chosen in a menu that stays open (`ThreadDetailsItemsRow`):
    /// `Select` tells the one that changes.
    Choices {
        heading: &'static str,
        choices: Vec<Choice>,
    },
    Number(i64),
    /// A text input (`Input size="sm"`) committing on blur.
    Field {
        value: String,
        placeholder: String,
        width: f32,
    },
    /// A write-only password input (`control: "password"`): the server never
    /// sends the secret, only whether one is saved, and the typed value is
    /// committed on blur, then dropped; it does not outlive its field either
    /// (`secret_field`).
    Secret {
        saved: bool,
        placeholder: String,
        width: f32,
    },
    /// A text area under the row (`Textarea rows={4}`), committing on blur.
    Lines {
        value: String,
        placeholder: &'static str,
    },
    /// `RetentionControl`: a day count with its switch, or "Off".
    Retention(Option<i64>),
    /// A rule that deletes, shown as the user left it until the button `confirm`, under the row,
    /// saves it (`server_settings::deletions`).
    Unconfirmed {
        control: Box<Control>,
        confirm: String,
    },
    Text(String),
    /// The default model buttons: model label with its provider glyph, traits.
    Model {
        label: String,
        icon: Option<&'static str>,
        traits: Option<String>,
        /// A trailing switch that shows the picker while on.
        switch: Option<bool>,
    },
    Button(&'static str),
    /// A switch, then the row's actions menu button (`MoreHorizontalIcon`).
    SwitchMenu(bool),
    /// `Button variant="outline" size="sm"` with a leading icon.
    OutlineIcon {
        label: &'static str,
        icon: &'static str,
        icon_size: f32,
    },
    /// `Button variant="outline" size="xs"` with a leading icon.
    OutlineXs {
        label: &'static str,
        icon: &'static str,
    },
    /// The project icon row: the icon, "Choose icon" and "Choose file".
    ProjectIcon(Box<crate::model::Project>),
    /// `Button variant="destructive-outline" size="sm"` with a leading icon.
    Destructive {
        label: &'static str,
        icon: &'static str,
    },
    /// Drawn by the page itself, this wide, around `control_middle`.
    Page(f32),
    /// Words to read at the end of the row, such as a size.
    Note(String),
    None,
}

impl Control {
    /// The control at the end of the row.
    fn drawn(&self) -> &Self {
        match self {
            Self::Unconfirmed { control, .. } => control,
            _ => self,
        }
    }
}

pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) status: Option<String>,
    /// Server rows show the inheritance indicator beside the title.
    pub(crate) layers: bool,
    pub(crate) reset: bool,
    pub(crate) control: Control,
}

pub(crate) struct Section {
    pub(crate) title: String,
    /// Archive groups show their project's icon before the title.
    pub(crate) project: Option<crate::model::Project>,
    /// `SettingsUnavailableGroup`: a warning notice above rows dimmed to 64%.
    pub(crate) unavailable: Option<&'static str>,
    pub(crate) rows: Vec<Row>,
}

pub(crate) enum RowAction {
    Toggle(bool),
    Select(String),
    Number(i64),
    Text(String),
    Reset,
    Click,
    /// A secondary click at this position (archived rows).
    Menu(Pos2),
}

fn options(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(v, l)| ((*v).to_owned(), (*l).to_owned()))
        .collect()
}

impl App {
    pub(crate) fn open_settings(&mut self) {
        crate::ui::typography::prefetch_families();
        self.settings_page = Some(0);
        self.open_menu = None;
    }

    pub(crate) fn client_setting(&self, key: &str) -> Value {
        self.client_settings
            .get(key)
            .cloned()
            .unwrap_or_else(|| client_default(key).clone())
    }

    fn server_setting(&self, key: &str) -> Value {
        let value = self.scoped_setting(key);
        if value.is_null() {
            default_server_setting(key)
        } else {
            value
        }
    }

    /// Writes one setting: client keys in memory, server keys with
    /// `server.updateSettings` (applied locally right away).
    pub(crate) fn update_setting(&mut self, store: Store, key: &str, value: Value) {
        match store {
            Store::Client => {
                self.client_settings[key] = value.clone();
                self.save_client_settings();
                // The diff panel starts from these client defaults.
                match key {
                    "diffIgnoreWhitespace" => {
                        self.diff_ignore_whitespace = value.as_bool().unwrap_or(true)
                    }
                    "diffLayout" => self.diff_split = value == "split",
                    // `wordWrap`: the diff and file views start wrapped or not.
                    "wordWrap" => {
                        let wrap = value != false;
                        self.diff_wrap = wrap;
                        self.files.wrap = wrap;
                    }
                    _ => {}
                }
            }
            Store::Server => {
                // A project scope writes the project's override; keys it
                // cannot override are not written (their rows are inert).
                if self.is_project_scope() {
                    if crate::ui::settings_scope::is_project_scoped(key) {
                        self.write_project_override(key, value);
                    }
                    return;
                }
                if !self.state.config["settings"].is_object() {
                    self.state.config["settings"] = json!({});
                }
                self.state.config["settings"][key] = value.clone();
                self.send_request(
                    format!("settings:{key}"),
                    "server.updateSettings",
                    json!({ "patch": { key: value } }),
                );
            }
        }
    }

    /// Sends a `server.updateSettings` patch and applies it locally the way
    /// the server does (`deepMerge`: nested objects merge, other values
    /// replace), so sibling entries such as other provider instances stay.
    pub(crate) fn patch_server_settings(&mut self, patch: Value) {
        fn merge(current: &mut Value, patch: &Value) {
            match (current.as_object_mut(), patch.as_object()) {
                (Some(current), Some(patch)) => {
                    for (key, value) in patch {
                        merge(current.entry(key.clone()).or_insert(Value::Null), value);
                    }
                }
                _ => *current = patch.clone(),
            }
        }
        if !self.state.config["settings"].is_object() {
            self.state.config["settings"] = json!({});
        }
        merge(&mut self.state.config["settings"], &patch);
        let key = patch
            .as_object()
            .and_then(|o| o.keys().next())
            .cloned()
            .unwrap_or_default();
        self.send_request(
            format!("settings:{key}"),
            "server.updateSettings",
            json!({ "patch": patch }),
        );
    }

    /// Pluto cuts provider update checks (ADR-0022): each time the server's
    /// settings arrive with them on (or without the key, which the server
    /// reads as on), asks the server to turn them off. The local copy is
    /// patched at once, so one arrival sends one request.
    pub(crate) fn turn_off_provider_update_checks(&mut self) {
        let settings = &self.state.config["settings"];
        if settings.is_object() && settings["enableProviderUpdateChecks"] != false {
            self.patch_server_settings(json!({"enableProviderUpdateChecks": false}));
        }
    }

    /// The picker's favorites from the client `favorites` setting
    /// (`{provider, model}` entries, keyed `provider/model` here).
    pub(crate) fn load_favorites(&mut self) {
        self.favorite_models = self.client_settings["favorites"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some(format!(
                    "{}/{}",
                    f["provider"].as_str()?,
                    f["model"].as_str()?
                ))
            })
            .collect();
    }

    /// Saves the picker's favorites to the client `favorites` setting.
    pub(crate) fn save_favorites(&mut self) {
        let entries: Vec<Value> = self
            .favorite_models
            .iter()
            .filter_map(|key| key.split_once('/'))
            .map(|(provider, model)| json!({"provider": provider, "model": model}))
            .collect();
        self.update_setting(Store::Client, "favorites", Value::Array(entries));
    }

    /// Writes the client settings next to the other app config, off this thread
    /// ([`crate::persist`]).
    pub(crate) fn save_client_settings(&self) {
        let Some(path) = self.client_settings_path.clone() else {
            return;
        };
        match serde_json::to_string_pretty(&self.client_settings) {
            Ok(text) => self
                .file_writer
                .write(crate::persist::File::Settings, path, text),
            Err(error) => eprintln!("could not save client settings: {error}"),
        }
    }

    /// Every General row, for pages that reuse some (the Project page).
    pub(crate) fn general_rows(&self) -> Vec<Row> {
        self.general_sections()
            .into_iter()
            .flat_map(|section| section.rows)
            .collect()
    }

    /// The fallback model's: one for the whole environment, where the server has it.
    fn fallback_model_row(&self) -> Option<Row> {
        if !self.has_fallback_model() || self.is_project_scope() {
            return None;
        }
        let saved = self.server_setting(fallback_model::KEY);
        let chosen = serde_json::from_value::<crate::model::ModelSelection>(saved.clone()).ok();
        let chosen = chosen.filter(|selection| !selection.model.is_empty());
        let (label, icon) = match &chosen {
            Some(selection) => self.model_label(selection),
            None => ("None".to_owned(), None),
        };
        Some(Row {
            id: fallback_model::ROW.into(),
            title: "Fallback model".into(),
            description: "Used for new threads when the default model's provider is out of usage. \
                A thread that its limit stopped offers to resume with it."
                .into(),
            status: None,
            layers: true,
            reset: !saved.is_null(),
            control: Control::Model {
                label,
                icon,
                traits: chosen.and_then(|selection| self.traits_button_label(&selection)),
                switch: None,
            },
        })
    }

    fn general_sections(&self) -> Vec<Section> {
        let client_select = |key: &str, list: &[(&str, &str)], width: f32| Control::Select {
            value: self
                .client_setting(key)
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            options: options(list),
            width,
            icon: None,
        };
        let is_default = |key: &str| self.client_setting(key) == *client_default(key);
        let server_default = |key: &str| self.server_setting(key) == default_server_setting(key);
        let switch = |key: &str| Control::Switch(self.client_setting(key) == true);

        // New threads (`ProjectDefaultsSettings`, category "general"),
        // read at the selected scope.
        let scoped = |key: &str| self.scoped_setting(key);
        let project_scope = self.is_project_scope();
        let selection =
            serde_json::from_value::<crate::model::ModelSelection>(scoped("defaultModelSelection"))
                .ok()
                .filter(|s| !s.model.is_empty())
                .unwrap_or_else(|| self.composer_model_selection(true));
        let (model, model_icon) = self.model_label(&selection);
        let runtime = scoped("defaultRuntimeMode")
            .as_str()
            .unwrap_or("full-access")
            .to_owned();
        let runtime_icon = crate::ui::pickers::RUNTIME_MODES
            .iter()
            .find(|m| m.0 == runtime)
            .map(|m| m.2);
        let env_mode = scoped("defaultThreadEnvMode")
            .as_str()
            .unwrap_or("local")
            .to_owned();
        let submodules = scoped("worktreeSubmodules")
            .as_str()
            .unwrap_or("recursive")
            .to_owned();
        let mut new_threads = Section {
            title: "New threads".into(),
            project: None,
            unavailable: None,
            rows: vec![
                Row {
                    id: "default-model".into(),
                    title: "Model".into(),
                    description: if project_scope {
                        "Model for new threads in this project."
                    } else {
                        "Default model for new threads. Projects can override it."
                    }
                    .into(),
                    status: scoped("defaultModelSelection")
                        .is_null()
                        .then(|| "Automatic".to_owned()),
                    layers: true,
                    reset: false,
                    control: Control::Model {
                        label: model,
                        icon: model_icon,
                        traits: self.traits_button_label(&selection),
                        switch: None,
                    },
                },
                Row {
                    id: "default-permissions".into(),
                    title: "Permissions".into(),
                    description: if project_scope {
                        "Permissions for new threads in this project."
                    } else {
                        "Default permissions for new threads. Projects can override them."
                    }
                    .into(),
                    status: None,
                    layers: true,
                    reset: false,
                    control: Control::Select {
                        value: runtime,
                        options: crate::ui::pickers::RUNTIME_MODES
                            .iter()
                            .map(|m| (m.0.to_owned(), m.1.to_owned()))
                            .collect(),
                        width: 160.0,
                        icon: runtime_icon,
                    },
                },
                Row {
                    id: "default-workspace".into(),
                    title: "Workspace".into(),
                    description: if project_scope {
                        "Where new threads in this project start."
                    } else {
                        "Where new threads start. Projects can override it."
                    }
                    .into(),
                    status: None,
                    layers: true,
                    reset: false,
                    control: Control::Select {
                        value: env_mode,
                        options: options(&ENV_MODES),
                        width: 160.0,
                        icon: None,
                    },
                },
                Row {
                    id: "worktree-submodules".into(),
                    title: "Submodules".into(),
                    description: if project_scope {
                        "How new worktrees in this project populate git submodules."
                    } else {
                        "How new worktrees populate git submodules. Projects can override it."
                    }
                    .into(),
                    status: None,
                    layers: true,
                    reset: !scoped("worktreeSubmodules").is_null(),
                    control: Control::Select {
                        value: submodules,
                        options: options(&SUBMODULES),
                        width: 160.0,
                        icon: None,
                    },
                },
            ],
        };

        // After the model it stands in for.
        if let Some(row) = self.fallback_model_row() {
            new_threads.rows.insert(1, row);
        }

        let auto_settle_days = self.server_setting("sidebarAutoSettleAfterDays");
        let mut organization = vec![
            Row {
                id: "auto-settle-merged-threads".into(),
                title: "Auto-settle merged threads".into(),
                description: "Settle a thread when its pull request merges. Closed pull requests still settle automatically.".into(),
                status: None,
                layers: true,
                reset: !server_default("sidebarAutoSettleOnMerge"),
                control: Control::Switch(self.server_setting("sidebarAutoSettleOnMerge") == true),
            },
            Row {
                id: "auto-settle-inactive-threads".into(),
                title: "Auto-settle inactive threads".into(),
                description: "Sidebar threads with no activity for this long settle automatically."
                    .into(),
                status: None,
                layers: true,
                reset: auto_settle_days.is_null(),
                control: Control::Switch(!auto_settle_days.is_null()),
            },
        ];
        if let Some(days) = auto_settle_days.as_i64() {
            organization.push(Row {
                id: "days-before-auto-settle".into(),
                title: "Days of inactivity before auto-settle".into(),
                description: "Any new activity un-settles a thread automatically.".into(),
                status: None,
                layers: true,
                reset: days != 3,
                control: Control::Number(days),
            });
        }
        // More on settling, beside the rows above.
        organization.extend(self.server_rows(Place::Organization));
        organization.extend(self.organize_rows());

        let streaming = self
            .server_setting("responseStreamingMode")
            .as_str()
            .unwrap_or("paragraph")
            .to_owned();
        let send = self.client_setting("sendShortcut");
        let follow_up_tail = if send == "mod-enter-multiline" {
            "Press Ctrl + Enter for single-line prompts or Ctrl + Shift + Enter for multiline prompts to do the opposite for one message.".to_owned()
        } else {
            format!(
                "Press Ctrl{} + Enter to do the opposite for one message.",
                if send == "mod-enter" { " + Shift" } else { "" }
            )
        };
        let profile = self.state.config["settings"]["backgroundActivity"]["profile"]
            .as_str()
            .unwrap_or("balanced")
            .to_owned();
        let mut behavior = vec![
            Row {
                id: "thread-notifications".into(),
                title: "Thread notifications".into(),
                description: "System alerts when a thread finishes, fails, or needs input or approval. Applies to this device while Pluto is open. Your desktop plays the sounds, unless it is in do not disturb; with Sound only, a brief notification carries them.".into(),
                status: None,
                layers: false,
                reset: false,
                control: client_select("notificationMode", &NOTIFICATION_MODES, 224.0),
            },
            Row {
                id: "in-app-notifications".into(),
                title: "In-app notifications".into(),
                description: "Show a toast when another thread finishes, fails, or needs input or approval while this app has focus.".into(),
                status: None,
                layers: false,
                reset: false,
                control: switch("inAppNotificationsEnabled"),
            },
            Row {
                id: "time-format".into(),
                title: "Time format".into(),
                description: "System default follows your browser or OS clock preference.".into(),
                status: None,
                layers: false,
                reset: !is_default("timestampFormat"),
                control: client_select("timestampFormat", &TIMESTAMP_FORMATS, 160.0),
            },
            Row {
                id: "response-streaming".into(),
                title: "Response streaming".into(),
                description: RESPONSE_STREAMING
                    .iter()
                    .find(|m| m.0 == streaming)
                    .map_or("", |m| m.2)
                    .into(),
                status: None,
                layers: true,
                reset: !server_default("responseStreamingMode"),
                control: Control::Select {
                    value: streaming,
                    options: RESPONSE_STREAMING
                        .iter()
                        .map(|m| (m.0.to_owned(), m.1.to_owned()))
                        .collect(),
                    width: 224.0,
                    icon: None,
                },
            },
            Row {
                id: "hide-whitespace-changes".into(),
                title: "Hide whitespace changes".into(),
                description: "Set whether the diff panel ignores whitespace-only edits by default."
                    .into(),
                status: None,
                layers: false,
                reset: !is_default("diffIgnoreWhitespace"),
                control: switch("diffIgnoreWhitespace"),
            },
            Row {
                id: "default-diff-file-state".into(),
                title: "Default diff file state".into(),
                description: "Start with files expanded or collapsed when opening diffs or a pull request's Code tab.".into(),
                status: None,
                layers: false,
                reset: !is_default("diffFilesCollapsed"),
                control: Control::Select {
                    value: if self.client_setting("diffFilesCollapsed") == true {
                        "collapsed".into()
                    } else {
                        "expanded".into()
                    },
                    options: options(&DIFF_FILE_STATES),
                    width: 160.0,
                    icon: None,
                },
            },
            Row {
                id: "diff-layout".into(),
                title: "Diff layout".into(),
                description: "Show diffs stacked or side by side. The toggle in the diff toolbar changes this too.".into(),
                status: None,
                layers: false,
                reset: !is_default("diffLayout"),
                control: client_select("diffLayout", &DIFF_LAYOUTS, 160.0),
            },
            Row {
                id: "proactive-panels".into(),
                title: "Proactive panels".into(),
                description: "Open linked pull requests first. Otherwise, open the working tree diff for changes to at least 3 files or 50 lines.".into(),
                status: None,
                layers: false,
                reset: !is_default("proactivePanelsEnabled"),
                control: switch("proactivePanelsEnabled"),
            },
            Row {
                id: "skills-in-slash-menu".into(),
                title: "Show skills in slash menu".into(),
                description: "Also include skills in the / command menu. Skills always appear when you type $.".into(),
                status: None,
                layers: false,
                reset: !is_default("showSkillsInSlashMenu"),
                control: switch("showSkillsInSlashMenu"),
            },
            Row {
                id: "composer-rich-text".into(),
                title: "Rich text composer".into(),
                description: "Show formatted Markdown as you type.".into(),
                status: None,
                layers: false,
                reset: !is_default("composerRichTextEnabled"),
                control: switch("composerRichTextEnabled"),
            },
            Row {
                id: "composer-collapse".into(),
                title: "Collapse composer on scroll".into(),
                description: "Rest the composer of an existing thread into a single line when you scroll the conversation. Focus the composer or start typing to expand it again.".into(),
                status: None,
                layers: false,
                reset: !is_default("composerCollapseOnScroll"),
                control: switch("composerCollapseOnScroll"),
            },
            Row {
                id: "send-shortcut".into(),
                title: "Send shortcut".into(),
                description: "Choose when Enter sends a prompt or inserts a new line".into(),
                status: None,
                layers: false,
                reset: !is_default("sendShortcut"),
                control: client_select("sendShortcut", &SEND_SHORTCUTS, AUTO_WIDTH),
            },
            Row {
                id: "follow-up-behavior".into(),
                title: "Follow-up behavior".into(),
                description: format!(
                    "Queue follow-ups while the agent runs or steer the current run. {follow_up_tail}"
                ),
                status: None,
                layers: false,
                reset: !is_default("followUpBehavior"),
                control: client_select("followUpBehavior", &FOLLOW_UPS, AUTO_WIDTH),
            },
            Row {
                id: "open-threads-at-last-user-message".into(),
                title: "Open threads at your last message".into(),
                description: "Show your last message at the top with the reply below it, instead of jumping to the end.".into(),
                status: None,
                layers: false,
                reset: !is_default("openThreadsAtLastUserMessage"),
                control: switch("openThreadsAtLastUserMessage"),
            },
            Row {
                id: "tool-call-visibility".into(),
                title: "Tool calls in chat".into(),
                description: "Hide the commands, edits, and searches agents run. Hide successful keeps failures. Zen shows only final answers. Approvals, questions, and errors always show.".into(),
                status: None,
                layers: false,
                reset: !is_default("toolCallVisibility"),
                control: client_select("toolCallVisibility", &TOOL_CALLS, 160.0),
            },
            Row {
                id: "continue-threads-after-server-update".into(),
                title: "Continue threads after restarts".into(),
                description: "Automatically resume interrupted threads after an update, crash, or machine restart on the selected environments.".into(),
                status: None,
                layers: true,
                reset: !server_default("continueThreadsAfterServerUpdate"),
                control: Control::Switch(
                    self.server_setting("continueThreadsAfterServerUpdate") == true,
                ),
            },
            Row {
                id: "background-activity".into(),
                title: "Background activity".into(),
                description: BACKGROUND_PROFILES
                    .iter()
                    .find(|p| p.0 == profile)
                    .map_or("Uses custom intervals.", |p| p.2)
                    .into(),
                status: None,
                layers: true,
                reset: profile != "balanced",
                control: Control::Select {
                    value: profile,
                    options: BACKGROUND_PROFILES
                        .iter()
                        .map(|p| (p.0.to_owned(), p.1.to_owned()))
                        .collect(),
                    width: 160.0,
                    icon: None,
                },
            },
            Row {
                id: "plan-mode".into(),
                title: "Plan mode".into(),
                description: "Restore Build/Plan, /plan, /default, and Shift+Tab. Off uses build mode.".into(),
                status: None,
                layers: false,
                reset: false,
                control: switch("planModeEnabled"),
            },
            Row {
                id: "context-window-indicator".into(),
                title: "Context window indicator".into(),
                description: "Shows context window usage as a circular indicator in the composer.".into(),
                status: None,
                layers: false,
                reset: false,
                control: switch("contextWindowMeterEnabled"),
            },
        ];
        behavior.extend(self.server_rows(Place::Behavior));
        behavior.extend(self.workflow_rows());

        let mut projects = vec![
            Row {
                id: "start-from-origin".into(),
                title: "Start from origin".into(),
                description: "Creates the worktree from the latest matching branch on origin instead of your local branch.".into(),
                status: None,
                layers: true,
                reset: !server_default("newWorktreesStartFromOrigin"),
                control: Control::Switch(self.server_setting("newWorktreesStartFromOrigin") == true),
            },
            Row {
                id: "add-project-starts-in".into(),
                title: "Add project starts in".into(),
                description: "Leave empty to use \"~/\" when the Add Project browser opens.".into(),
                status: None,
                layers: true,
                reset: !server_default("addProjectBaseDirectory"),
                control: Control::Text(
                    self.server_setting("addProjectBaseDirectory")
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                ),
            },
        ];
        projects.extend(self.server_rows(Place::Projects));

        let confirmations = vec![
            Row {
                id: "unpin-confirmation".into(),
                title: "Unpin confirmation".into(),
                description: "Ask before unpinning a thread from the pinned section.".into(),
                status: None,
                layers: false,
                reset: !is_default("confirmThreadUnpin"),
                control: switch("confirmThreadUnpin"),
            },
            Row {
                id: "archive-confirmation".into(),
                title: "Archive confirmation".into(),
                description: "Require a second click on the inline archive action before a thread is archived.".into(),
                status: None,
                layers: false,
                reset: !is_default("confirmThreadArchive"),
                control: switch("confirmThreadArchive"),
            },
            Row {
                id: "delete-confirmation".into(),
                title: "Delete confirmation".into(),
                description: "Ask before deleting a thread and its chat history.".into(),
                status: None,
                layers: false,
                reset: !is_default("confirmThreadDelete"),
                control: switch("confirmThreadDelete"),
            },
            Row {
                id: "quit-confirmation".into(),
                title: "Quit shortcut".into(),
                description: "Hold mode also quits on two quick presses.".into(),
                status: None,
                layers: false,
                reset: !is_default("confirmQuit"),
                control: client_select("confirmQuit", &QUIT_MODES, 160.0),
            },
        ];

        let text_generation = {
            let selection = serde_json::from_value::<crate::model::ModelSelection>(scoped(
                "textGenerationModelSelection",
            ))
            .ok()
            .filter(|s| !s.model.is_empty())
            .unwrap_or_else(|| self.composer_model_selection(true));
            let (label, icon) = self.writer_label(&selection);
            let model = Row {
                id: "text-generation-model".into(),
                title: "Text generation model".into(),
                description: "For thread titles and other generated text. Source control has its own setting. Text generators from Providers also appear here.".into(),
                status: self.writer_status(&selection, "a coding agent writes these instead"),
                layers: true,
                reset: false,
                control: Control::Model {
                    label,
                    icon,
                    traits: self.writer_traits(&selection),
                    switch: None,
                },
            };
            let mut rows = vec![model];
            rows.extend(self.server_rows(Place::TextGeneration));
            rows
        };

        vec![
            new_threads,
            Section {
                title: "Organization".into(),
                project: None,
                unavailable: None,
                rows: organization,
            },
            Section {
                title: "Behavior".into(),
                project: None,
                unavailable: None,
                rows: behavior,
            },
            Section {
                title: "Projects & threads".into(),
                project: None,
                unavailable: None,
                rows: projects,
            },
            Section {
                title: "Confirmations".into(),
                project: None,
                unavailable: None,
                rows: confirmations,
            },
            Section {
                title: "Text generation".into(),
                project: None,
                unavailable: None,
                rows: text_generation,
            },
            Section {
                title: "About".into(),
                project: None,
                unavailable: None,
                rows: vec![Row {
                    id: "about-version".into(),
                    title: "Version".into(),
                    description: "Current version of the application.".into(),
                    status: None,
                    layers: false,
                    reset: false,
                    control: Control::None,
                }],
            },
            Section {
                title: "Diagnostics".into(),
                project: None,
                unavailable: None,
                rows: vec![
                    Row {
                        id: "diagnostics".into(),
                        title: "Diagnostics".into(),
                        description:
                            "Inspect processes, resource use, and logs on this environment.".into(),
                        status: None,
                        layers: false,
                        reset: false,
                        control: Control::Button("View diagnostics"),
                    },
                    Row {
                        id: "open-source-licenses".into(),
                        title: "Open source licenses".into(),
                        description:
                            "Notices for dependencies, assets, and optional tools used by Pluto."
                                .into(),
                        status: None,
                        layers: false,
                        reset: false,
                        control: Control::Button("View licenses"),
                    },
                ],
            },
        ]
    }

    pub(crate) fn apply_general(&mut self, id: &str, action: RowAction) {
        use RowAction::*;
        if self.apply_server_row(id, &action) || self.apply_workflow_row(id, &action) {
            return;
        }
        let client =
            |app: &mut App, key: &str, value: Value| app.update_setting(Store::Client, key, value);
        let server =
            |app: &mut App, key: &str, value: Value| app.update_setting(Store::Server, key, value);
        let client_key = match id {
            "in-app-notifications" => Some("inAppNotificationsEnabled"),
            "hide-whitespace-changes" => Some("diffIgnoreWhitespace"),
            "proactive-panels" => Some("proactivePanelsEnabled"),
            "skills-in-slash-menu" => Some("showSkillsInSlashMenu"),
            "composer-rich-text" => Some("composerRichTextEnabled"),
            "composer-collapse" => Some("composerCollapseOnScroll"),
            "open-threads-at-last-user-message" => Some("openThreadsAtLastUserMessage"),
            "unpin-confirmation" => Some("confirmThreadUnpin"),
            "archive-confirmation" => Some("confirmThreadArchive"),
            "delete-confirmation" => Some("confirmThreadDelete"),
            "plan-mode" => Some("planModeEnabled"),
            "context-window-indicator" => Some("contextWindowMeterEnabled"),
            "thread-notifications" => Some("notificationMode"),
            "time-format" => Some("timestampFormat"),
            "quit-confirmation" => Some("confirmQuit"),
            "diff-layout" => Some("diffLayout"),
            "send-shortcut" => Some("sendShortcut"),
            "follow-up-behavior" => Some("followUpBehavior"),
            "tool-call-visibility" => Some("toolCallVisibility"),
            "chat-width" => Some("chatWidth"),
            "diff-color-scheme" => Some("diffColorScheme"),
            "math-rendering" => Some("mathRenderingEnabled"),
            "chat-math-rendering" => Some("chatMathRenderingEnabled"),
            "thread-group-tint" => Some("sidebarThreadGroupTint"),
            "thread-details-items" => Some(DETAILS),
            "sidebar-row-layout" => Some(ROW_LAYOUT),
            _ => None,
        };
        let server_key = match id {
            "auto-settle-merged-threads" => Some("sidebarAutoSettleOnMerge"),
            "response-streaming" => Some("responseStreamingMode"),
            "continue-threads-after-server-update" => Some("continueThreadsAfterServerUpdate"),
            "start-from-origin" => Some("newWorktreesStartFromOrigin"),
            "add-project-starts-in" => Some("addProjectBaseDirectory"),
            "days-before-auto-settle" => Some("sidebarAutoSettleAfterDays"),
            "thread-groups" => Some("threadGroupsEnabled"),
            "hide-tagged-threads" => Some("hideTaggedThreads"),
            fallback_model::ROW => Some(fallback_model::KEY),
            _ => None,
        };
        match (id, action) {
            (crate::ui::snooze_settings::ROW, Reset) => self.reset_snooze_options(),
            ("auto-settle-inactive-threads", Toggle(on)) => server(
                self,
                "sidebarAutoSettleAfterDays",
                if on { json!(3) } else { Value::Null },
            ),
            ("auto-settle-inactive-threads", Reset) => {
                server(self, "sidebarAutoSettleAfterDays", json!(3))
            }
            ("default-diff-file-state", Select(value)) => {
                client(self, "diffFilesCollapsed", json!(value == "collapsed"))
            }
            ("default-diff-file-state", Reset) => client(self, "diffFilesCollapsed", json!(true)),
            ("default-permissions", Select(value)) => {
                server(self, "defaultRuntimeMode", json!(value))
            }
            ("default-workspace", Select(value)) => {
                server(self, "defaultThreadEnvMode", json!(value))
            }
            ("worktree-submodules", Select(value)) => {
                server(self, "worktreeSubmodules", json!(value))
            }
            ("worktree-submodules", Reset) => server(self, "worktreeSubmodules", Value::Null),
            ("background-activity", Select(value)) => {
                let mut activity = self.state.config["settings"]["backgroundActivity"].clone();
                if !activity.is_object() {
                    activity = json!({});
                }
                activity["profile"] = json!(value);
                server(self, "backgroundActivity", activity);
            }
            ("thread-details-items", Select(item)) => self.toggle_shown(DETAILS, &item),
            ("sidebar-row-layout", Select(item)) => self.toggle_shown(ROW_LAYOUT, &item),
            ("diagnostics", Click) => self.open_settings_page(DIAGNOSTICS_PAGE),
            ("background-activity", Reset) => {
                let mut activity = self.state.config["settings"]["backgroundActivity"].clone();
                if activity.is_object() {
                    activity["profile"] = json!("balanced");
                    server(self, "backgroundActivity", activity);
                }
            }
            (_, Click) | ("default-model", _) | ("text-generation-model", _) => self.notify(
                crate::ui::toasts::Kind::Info,
                "This settings control is not implemented yet",
            ),
            (_, action) => {
                if let Some(key) = client_key {
                    let value = match action {
                        Toggle(on) => json!(on),
                        Select(value) | Text(value) => json!(value),
                        Number(n) => json!(n),
                        Reset => client_default(key).clone(),
                        Click | Menu(_) => return,
                    };
                    client(self, key, value);
                } else if let Some(key) = server_key {
                    let value = match action {
                        Toggle(on) => json!(on),
                        Select(value) | Text(value) => json!(value),
                        Number(n) => json!(n.max(1)),
                        Reset => default_server_setting(key),
                        Click | Menu(_) => return,
                    };
                    server(self, key, value);
                }
            }
        }
    }

    /// `SourceControlSettingsPanel`'s settings: the Repositories defaults
    /// (`ProjectDefaultsSettings category="source-control"`) and Text
    /// generation (`SourceControlWritingSettingsSection`); the discovery
    /// sections are drawn between them.
    fn source_control_sections(&self) -> Vec<Section> {
        let row = |id: &str, title: &str, description: &str, reset: bool, control: Control| Row {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            status: None,
            layers: true,
            reset,
            control,
        };
        let auto_pull = self.server_setting("defaultAutoPull") == true;
        let merge = self.server_setting("pullRequestMergeMethod");
        let style = self.server_setting("sourceControlWritingStyle");
        let mode = style["mode"]
            .as_str()
            .unwrap_or("repo_conventions")
            .to_owned();
        let mode_description = match mode.as_str() {
            "conventional_commits" => {
                "Use Conventional Commit prefixes and keep change request text concise."
            }
            "custom" => {
                "Use your instructions for change descriptions and change requests in every project."
            }
            _ => "In each project, matches recent change descriptions and change request titles.",
        };
        let style_dirty = mode != "repo_conventions"
            || style["customInstructions"].as_str().unwrap_or_default() != "";
        let templates = style["followChangeRequestTemplates"] != false;
        let writer = self.server_setting("sourceControlWriterModelSelection");
        let selection = serde_json::from_value::<crate::model::ModelSelection>(writer.clone())
            .ok()
            .filter(|s| !s.model.is_empty())
            .unwrap_or_else(|| self.composer_model_selection(true));
        let (writer_label, writer_icon) = self.writer_label(&selection);
        let writer_status = (!writer.is_null())
            .then(|| self.writer_status(&selection, "the text generation model is used instead"));
        let mut sections = vec![
            Section {
                title: "Repositories".into(),
                project: None,
                unavailable: None,
                rows: vec![
                    row(
                        "automatic-pull",
                        "Automatically pull",
                        "Keeps the default branch current when the checkout has no local changes or commits. Projects can override it.",
                        auto_pull,
                        Control::Switch(auto_pull),
                    ),
                    row(
                        "pull-request-merge-method",
                        "Default merge method",
                        if self.is_project_scope() {
                            "Pull requests in this project start with this method."
                        } else {
                            "Pull requests start with this method. Last selected reuses whatever you chose most recently on this device."
                        },
                        !merge.is_null(),
                        Control::Select {
                            value: merge.as_str().unwrap_or("last").to_owned(),
                            options: options(&[
                                ("last", "Last selected"),
                                ("merge", "Merge"),
                                ("squash", "Squash and merge"),
                                ("rebase", "Rebase and merge"),
                            ]),
                            width: 160.0,
                            icon: None,
                        },
                    ),
                ],
            },
            Section {
                title: "Text generation".into(),
                project: None,
                unavailable: None,
                rows: vec![
                    row(
                        "source-control-writing-style",
                        "Source control writing style",
                        mode_description,
                        style_dirty,
                        Control::Select {
                            value: mode,
                            options: options(&[
                                ("repo_conventions", "Repository conventions"),
                                ("conventional_commits", "Conventional Commits"),
                                ("custom", "Custom instructions"),
                            ]),
                            width: 224.0,
                            icon: None,
                        },
                    ),
                    row(
                        "follow-change-request-templates",
                        "Follow change request templates",
                        "Use the repository's template for change request descriptions when available.",
                        !templates,
                        Control::Switch(templates),
                    ),
                    Row {
                        status: writer_status.flatten(),
                        ..row(
                            "source-control-writer-model",
                            "Source control writer model",
                            "Model for source control text and branch or bookmark names. Off uses the environment's text generation model.",
                            false,
                            Control::Model {
                                label: writer_label,
                                icon: writer_icon,
                                traits: None,
                                switch: Some(!writer.is_null()),
                            },
                        )
                    },
                ],
            },
        ];
        sections[0]
            .rows
            .extend(self.server_rows(Place::Repositories));
        sections
    }

    fn apply_source_control(&mut self, id: &str, action: RowAction) {
        use RowAction::*;
        if self.apply_server_row(id, &action) {
            return;
        }
        let server =
            |app: &mut App, key: &str, value: Value| app.update_setting(Store::Server, key, value);
        let mut style = self.server_setting("sourceControlWritingStyle");
        if !style.is_object() {
            style = json!({"mode": "repo_conventions", "customInstructions": "", "followChangeRequestTemplates": true});
        }
        match (id, action) {
            ("automatic-pull", Toggle(on)) => server(self, "defaultAutoPull", json!(on)),
            ("automatic-pull", Reset) => server(self, "defaultAutoPull", json!(false)),
            ("pull-request-merge-method", Select(value)) => server(
                self,
                "pullRequestMergeMethod",
                if value == "last" {
                    Value::Null
                } else {
                    json!(value)
                },
            ),
            ("pull-request-merge-method", Reset) => {
                server(self, "pullRequestMergeMethod", Value::Null)
            }
            ("source-control-writing-style", Select(mode)) => {
                style["mode"] = json!(mode);
                server(self, "sourceControlWritingStyle", style);
            }
            ("source-control-writing-style", Reset) => {
                style["mode"] = json!("repo_conventions");
                style["customInstructions"] = json!("");
                server(self, "sourceControlWritingStyle", style);
            }
            ("follow-change-request-templates", Toggle(on)) => {
                style["followChangeRequestTemplates"] = json!(on);
                server(self, "sourceControlWritingStyle", style);
            }
            ("follow-change-request-templates", Reset) => {
                style["followChangeRequestTemplates"] = json!(true);
                server(self, "sourceControlWritingStyle", style);
            }
            ("source-control-writer-model", Toggle(false)) => {
                server(self, "sourceControlWriterModelSelection", Value::Null)
            }
            ("source-control-writer-model", Toggle(true)) => {
                // A dedicated writer starts from the text generation model.
                let selection = self.server_setting("textGenerationModelSelection");
                if selection.is_object() {
                    server(self, "sourceControlWriterModelSelection", selection);
                }
            }
            _ => {}
        }
    }

    /// The children under a row's header (see `row_children_height`).
    fn row_children(&mut self, ui: &mut Ui, rect: Rect, row: &Row, extra: f32) {
        let top = rect.bottom() - extra;
        let left = rect.left() + ROW_PAD_X;
        if row.id == crate::ui::snooze_settings::ROW {
            let right = rect.right() - ROW_PAD_X;
            let area = Rect::from_min_max(
                Pos2::new(left, top - ROW_PAD_Y),
                Pos2::new(right, rect.bottom()),
            );
            self.snooze_options(ui, area);
        }
    }

    /// `IntegrationsSettingsPanel` outside the desktop app: agent browser
    /// access and the device-local browser defaults (unavailable).
    fn integrations_sections(&self) -> Vec<Section> {
        let row = |id: &str, title: &str, description: &str, layers: bool, control: Control| Row {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            status: None,
            layers,
            reset: false,
            control,
        };
        let select = |value: &str, label: &str, width: f32| Control::Select {
            value: value.into(),
            options: options(&[(value, label)]),
            width,
            icon: None,
        };
        let browser_access = self.server_setting("enableAgentBrowserAccess") != false;
        let mut access_row = row(
            "agent-browser-access",
            "Agent browser access",
            if self.is_project_scope() {
                "Allow agents in this project to use the shared browser. Applies when the agent session next starts."
            } else {
                "Allow agents to use the shared browser. Projects can override it."
            },
            true,
            Control::Switch(browser_access),
        );
        access_row.reset = !browser_access;
        let mut rows = vec![access_row];
        if self.server_browser_enabled() {
            rows.push(row(
                profile::ROW,
                profile::ROW_TITLE,
                profile::ROW_DESCRIPTION,
                false,
                self.browser_profile_control(),
            ));
        }
        vec![
            Section {
                title: "Browser".into(),
                project: None,
                unavailable: None,
                rows,
            },
            Section {
                title: "Browser".into(),
                project: None,
                unavailable: Some("Only available in the desktop app."),
                rows: vec![
                    row(
                        "browser-default-viewport",
                        "Default browser viewport",
                        "Tab size for you and agents. Fill fits the panel; other sizes show the device toolbar.",
                        false,
                        select("fill", "Fill panel", 176.0),
                    ),
                    row(
                        "browser-default-zoom",
                        "Default browser zoom",
                        "Page zoom applied to new browser tabs.",
                        false,
                        select("100", "100%", 160.0),
                    ),
                    row(
                        "browser-default-appearance",
                        "Default browser appearance",
                        "The color scheme pages are told to prefer. System follows your OS setting.",
                        false,
                        select("system", "System", 160.0),
                    ),
                    row(
                        "browser-recording-frame-rate",
                        "Browser recording frame rate",
                        "Maximum recording rate. 30 fps saves CPU and storage; 60 fps is smoother.",
                        false,
                        select("30", "30 fps", 160.0),
                    ),
                    row(
                        "browser-recording-key-presses",
                        "Show key presses in recordings",
                        "Show pressed keys and shortcuts in new recordings. Password fields are excluded.",
                        false,
                        Control::Switch(false),
                    ),
                    row(
                        "browser-recording-mouse-presses",
                        "Show mouse presses in recordings",
                        "Highlight mouse presses and held buttons in new recordings.",
                        false,
                        Control::Switch(false),
                    ),
                    row(
                        "browser-link-target",
                        "Open links in",
                        "Where links in the chat and terminal open. Hold \u{2318} or Ctrl while clicking a link to open it in your default browser either way.",
                        false,
                        select("system", "Your default browser", 160.0),
                    ),
                    row(
                        "browser-auto-show-floating-preview",
                        "Auto-show floating preview",
                        "Show the floating preview when an agent opens a browser unless the agent says otherwise.",
                        false,
                        Control::Switch(true),
                    ),
                ],
            },
        ]
    }

    fn apply_integrations(&mut self, id: &str, action: RowAction) {
        match (id, action) {
            ("agent-browser-access", RowAction::Toggle(on)) => {
                self.update_setting(Store::Server, "enableAgentBrowserAccess", json!(on))
            }
            ("agent-browser-access", RowAction::Reset) => {
                self.update_setting(Store::Server, "enableAgentBrowserAccess", json!(true))
            }
            (profile::ROW, action) => self.browser_profile_action(action),
            _ => {}
        }
    }

    /// `ConnectionsSettings`' Environments section with no saved remote
    /// environment: the Add environment action and the empty state. Returns
    /// the bottom of the section.
    fn remote_environments(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        widgets::text_in(
            ui,
            Rect::from_min_size(Pos2::new(left + 16.0, top), Vec2::new(width, 28.0)),
            "Environments",
            font(14.0, Weight::Regular),
            theme::alpha(theme::foreground(), 0.7),
        );
        // Ghost muted `xs` button with a plus.
        let label_font = font(12.0, Weight::Medium);
        let button_width =
            (widgets::text_width(ui, "Add environment", label_font.clone()) + 28.0).round();
        let button = Rect::from_min_size(
            Pos2::new(left + width - 16.0 - button_width, top + 2.0),
            Vec2::new(button_width, 24.0),
        );
        let response = ui.interact(button, ui.id().with("add-environment"), Sense::click());
        widgets::name_button(&response, "Add environment");
        let color = if response.hovered() {
            ui.painter()
                .rect_filled(button, CornerRadius::same(8), theme::accent());
            theme::foreground()
        } else {
            theme::muted_foreground()
        };
        theme::paint_icon(
            ui,
            "plus",
            Rect::from_min_size(
                Pos2::new(button.left() + 6.0, button.top() + 6.0),
                Vec2::splat(12.0),
            ),
            12.0,
            color,
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(button.left() + 20.0, button.top()), button.max),
            "Add environment",
            label_font,
            color,
        );
        if response.clicked() {
            self.notify(
                crate::ui::toasts::Kind::Info,
                "Adding environments is not implemented yet",
            );
        }

        // The words of the empty state, on as many lines as they need.
        let words = [
            (
                "No saved remote environments",
                font(20.0, Weight::SemiBold),
                theme::foreground(),
            ),
            (
                "Click \u{201c}Add environment\u{201d} to pair another environment.",
                font(14.0, Weight::Regular),
                theme::muted_foreground(),
            ),
        ]
        .map(|(text, font, color)| {
            let line = widgets::line_height_for(font.size);
            let room = width - 2.0 * ROW_PAD_X;
            let words = widgets::galley(ui, text, font.clone(), color, line, room);
            (words, font, color, line)
        });
        let height: f32 = words.iter().map(|(words, ..)| words.size().y).sum();
        let card = Rect::from_min_size(
            Pos2::new(left, top + 38.0),
            Vec2::new(width, 133.0 + height + 4.0 + 49.0),
        );
        self.settings_target_row(ui, "remote-environments", card);
        ui.painter().rect(
            card,
            CornerRadius::same(14),
            card_fill(),
            Stroke::new(1.0, card_border()),
            StrokeKind::Inside,
        );
        // `EmptyMedia variant="icon"`: two tilted tiles behind the icon tile.
        let media = Rect::from_min_size(
            Pos2::new(card.center().x - 18.0, card.top() + 49.0),
            Vec2::splat(36.0),
        );
        for side in [-1.0f32, 1.0] {
            let origin = Pos2::new(
                if side < 0.0 {
                    media.left()
                } else {
                    media.right()
                },
                media.bottom() - 1.0,
            );
            let (sin, cos) = (side * 10f32).to_radians().sin_cos();
            let points: Vec<Pos2> = rounded_rect_points(media.translate(Vec2::new(0.0, -1.0)), 8.0)
                .into_iter()
                .map(|p| {
                    let d = (p - origin) * 0.84;
                    origin
                        + Vec2::new(side * 2.0, 0.0)
                        + Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
                })
                .collect();
            ui.painter().add(egui::Shape::convex_polygon(
                points,
                theme::card(),
                Stroke::new(1.0, theme::border()),
            ));
        }
        ui.painter().rect(
            media,
            CornerRadius::same(8),
            theme::card(),
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        theme::paint_icon(
            ui,
            "chevrons-left-right-ellipsis",
            media,
            18.0,
            theme::foreground(),
        );
        let mut y = card.top() + 133.0;
        for (words, font, color, line) in words {
            // Each line starts on a whole pixel, which a centered galley does not give.
            for row in &words.rows {
                let text = row.text();
                let width = widgets::text_width(ui, text.trim_end(), font.clone());
                let at = Pos2::new(card.center().x - width / 2.0, y);
                widgets::text(ui, at, text.trim_end(), font.clone(), color, line);
                y += line;
            }
            y += 4.0;
        }
        card.bottom()
    }

    /// Whether the answers, plans and Markdown previews of the open thread typeset their
    /// mathematics: a chat's unless "Render math in chats" is off, any other's once "Render math"
    /// is on.
    pub(super) fn renders_math(&self) -> bool {
        let draft = self.current_thread().is_none();
        if self.chat_context(draft) {
            self.client_setting("chatMathRenderingEnabled") != false
        } else {
            self.client_setting("mathRenderingEnabled") == true
        }
    }

    /// `AppearanceSettingsPanel`'s Interface section: diff colors, chat width, what the
    /// details card and the sidebar's cards show, and mathematics (the contrast, glass
    /// opacity and environment identification rows are not ported).
    fn appearance_sections(&self) -> Vec<Section> {
        let select = |key: &str, list: &[(&str, &str)]| Control::Select {
            value: self
                .client_setting(key)
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            options: list
                .iter()
                .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                .collect(),
            width: 160.0,
            icon: None,
        };
        let changed = |key: &str| self.client_setting(key) != *client_default(key);
        let shown = |key: &str, id: &str, title: &str, description: &str, heading| Row {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            status: None,
            layers: false,
            reset: changed(key),
            control: Control::Choices {
                heading,
                choices: self.shown_choices(key),
            },
        };
        vec![Section {
            title: "Interface".into(),
            project: None,
            unavailable: None,
            rows: vec![
                Row {
                    id: "diff-color-scheme".into(),
                    title: "Diff colors".into(),
                    description:
                        "Choose colors for additions and deletions, including change counts.".into(),
                    status: None,
                    layers: false,
                    reset: changed("diffColorScheme"),
                    control: select(
                        "diffColorScheme",
                        &[
                            ("red-green", "Red & green"),
                            ("blue-orange", "Blue & orange"),
                        ],
                    ),
                },
                Row {
                    id: "chat-width".into(),
                    title: "Chat width".into(),
                    description:
                        "Set how wide messages and the composer can grow on large screens.".into(),
                    status: None,
                    layers: false,
                    reset: changed("chatWidth"),
                    control: select(
                        "chatWidth",
                        &[
                            ("comfortable", "Comfortable"),
                            ("wide", "Wide"),
                            ("full", "Full"),
                        ],
                    ),
                },
                shown(
                    DETAILS,
                    "thread-details-items",
                    "Thread details",
                    "Choose what the thread details card shows.",
                    "Show in thread details",
                ),
                shown(
                    ROW_LAYOUT,
                    "sidebar-row-layout",
                    "Sidebar thread rows",
                    "Choose what sidebar thread cards show. With the time hidden, a thread's status stays.",
                    "Show in sidebar thread rows",
                ),
                Row {
                    id: "math-rendering".into(),
                    title: "Render math".into(),
                    description: r"Typeset LaTeX math, such as $x^2$ or \[x^2\], in the messages and Markdown previews of code threads. The composer keeps TeX source editable.".into(),
                    status: None,
                    layers: false,
                    reset: changed("mathRenderingEnabled"),
                    control: Control::Switch(self.client_setting("mathRenderingEnabled") == true),
                },
                Row {
                    id: "chat-math-rendering".into(),
                    title: "Render math in chats".into(),
                    description: "The same in chats and their projects, where it is on by default.".into(),
                    status: None,
                    layers: false,
                    reset: changed("chatMathRenderingEnabled"),
                    control: Control::Switch(self.client_setting("chatMathRenderingEnabled") != false),
                },
            ],
        }]
    }

    /// `SnapShotSettings` without the desktop bridge: the capture switch,
    /// unavailable outside the desktop app.
    fn snap_shot_sections(&self) -> Vec<Section> {
        vec![Section {
            title: "SnapShots".into(),
            project: None,
            unavailable: Some("Only available in the desktop app."),
            rows: vec![Row {
                id: "snap-shot-enabled".into(),
                title: "SnapShots".into(),
                description: "Capture a window and attach it to your current draft.".into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Switch(self.client_setting("snapShotEnabled") == true),
            }],
        }]
    }

    /// `StorageSettingsPanel` at environment scope: the rules by which the server deletes
    /// (`server_settings::deletions`), and its cleanups.
    fn storage_sections(&self) -> Vec<Section> {
        let mut worktrees = self.deletion_rows(&[
            "worktreeOnDelete",
            "worktreeAfterDays",
            "worktreeOnMerge",
            "worktreeUnchanged",
        ]);
        worktrees.extend(self.server_rows(Place::Worktrees));
        let mut artifacts = self.deletion_rows(&["browserArtifactsAfterDays", "logsAfterDays"]);
        artifacts.extend(self.server_rows(Place::History));
        let section = |title: &str, rows| Section {
            title: title.into(),
            project: None,
            unavailable: None,
            rows,
        };
        let mut sections = vec![
            section("Worktrees", worktrees),
            section("Artifacts and logs", artifacts),
        ];
        sections.extend(self.cleanup_sections());
        sections
    }

    /// Follows the last cleanup report while the server can run one.
    fn watch_storage_report(&mut self) {
        if self.storage_stream || !self.connected() || !self.storage_cleanup_supported() {
            return;
        }
        self.storage_stream = true;
        self.send(crate::protocol::Action::Stream {
            key: "storage-cleanup-report".into(),
            method: "server.getStorageCleanupReport",
            payload: json!({}),
        });
    }

    fn storage_cleanup_supported(&self) -> bool {
        self.state.config["environment"]["capabilities"]["storageCleanupRun"] == true
    }

    /// `CleanupSection`: "Delete now" with the last run's summary, then the
    /// last run's entries (`CleanupResults`).
    fn cleanup_sections(&self) -> Vec<Section> {
        if !self.storage_cleanup_supported() || self.is_project_scope() {
            return Vec::new();
        }
        let settings = &self.state.config["settings"];
        let cleanup = &settings["storageCleanup"];
        let worktree_rules = |rules: &Value| {
            !rules["worktreeAfterDays"].is_null()
                || !rules["worktreeSettledAfterDays"].is_null()
                || rules["worktreeOnMerge"] == true
                || rules["worktreeOnDelete"] == true
                || rules["worktreeUnchanged"] == true
        };
        let has_rules = !cleanup["browserArtifactsAfterDays"].is_null()
            || !cleanup["logsAfterDays"].is_null()
            || worktree_rules(cleanup)
            || settings["projectSettingsOverrides"]
                .as_object()
                .into_iter()
                .flatten()
                .any(|(_, o)| {
                    o["worktreeCleanup"]["mode"] == "custom"
                        && worktree_rules(&o["worktreeCleanup"]["rules"])
                });
        let report = self.storage_report.as_ref();
        let description = if !has_rules {
            "Turn on a cleanup rule to use this.".to_owned()
        } else if let Some(report) = report {
            let failed = report["counts"]["failed"].as_u64().unwrap_or(0);
            format!(
                "Last run {}. {} recovered.{}",
                widgets::relative_time(report["finishedAt"].as_str().unwrap_or_default(), self.now),
                format_bytes(report["bytesFreed"].as_f64().unwrap_or(0.0)),
                if failed > 0 {
                    format!(
                        " {failed} {} couldn't be removed.",
                        if failed == 1 { "item" } else { "items" }
                    )
                } else {
                    String::new()
                }
            )
        } else {
            "Cleanup hasn't run yet.".to_owned()
        };
        let row = |id: String, title: String, description: String, control: Control| Row {
            id,
            title,
            description,
            status: None,
            layers: false,
            reset: false,
            control,
        };
        let mut sections = vec![Section {
            title: "Cleanup".into(),
            project: None,
            unavailable: None,
            rows: vec![row(
                "storage-delete-now".into(),
                "Delete now".into(),
                description,
                Control::Button(if self.storage_running {
                    "Deleting…"
                } else {
                    "Delete now"
                }),
            )],
        }];
        if let Some(report) = report {
            let counts = &report["counts"];
            let failed = counts["failed"].as_u64().unwrap_or(0);
            let mut rows = vec![row(
                "storage-last-run".into(),
                "Last run".into(),
                format!(
                    "{} removed, {} kept{}",
                    counts["removed"].as_u64().unwrap_or(0),
                    counts["kept"].as_u64().unwrap_or(0),
                    if failed > 0 {
                        format!(", {failed} failed")
                    } else {
                        String::new()
                    }
                ),
                Control::None,
            )];
            for (index, entry) in report["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let path = entry["path"].as_str();
                let name = match entry["kind"].as_str() {
                    Some("worktree") => path
                        .and_then(|p| p.rsplit(['/', '\\']).find(|s| !s.is_empty()))
                        .unwrap_or("Worktrees")
                        .to_owned(),
                    Some("logs") => "Rotated logs".to_owned(),
                    _ => "Browser artifacts".to_owned(),
                };
                let title = entry["threadTitle"].as_str().filter(|t| *t != name);
                let reason = entry["reason"].as_str().unwrap_or_default();
                let description = match title {
                    Some(title) => format!("{title}. {reason}"),
                    None => reason.to_owned(),
                };
                let size = (entry["outcome"] == "removed").then(|| {
                    let files = entry["files"]
                        .as_u64()
                        .filter(|_| entry["kind"] != "worktree")
                        .map(|n| format!("{n} {}", if n == 1 { "file" } else { "files" }));
                    let bytes = entry["bytes"].as_f64().map(format_bytes);
                    [files, bytes]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ")
                });
                rows.push(row(
                    format!("storage-entry-{index}"),
                    name,
                    description,
                    size.map_or(Control::None, Control::Note),
                ));
            }
            let omitted = report["omittedCount"].as_u64().unwrap_or(0);
            if omitted > 0 {
                rows.push(row(
                    "storage-omitted".into(),
                    format!("{omitted} more results."),
                    String::new(),
                    Control::None,
                ));
            } else if rows.len() == 1 {
                rows.push(row(
                    "storage-nothing".into(),
                    "Nothing needed cleanup.".into(),
                    String::new(),
                    Control::None,
                ));
            }
            sections.push(Section {
                title: "Last run".into(),
                project: None,
                unavailable: None,
                rows,
            });
        }
        sections
    }

    /// Does `action` on a row of the Storage page.
    fn apply_storage(&mut self, key: &str, action: RowAction) {
        if self.apply_server_row(key, &action) {
            return;
        }
        if key == "storage-delete-now"
            && matches!(action, RowAction::Click)
            && !self.storage_running
        {
            self.storage_running = true;
            self.send_request(
                "storage-cleanup-run".into(),
                "server.runStorageCleanup",
                json!({}),
            );
        }
    }

    /// `RetentionControl`'s day field ending at `right`: decrement, the
    /// editable count, "days", increment.
    fn retention_field(
        &mut self,
        ui: &mut Ui,
        row: &Row,
        right: f32,
        center_y: f32,
        days: i64,
    ) -> Option<RowAction> {
        let (least, most) = self.day_bounds(&row.id);
        let key = self.edit_key(&row.id);
        let digits_font = font(14.0, Weight::Regular);
        let draft = self
            .settings_edits
            .get(&key)
            .cloned()
            .unwrap_or_else(|| days.to_string());
        let width = retention_width(ui, &draft);
        let group = Rect::from_min_size(
            Pos2::new(right - width, center_y - 14.0),
            Vec2::new(width, 28.0),
        );
        ui.painter().rect(
            group,
            CornerRadius::same(10),
            theme::control_surface(),
            Stroke::new(1.0, theme::input()),
            StrokeKind::Inside,
        );
        let mut action = None;
        for (index, icon) in ["minus", "plus"].into_iter().enumerate() {
            let button = if index == 0 {
                Rect::from_min_size(group.min + Vec2::new(1.0, 1.0), Vec2::new(34.0, 26.0))
            } else {
                Rect::from_min_size(
                    Pos2::new(group.right() - 35.0, group.top() + 1.0),
                    Vec2::new(34.0, 26.0),
                )
            };
            let response = ui.interact(
                button,
                ui.id().with(("retention", &row.id, index)),
                Sense::click(),
            );
            let verb = ["Decrease", "Increase"][index];
            widgets::name_button(&response, &format!("{verb} the days of {}", row.title));
            if response.hovered() {
                let radius = if index == 0 {
                    CornerRadius {
                        nw: 9,
                        sw: 9,
                        ne: 0,
                        se: 0,
                    }
                } else {
                    CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: 9,
                        se: 9,
                    }
                };
                ui.painter().rect_filled(button, radius, theme::accent());
            }
            theme::paint_icon(ui, icon, button, 16.0, theme::foreground());
            if response.clicked() {
                let next = if index == 0 { days - 1 } else { days + 1 };
                self.settings_edits.remove(&key);
                action = Some(RowAction::Number(next.clamp(least, most)));
            }
        }
        let digits_width = widgets::tabular_width(ui, &draft, digits_font.clone()).max(7.0);
        let digits = Rect::from_min_size(
            Pos2::new(group.left() + 35.0 + 9.0, center_y - 10.0),
            Vec2::new(digits_width, 20.0),
        );
        let mut buffer = draft.clone();
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(digits.expand2(Vec2::new(2.0, 0.0))));
        let response = child.add(
            egui::TextEdit::singleline(&mut buffer)
                .id_salt(("retention-field", &row.id))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(digits_font)
                .text_color(theme::foreground())
                .horizontal_align(egui::Align::Center)
                .desired_width(digits.width() + 4.0),
        );
        widgets::name_field(&response, &format!("{}, in days", row.title));
        if response.changed() {
            buffer.retain(|c| c.is_ascii_digit());
            self.settings_edits.insert(key.clone(), buffer.clone());
        }
        if response.lost_focus() {
            self.settings_edits.remove(&key);
            if let Ok(next) = buffer.trim().parse::<i64>()
                && next != days
            {
                action = Some(RowAction::Number(next.clamp(least, most)));
            }
        }
        widgets::text(
            ui,
            Pos2::new(digits.right() + 9.0, center_y - 8.0),
            "days",
            font(12.0, Weight::Regular),
            theme::foreground(),
            16.0,
        );
        action
    }

    /// The model picker of a settings model row, below its button; a choice
    /// saves the row's server setting.
    fn settings_model_picker(&mut self, ui: &mut Ui) {
        let Some((row, anchor)) = self.settings_picker.clone() else {
            return;
        };
        let model_menu = format!("settings-model:{row}");
        let traits_menu = format!("settings-traits:{row}");
        let open = self.open_menu.clone().unwrap_or_default();
        if open != model_menu && open != traits_menu {
            self.settings_picker = None;
            return;
        }
        let key = match row.as_str() {
            "text-generation-model" => "textGenerationModelSelection",
            "source-control-writer-model" => "sourceControlWriterModelSelection",
            fallback_model::ROW => fallback_model::KEY,
            _ => "defaultModelSelection",
        };
        // The models that write texts are those of the generators too.
        let writes = matches!(
            key,
            "textGenerationModelSelection" | "sourceControlWriterModelSelection"
        );
        // An agent for chats alone cannot stand in for that of any thread.
        let chats = key != fallback_model::KEY;
        let current =
            serde_json::from_value::<crate::model::ModelSelection>(self.server_setting(key))
                .ok()
                .filter(|s| !s.model.is_empty())
                .unwrap_or_else(|| self.composer_model_selection(true));
        if open == traits_menu {
            if let Some(next) = self.traits_menu_popup(ui, anchor, &traits_menu, &current, false) {
                let mut value = json!({"instanceId": next.instance_id, "model": next.model});
                if let Some(options) = next.options {
                    // Settings keep options as `[{id, value}]`.
                    value["options"] = match options {
                        Value::Object(map) => Value::Array(
                            map.into_iter()
                                .map(|(id, value)| json!({"id": id, "value": value}))
                                .collect(),
                        ),
                        other => other,
                    };
                }
                self.update_setting(Store::Server, key, value);
            }
            return;
        }
        let chosen = if writes {
            self.writer_picker_popup(ui, anchor, &model_menu, current, None)
        } else {
            self.model_picker_popup(ui, anchor, &model_menu, current, true, chats, None)
        };
        if let Some(chosen) = chosen {
            self.update_setting(
                Store::Server,
                key,
                json!({"instanceId": chosen.instance_id, "model": chosen.model}),
            );
            self.settings_picker = None;
        }
    }

    /// The settings screen: its sidebar and the selected page.
    pub(crate) fn settings_screen(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(page) = self.settings_page else {
            return;
        };
        // Popovers and the custom model field take Escape first (`preventDefault`).
        let overlay = self.open_menu.is_some()
            || self.archive_menu.is_some()
            || self.confirm.is_some()
            || self.accent_picker.is_some()
            || self.custom_model_editor.is_some()
            || self.add_instance.is_some()
            || self.action_editor.is_some()
            || self.icon_picker.is_some()
            || self.palette.open
            || (page == TOOLS_PAGE && self.tools.dialog_open())
            || self.access.dialog_open()
            || self.diagnostics.dialog_open()
            || self.memory.editing.is_some()
            || (page == PROVIDERS_PAGE && self.text_generators.dialog_open())
            || self.voice.page.takes_escape()
            // A sign-in's program has every key but Tab.
            || self.terminal_focused()
            || (self.custom_model_input.is_some() && ui.memory(|m| m.focused().is_some()));
        // As in T3, an Escape gives up a rule that is not saved yet before it closes the page.
        let escape = ui.input(|i| i.key_pressed(Key::Escape)) && !overlay;
        if escape && !self.give_up_deletions() {
            self.settings_page = None;
            return;
        }
        let sidebar =
            Rect::from_min_size(screen.min, Vec2::new(theme::SIDEBAR_WIDTH, screen.height()));
        let main = Rect::from_min_max(Pos2::new(sidebar.right(), screen.top()), screen.max);
        ui.painter().rect_filled(main, 0.0, theme::background());
        self.settings_page_view(ui, main, page);
        self.settings_model_picker(ui);
        self.settings_sidebar(ui, sidebar, page);
        self.archive_context_menu(ui);
        self.scheduled_context_menu(ui);
        if page == TOOLS_PAGE {
            self.tools_dialog(ui, screen);
        }
        self.access_dialog(ui, screen);
        self.diagnostics_dialog(ui, screen);
        self.voice_dialog(ui, screen);
        if page == PROVIDERS_PAGE {
            self.text_generator_layers(ui, screen);
        }
    }

    fn settings_sidebar(&mut self, ui: &mut Ui, rect: Rect, page: usize) {
        self.sidebar_chrome(ui, rect);
        let left = rect.left();
        self.settings_search_field(ui, left);
        let searching = self.settings_search_results(ui, left);

        // A project scope adds the Project page first (`isSettingsOverviewVisible`).
        let project_entry = self
            .is_project_scope()
            .then_some((PROJECT_PAGE, PAGES[PROJECT_PAGE]));
        let mut entries: Vec<(usize, (&str, &str))> = project_entry
            .into_iter()
            .chain(PAGES.iter().copied().enumerate().take(ARCHIVE_PAGE + 1))
            .collect();
        // Tools and Voice follow Providers, then Pluto's Personalization page.
        let providers = entries
            .iter()
            .position(|(index, _)| *index == PROVIDERS_PAGE)
            .map_or(entries.len(), |at| at + 1);
        entries.insert(providers, (MEMORY_PAGE, PAGES[MEMORY_PAGE]));
        entries.insert(providers, (VOICE_PAGE, PAGES[VOICE_PAGE]));
        if self.tools_available() {
            entries.insert(providers, (TOOLS_PAGE, PAGES[TOOLS_PAGE]));
        }
        // Scheduled Tasks follows Integrations.
        let integrations = entries
            .iter()
            .position(|(index, _)| *index == INTEGRATIONS_PAGE)
            .map_or(entries.len(), |at| at + 1);
        entries.insert(
            integrations,
            (SCHEDULED_TASKS_PAGE, PAGES[SCHEDULED_TASKS_PAGE]),
        );
        if !searching {
            self.settings_nav(ui, rect, page, &entries);
        }

        if self.sidebar_back(ui, rect, "settings-back") {
            self.settings_page = None;
        }
    }

    /// The names of the pages, which scroll where the window is lower than they are.
    fn settings_nav(
        &mut self,
        ui: &mut Ui,
        sidebar: Rect,
        page: usize,
        entries: &[(usize, (&str, &str))],
    ) {
        const STEP: f32 = 36.0;
        // Down to "Back".
        let list = Rect::from_min_max(
            Pos2::new(sidebar.left(), 100.0),
            Pos2::new(sidebar.right() - 1.0, sidebar.bottom() - 40.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let scroll = egui::ScrollArea::vertical()
            .id_salt("settings-nav")
            .auto_shrink([false, false]);
        scroll.show(&mut child, |ui| {
            follow_keyboard(ui, list, |ui| {
                let top = ui.max_rect().min;
                for (slot, (index, (label, icon))) in entries.iter().enumerate() {
                    let item = Rect::from_min_size(
                        top + Vec2::new(8.0, slot as f32 * STEP),
                        Vec2::new(239.0, 32.0),
                    );
                    if settings_nav_item(ui, item, *index, label, icon, *index == page) {
                        self.open_settings_page(*index);
                    }
                }
                let size = Vec2::new(247.0, entries.len() as f32 * STEP - 4.0);
                ui.allocate_rect(Rect::from_min_size(top, size), Sense::hover());
            });
        });
    }

    /// Shows a settings page, loading what it lists.
    pub(crate) fn open_settings_page(&mut self, index: usize) {
        crate::ui::typography::prefetch_families();
        self.settings_page = Some(index);
        if index == ARCHIVE_PAGE {
            self.request_archived();
        }
        if index == SOURCE_CONTROL_PAGE && !self.discovery.pending {
            self.request_discovery();
        }
        if index == MEMORY_PAGE {
            self.request_memory();
        }
        if index == TOOLS_PAGE {
            self.tools.open();
        }
    }

    fn settings_page_view(&mut self, ui: &mut Ui, main: Rect, page: usize) {
        let label = PAGES[page].0;
        // Header: "Settings / Page", and Restore device defaults on General.
        let mut x = main.left() + 20.0;
        for (text, weight, color) in [
            ("Settings", Weight::Medium, theme::muted_foreground()),
            ("/", Weight::Regular, theme::muted_foreground()),
            (label, Weight::Medium, theme::foreground()),
        ] {
            let width = widgets::text_width(ui, text, font(14.0, weight));
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x, 16.0), Pos2::new(x + width + 1.0, 36.0)),
                text,
                font(14.0, weight),
                color,
            );
            x += width + 12.0;
        }
        if page == 0 {
            let changed = self.client_settings.as_object().is_some_and(|o| {
                o.iter()
                    .any(|(k, v)| !KEPT_STATE.contains(&k.as_str()) && client_default(k) != v)
            });
            if self.restore_button(ui, x, main.right() - 20.0, changed) && changed {
                let mut defaults = default_client_settings();
                for key in KEPT_STATE {
                    if let Some(value) = self.client_settings.get(key) {
                        defaults[key] = value.clone();
                    }
                }
                self.client_settings = defaults;
                self.save_client_settings();
                self.diff_ignore_whitespace = true;
                self.diff_split = false;
                self.diff_wrap = true;
                self.files.wrap = true;
            }
        }

        let body = Rect::from_min_max(Pos2::new(main.left(), theme::TOPBAR_HEIGHT), main.max);
        if !PORTED_PAGES.contains(&page)
            && page != PROJECT_PAGE
            && page != MEMORY_PAGE
            && page != SCHEDULED_TASKS_PAGE
            && page != TOOLS_PAGE
            && page != DIAGNOSTICS_PAGE
            && page != VOICE_PAGE
        {
            let note = "This settings page is not ported to the native client yet.";
            let width = widgets::text_width(ui, note, font(14.0, Weight::Regular));
            widgets::text(
                ui,
                Pos2::new(body.center().x - width / 2.0, body.top() + 40.0),
                note,
                font(14.0, Weight::Regular),
                theme::muted_foreground(),
                20.0,
            );
            return;
        }
        let sections = match page {
            ARCHIVE_PAGE => self.archive_sections(),
            STORAGE_PAGE => {
                self.watch_storage_report();
                self.storage_sections()
            }
            SNAP_SHOT_PAGE => self.snap_shot_sections(),
            SOURCE_CONTROL_PAGE => self.source_control_sections(),
            INTEGRATIONS_PAGE => self.integrations_sections(),
            MEMORY_PAGE => self.memory_sections(),
            SCHEDULED_TASKS_PAGE => self.scheduled_tasks_sections(),
            // They draw their own.
            TOOLS_PAGE | CONNECTIONS_PAGE | DIAGNOSTICS_PAGE | VOICE_PAGE => Vec::new(),
            crate::ui::typography::APPEARANCE_PAGE => self.appearance_sections(),
            _ => self.general_sections(),
        };
        let mut actions: Vec<(String, RowAction)> = Vec::new();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        let sideways = scrolls_sideways(body.width());
        egui::ScrollArea::new([sideways, true])
            .id_salt(("settings-page", page))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                follow_keyboard(ui, body, |ui| {
                    let width = page_width(page, body.width());
                    let margin = ((body.width() - width) / 2.0).max(GUTTER);
                    let min = ui.max_rect().min + Vec2::new(margin, 0.0);
                    let bottom = self.page_content(ui, page, min, width, &sections, &mut actions);
                    // The last card (or header) ends the content; `pb-12` follows.
                    let end = Pos2::new(min.x + width + GUTTER, bottom + 48.0);
                    ui.allocate_rect(Rect::from_min_max(min, end), Sense::hover());
                });
            });
        for (id, action) in actions {
            match page {
                ARCHIVE_PAGE => self.apply_archive(&id, action),
                STORAGE_PAGE => self.apply_storage(&id, action),
                SOURCE_CONTROL_PAGE => self.apply_source_control(&id, action),
                INTEGRATIONS_PAGE => self.apply_integrations(&id, action),
                MEMORY_PAGE => self.apply_memory(&id, action),
                SCHEDULED_TASKS_PAGE => self.apply_scheduled(&id, action),
                _ => self.apply_general(&id, action),
            }
        }
    }

    /// The button "Restore device defaults" that ends at `right`, its icon alone where the page's
    /// name, which ends at `left`, does not leave room for its words. Returns whether it was
    /// clicked.
    fn restore_button(&self, ui: &mut Ui, left: f32, right: f32, changed: bool) -> bool {
        let label = "Restore device defaults";
        let medium = font(12.0, Weight::Medium);
        let width = (widgets::text_width(ui, label, medium.clone()) + 30.0).ceil();
        let whole = right - width >= left;
        let size = Vec2::new(if whole { width } else { 26.0 }, 24.0);
        let button = Rect::from_min_size(Pos2::new(right - size.x, 14.0), size);
        let response = ui.interact(button, ui.id().with("restore-defaults"), Sense::click());
        widgets::name_button(&response, label);
        if response.hovered() && changed {
            ui.painter()
                .rect_filled(button, CornerRadius::same(8), theme::accent());
        }
        let alpha = if changed { 1.0 } else { 0.64 };
        let icon = button.min + Vec2::new(6.0, 0.0);
        theme::paint_icon(
            ui,
            "rotate-ccw",
            Rect::from_min_size(icon, Vec2::new(14.0, 24.0)),
            14.0,
            theme::alpha(theme::muted_foreground(), alpha),
        );
        let clicked = response.clicked();
        if whole {
            let words = button.with_min_x(button.left() + 22.0);
            let color = theme::alpha(theme::foreground(), alpha);
            widgets::text_in(ui, words, label, medium, color);
        } else {
            response.on_hover_text(label);
        }
        clicked
    }

    /// What a page shows from `min`, `width` wide; returns its bottom. What was done to its rows is
    /// added to `actions`.
    fn page_content(
        &mut self,
        ui: &mut Ui,
        page: usize,
        Pos2 { x: left, y: top }: Pos2,
        width: f32,
        sections: &[Section],
        actions: &mut Vec<(String, RowAction)>,
    ) -> f32 {
        // `SETTINGS_DEVICE_ONLY_PATHS` (Appearance, SnapShots, Connections) skip the scope.
        let mut y = if [
            1,
            SNAP_SHOT_PAGE,
            CONNECTIONS_PAGE,
            PROVIDERS_PAGE,
            MEMORY_PAGE,
            DIAGNOSTICS_PAGE,
            VOICE_PAGE,
        ]
        .contains(&page)
        {
            top + 24.0
        } else {
            self.scope_sentence(ui, left, top, width)
        };
        // The last card (or header) ends the content.
        let mut bottom = y;
        if page == PROVIDERS_PAGE {
            // The page draws its own scope sentence ("on <machine>").
            self.settings_target_section(ui, "providers", Pos2::new(left, top), width);
            let bottom = self.providers_page(ui, left, top, width);
            return self.provider_page_sections(ui, left, bottom, width);
        }
        if page == PROJECT_PAGE {
            // `SettingsPageContainer className="gap-6"`.
            return self.projects_page(ui, left, y - 8.0, width);
        }
        if page == KEYBINDINGS_PAGE {
            self.settings_target_section(ui, "keybindings", Pos2::new(left, y), width);
            return self.keybindings_list(ui, left, y, width);
        }
        if page == TOOLS_PAGE {
            return self.tools_page(ui, left, y, width);
        }
        if page == DIAGNOSTICS_PAGE {
            return self.diagnostics_page(ui, left, y, width);
        }
        if page == VOICE_PAGE {
            return self.voice_page(ui, left, y, width);
        }
        // Custom instructions lead the Personalization page.
        if page == MEMORY_PAGE {
            y = self.instructions_card(ui, left, y, width);
        }
        for (index, section) in sections.iter().enumerate() {
            // Discovery sits between Repositories and Text generation.
            if page == SOURCE_CONTROL_PAGE && section.title == "Text generation" {
                self.settings_target_section(ui, "source-control", Pos2::new(left, y), width);
                y = self.discovery_sections(ui, left, y, width);
            }
            if let Some(target) = section_target(page, index, &section.title) {
                self.settings_target_section(ui, target, Pos2::new(left, y), width);
            }
            // Archive groups lead with the project icon (`gap-2`).
            let mut title_left = left + ROW_PAD_X;
            let title_right = left + width - ROW_PAD_X;
            if let Some(project) = &section.project {
                crate::ui::project_icon::paint(
                    ui,
                    Rect::from_min_size(Pos2::new(title_left, y + 6.0), Vec2::splat(16.0)),
                    project,
                );
                title_left += 24.0;
            }
            told(
                ui,
                Rect::from_min_max(Pos2::new(title_left, y), Pos2::new(title_right, y + 28.0)),
                ui.id().with(("section-title", &section.title)),
                &section.title,
                font(14.0, Weight::Regular),
                theme::alpha(theme::foreground(), 0.7),
                None,
            );
            // `headerAction`: Scheduled Tasks' "New task".
            if page == SCHEDULED_TASKS_PAGE && self.connected() {
                let label = "New task";
                let size = Vec2::new(
                    widgets::text_width(ui, label, font(12.0, Weight::Medium))
                        + 7.0 * 2.0
                        + 12.0
                        + 4.0,
                    24.0,
                );
                let button = Rect::from_min_size(Pos2::new(left + width - size.x, y + 2.0), size);
                let response =
                    ui.interact(button, ui.id().with("scheduled-new-task"), Sense::click());
                widgets::name_button(&response, label);
                let color = if response.hovered() {
                    ui.painter()
                        .rect_filled(button, CornerRadius::same(6), theme::accent());
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                };
                theme::paint_icon(
                    ui,
                    "plus",
                    Rect::from_center_size(
                        Pos2::new(button.left() + 7.0 + 6.0, button.center().y),
                        Vec2::splat(12.0),
                    ),
                    12.0,
                    color,
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(button.left() + 7.0 + 16.0, button.top()),
                        button.max,
                    ),
                    label,
                    font(12.0, Weight::Medium),
                    color,
                );
                if response.clicked() {
                    self.new_scheduled_task();
                }
            }
            y += 28.0 + 10.0;
            // Every row but the first carries a 1px divider.
            let heights: Vec<f32> = section
                .rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    // Rows inside an unavailable group carry no divider.
                    let undivided = i == 0 || section.unavailable.is_some();
                    row_height(ui, row, width) - if undivided { 1.0 } else { 0.0 }
                })
                .collect();
            // The unavailable group pads by 6 and leads with its notice.
            let message = section.unavailable.map(|message| {
                let color = theme::muted_foreground();
                let room = width - 2.0 - NOTICE_LEFT - ROW_PAD_X;
                let small = font(12.0, Weight::Regular);
                widgets::galley(ui, message, small, color, 19.5, room)
            });
            let notice = message
                .as_ref()
                .map_or(0.0, |message| 6.0 + 16.0 + message.size().y);
            let card = Rect::from_min_size(
                Pos2::new(left, y),
                Vec2::new(
                    width,
                    heights.iter().sum::<f32>()
                        + 2.0
                        + if notice > 0.0 { notice + 6.0 } else { 0.0 },
                ),
            );
            ui.painter().rect(
                card,
                CornerRadius::same(14),
                card_fill(),
                Stroke::new(1.0, card_border()),
                StrokeKind::Inside,
            );
            if let Some(message) = message {
                let group = card.shrink(1.0);
                ui.painter().rect_filled(
                    group,
                    CornerRadius::same(13),
                    theme::alpha(theme::muted(), 0.2),
                );
                theme::paint_icon(
                    ui,
                    "info",
                    Rect::from_min_size(
                        Pos2::new(group.left() + 16.0, group.top() + 16.0),
                        Vec2::splat(14.0),
                    ),
                    14.0,
                    theme::warning(),
                );
                ui.painter().galley(
                    group.min + Vec2::new(NOTICE_LEFT, 14.0),
                    message,
                    theme::muted_foreground(),
                );
            }
            let mut row_top = card.top() + 1.0 + notice;
            for (index, (row, height)) in section.rows.iter().zip(&heights).enumerate() {
                let divided = index > 0 && section.unavailable.is_none();
                let rect = Rect::from_min_size(
                    Pos2::new(card.left() + 1.0, row_top),
                    Vec2::new(width - 2.0, *height),
                );
                if divided {
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, Vec2::new(rect.width(), 1.0)),
                        0.0,
                        row_divider(),
                    );
                }
                let action = ui
                    .scope(|ui| {
                        if section.unavailable.is_some() {
                            ui.visuals_mut().disabled_alpha = 0.64;
                            ui.disable();
                        }
                        self.settings_row(ui, rect, row, divided)
                    })
                    .inner;
                if let Some(action) = action {
                    actions.push((row.id.clone(), action));
                }
                row_top += height;
            }
            bottom = card.bottom();
            y = bottom + 32.0;
        }
        if page == CONNECTIONS_PAGE {
            y = self.access_page(ui, left, y, width);
            bottom = self.remote_environments(ui, left, y, width);
        }
        // Typography closes the Appearance page.
        if page == crate::ui::typography::APPEARANCE_PAGE {
            bottom = self.appearance_page(ui, left, y, width);
        }
        bottom
    }

    /// One `SettingsRow`: title (with the inheritance and reset slots),
    /// description and status on the left, the control on the right.
    pub(crate) fn settings_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        row: &Row,
        divided: bool,
    ) -> Option<RowAction> {
        self.settings_target_row(ui, &row.id, rect);
        let layout = RowLayout::of(ui, row, rect.width());
        let top = rect.top() + if divided { 1.0 } else { 0.0 };
        let inner_top = top + ROW_PAD_Y;
        let mut left = rect.left() + ROW_PAD_X;
        if let Some(mark) = self.generator_row_mark(&row.id) {
            self.paint_provider_mark(ui, mark, Pos2::new(left, inner_top), 1.0);
        }
        left += row_mark(row);
        let base_left = left;
        // Archived rows open Unarchive / Delete on a secondary click.
        let mut menu = None;
        if row.id.starts_with("archived:") {
            let response = ui.interact(
                rect,
                ui.id().with(("settings-row", &row.id)),
                Sense::click(),
            );
            widgets::name_button(&response, &row.title);
            if response.secondary_clicked() {
                menu = response.interact_pointer_pos().map(RowAction::Menu);
            }
        }
        // The empty archive row leads its title with the archive icon (`gap-2`).
        if row.id == "archive-empty" && self.archived.is_some() {
            theme::paint_icon(
                ui,
                "archive",
                Rect::from_min_size(Pos2::new(left, inner_top), Vec2::new(14.0, 20.0)),
                14.0,
                theme::muted_foreground(),
            );
            left += 22.0;
        }
        ui.painter().galley(
            Pos2::new(left, inner_top.round()),
            layout.title.clone(),
            theme::foreground(),
        );
        // The slots follow the last of its lines.
        let last_line = layout.title.rows.last().map_or(0.0, |line| line.size.x);
        let slot_top = inner_top + layout.title.size().y - 20.0;
        let mut action = None;
        let mut slot_x = left + last_line + 6.0;
        // `AboutVersionTitle`: the version in small mono beside "Version".
        if row.id == "about-version" {
            widgets::text_in(
                ui,
                Rect::from_min_size(
                    Pos2::new(left + last_line + 8.0, slot_top + 1.0),
                    Vec2::new(80.0, 20.0),
                ),
                env!("CARGO_PKG_VERSION"),
                version_font(),
                theme::muted_foreground(),
            );
        }
        // Background activity explains its shared policy in an info tooltip.
        if row.id == "background-activity" {
            let slot = Rect::from_min_size(Pos2::new(slot_x, slot_top), Vec2::splat(20.0));
            widgets::icon_button(
                ui,
                slot,
                ("settings-info", &row.id),
                "info",
                14.0,
                theme::muted_foreground(),
                "This shared policy gates background work such as Git refreshes and provider health checks.",
            );
            slot_x += SLOT;
        }
        // At a project scope, scopable rows show and reset the project's
        // override; other server rows are environment-wide and inert.
        let project_scope = self.is_project_scope();
        let keys = crate::ui::settings_scope::row_server_keys(&row.id);
        let scoped: Vec<&str> = keys
            .iter()
            .copied()
            .filter(|k| crate::ui::settings_scope::is_project_scoped(k))
            .collect();
        let overridden = project_scope && self.project_overrides(&scoped);
        let environment_wide = project_scope && !keys.is_empty() && scoped.is_empty();
        if row.layers {
            let slot = Rect::from_min_size(Pos2::new(slot_x, slot_top), Vec2::splat(20.0));
            if keys.is_empty() {
                let tint = if overridden {
                    theme::primary()
                } else {
                    theme::muted_foreground()
                };
                theme::paint_icon(ui, "layers", slot, 12.0, tint);
            } else {
                self.setting_inheritance(ui, slot, row, keys, overridden);
            }
            slot_x += SLOT;
        }
        let (show_reset, tooltip) = if project_scope && !scoped.is_empty() {
            (overridden, "Reset to inherited value")
        } else if environment_wide {
            (false, "")
        } else {
            (row.reset, "Reset to default")
        };
        if show_reset {
            let slot = Rect::from_min_size(Pos2::new(slot_x, slot_top), Vec2::splat(20.0));
            if widgets::icon_button(
                ui,
                slot,
                ("settings-reset", &row.id),
                "undo-2",
                12.0,
                theme::muted_foreground(),
                tooltip,
            )
            .clicked()
            {
                if project_scope && !scoped.is_empty() {
                    self.clear_project_overrides(&scoped);
                } else {
                    action = Some(RowAction::Reset);
                }
            }
        }
        let mut y = inner_top + title_height(row, &layout.title);
        // A lone emoji (the project icon's) is drawn in color.
        let lone_emoji = crate::ui::emoji::first_emoji(&row.description).as_deref()
            == Some(row.description.trim());
        if lone_emoji {
            crate::ui::emoji::paint_faded(
                ui,
                Pos2::new(base_left + 7.0, y + 4.0 + 9.0),
                12.0,
                row.description.trim(),
                0.8,
            );
            y += 4.0 + 18.0;
        } else if let Some(description) = layout.description.clone() {
            let height = description.size().y;
            ui.painter().galley(
                Pos2::new(base_left, y + 4.0),
                description,
                theme::muted_foreground(),
            );
            y += 4.0 + height;
        }
        if let (Some(status), Some(laid)) = (&row.status, layout.status.clone()) {
            paint_text(ui, Pos2::new(base_left, y + 6.0), laid, status);
        }
        let right = rect.right() - ROW_PAD_X;
        let extra = layout.children;
        let center_y = layout.control_middle(top, rect.bottom());
        if let Control::Lines { value, placeholder } = &row.control {
            let area = Rect::from_min_max(
                Pos2::new(base_left, rect.bottom() - extra),
                Pos2::new(right, rect.bottom()),
            );
            return self
                .settings_lines(ui, area, row, value, placeholder)
                .or(action);
        }
        if let Control::Unconfirmed { confirm, .. } = &row.control {
            let area = Rect::from_min_max(
                Pos2::new(base_left, rect.bottom() - extra),
                Pos2::new(right, rect.bottom()),
            );
            action = self.confirm_deletion(ui, area, &row.id, confirm).or(action);
        } else if extra > 0.0 && environment_wide {
            self.row_children(&mut inert(ui, rect), rect, row, extra);
        } else if extra > 0.0 {
            self.row_children(ui, rect, row, extra);
        }
        if environment_wide {
            // `inertControl`: dimmed, inert, explained on hover.
            let control = Rect::from_min_max(
                Pos2::new(
                    right - control_width(ui, &row.control).min(layout.room),
                    rect.top(),
                ),
                Pos2::new(right, rect.bottom()),
            );
            self.settings_control(&mut inert(ui, rect), row, right, center_y, layout.room);
            ui.interact(
                control,
                ui.id().with(("inert-control", &row.id)),
                Sense::hover(),
            )
            .on_hover_text("Environment-wide setting. Select an environment to change it.");
            return menu;
        }
        self.settings_control(ui, row, right, center_y, layout.room)
            .or(action)
            .or(menu)
    }

    /// The one-line field of `row`, at `value` until the user types: another client's change
    /// shows, and is not undone as the field is left. Returns the text to save.
    fn settings_field(
        &mut self,
        ui: &mut Ui,
        field: Rect,
        row: &Row,
        value: &str,
        placeholder: &str,
    ) -> Option<String> {
        let key = self.edit_key(&row.id);
        let typed = self.settings_edits.remove(&key);
        let mut text = typed.unwrap_or_else(|| value.to_owned());
        let named = (row.title.as_str(), placeholder);
        let (_, done, _) = number_or_text_field(ui, field, &key, &mut text, named);
        if done {
            let text = text.trim();
            return (text != value).then(|| text.to_owned());
        }
        if text != value {
            self.settings_edits.insert(key, text);
        }
        None
    }

    /// The control of a row, ending at `right` and at most `room` wide.
    pub(crate) fn settings_control(
        &mut self,
        ui: &mut Ui,
        row: &Row,
        right: f32,
        center_y: f32,
        room: f32,
    ) -> Option<RowAction> {
        let (id, title) = (&row.id, &row.title);
        // A control `width` wide, or as wide as there is room.
        let place = |width: f32| {
            let size = Vec2::new(width.min(room), 28.0);
            Rect::from_min_size(Pos2::new(right - size.x, center_y - 14.0), size)
        };
        match row.control.drawn() {
            Control::Switch(on) => {
                switch(ui, right, center_y, *on, id, title).then_some(RowAction::Toggle(!on))
            }
            Control::SwitchMenu(on) => {
                let button = Rect::from_min_size(
                    Pos2::new(right - 28.0, center_y - 14.0),
                    Vec2::splat(28.0),
                );
                let response = widgets::icon_button(
                    ui,
                    button,
                    ("settings-row-menu", &row.id),
                    "ellipsis",
                    16.0,
                    theme::foreground(),
                    &format!("Actions for {}", row.title),
                );
                if response.clicked() {
                    return Some(RowAction::Menu(button.left_bottom()));
                }
                switch(ui, button.left() - 8.0, center_y, *on, id, title)
                    .then_some(RowAction::Toggle(!on))
            }
            Control::Retention(days) => {
                if switch(ui, right, center_y, days.is_some(), id, title) {
                    return Some(RowAction::Toggle(days.is_none()));
                }
                let control_right = right - 42.0;
                let Some(days) = days else {
                    let small = font(12.0, Weight::Regular);
                    let width = widgets::text_width(ui, "Off", small.clone());
                    widgets::text(
                        ui,
                        Pos2::new(control_right - width, center_y - 8.0),
                        "Off",
                        small,
                        theme::muted_foreground(),
                        16.0,
                    );
                    return None;
                };
                self.retention_field(ui, row, control_right, center_y, *days)
            }
            Control::Select {
                value,
                options,
                width,
                icon,
            } => {
                let label = chosen(value, options);
                let trigger = place(select_width(ui, label, *width, icon.is_some()));
                let menu_id = format!("settings-select:{}", row.id);
                let open = self.open_menu.as_deref() == Some(menu_id.as_str());
                let response = select_trigger(ui, trigger, row, label, *icon, open);
                if response.clicked() {
                    self.open_menu = if open { None } else { Some(menu_id.clone()) };
                }
                let entries: Vec<MenuEntry> = options
                    .iter()
                    .map(|(v, l)| {
                        MenuEntry::Item(MenuItem {
                            selected: v == value,
                            ..MenuItem::new(l)
                        })
                    })
                    .collect();
                widgets::menu_aligned(
                    ui,
                    &mut self.open_menu,
                    &menu_id,
                    trigger,
                    false,
                    true,
                    &entries,
                )
                .map(|index| RowAction::Select(options[index].0.clone()))
            }
            Control::Choices { heading, choices } => {
                let label = choices_label(choices);
                let trigger = place(select_width(ui, &label, CHOICES_WIDTH, false));
                let menu_id = format!("settings-choices:{}", row.id);
                let open = self.open_menu.as_deref() == Some(menu_id.as_str());
                if select_trigger(ui, trigger, row, &label, None, open).clicked() {
                    self.open_menu = if open { None } else { Some(menu_id.clone()) };
                }
                let items = choices.iter().map(|choice| {
                    MenuEntry::Item(MenuItem {
                        checked: Some(choice.on),
                        disabled: choice.fixed,
                        ..MenuItem::new(choice.label)
                    })
                });
                let mut entries = vec![MenuEntry::Header(heading)];
                entries.extend(items);
                entries.push(MenuEntry::Separator);
                entries.push(MenuEntry::Item(MenuItem {
                    disabled: !row.reset,
                    ..MenuItem::new("Reset to default")
                }));
                let menu = &mut self.open_menu;
                let clicked =
                    widgets::menu_aligned(ui, menu, &menu_id, trigger, false, true, &entries)?;
                // The heading comes first; what is not an item is the reset.
                let Some(choice) = choices.get(clicked - 1) else {
                    return Some(RowAction::Reset);
                };
                self.open_menu = Some(menu_id);
                Some(RowAction::Select(choice.id.into()))
            }
            Control::Number(value) => {
                let typed = self.settings_field(ui, place(96.0), row, &value.to_string(), "")?;
                let typed = typed.parse().ok().filter(|typed| typed != value);
                typed.map(RowAction::Number)
            }
            Control::Field {
                value,
                placeholder,
                width,
            } => self
                .settings_field(ui, place(*width), row, value, placeholder)
                .map(RowAction::Text),
            Control::Secret {
                saved,
                placeholder,
                width,
            } => {
                let field = place(*width);
                // A saved secret shows as the server's redaction, like upstream's input.
                let hint = if *saved { REDACTED } else { placeholder };
                // Without the server there is nowhere to send what would be typed.
                let connected = self.connected();
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
                if !connected {
                    child.disable();
                }
                let text = self.secret_fields.draw(&row.id);
                let response = text_input(&mut child, field, text, (title, hint), |edit| {
                    edit.id(field_id(&row.id)).password(true)
                });
                if !(response.lost_focus() && connected) {
                    return None;
                }
                let typed = self.secret_fields.take(&row.id, ui.ctx());
                let typed = typed.trim();
                (!typed.is_empty()).then(|| RowAction::Text(typed.to_owned()))
            }
            Control::Text(value) => self
                .settings_field(ui, place(288.0), row, value, "~/")
                .map(RowAction::Text),
            Control::Note(words) => {
                let place = place(note_width(ui, words));
                let small = font(12.0, Weight::Regular);
                widgets::text_in(ui, place, words, small, theme::muted_foreground());
                None
            }
            Control::Model {
                label,
                icon,
                traits,
                switch: trailing,
            } => {
                let mut x = right;
                if let Some(on) = *trailing {
                    if switch(ui, right, center_y, on, id, title) {
                        return Some(RowAction::Toggle(!on));
                    }
                    if !on {
                        return None;
                    }
                    x = right - MODEL_SWITCH;
                }
                let shown = traits.as_deref().map(|traits| (traits, None));
                let buttons: Vec<_> = shown.into_iter().chain([(label.as_str(), *icon)]).collect();
                // Where the row has no room for both labels, the traits give way first, to half.
                let mut left_over = room - (right - x);
                let model = model_button_width(ui, label, icon.is_some()).min(left_over / 2.0);
                for (index, (text, icon)) in buttons.iter().enumerate() {
                    let is_model = index + 1 == buttons.len();
                    let kept = left_over - if is_model { 0.0 } else { model + 6.0 };
                    let whole = model_button_width(ui, text, icon.is_some());
                    let width = whole.min(kept);
                    left_over -= width + 6.0;
                    let button = Rect::from_min_size(
                        Pos2::new(x - width, center_y - 14.0),
                        Vec2::new(width, 28.0),
                    );
                    x = button.left() - 6.0;
                    let response = ui.interact(
                        button,
                        ui.id().with(("settings-model", &row.id, index)),
                        Sense::click(),
                    );
                    let kind = if is_model { "model" } else { "traits" };
                    widgets::name_select(&response, &format!("{title}, {kind}"), text);
                    let menu_open = self.open_menu.as_deref()
                        == Some(format!("settings-{kind}:{}", row.id).as_str());
                    if response.hovered() || menu_open {
                        ui.painter()
                            .rect_filled(button, CornerRadius::same(8), theme::accent());
                    }
                    let mut tx = button.left() + 10.0;
                    if let Some(icon) = icon {
                        theme::paint_icon(
                            ui,
                            icon,
                            Rect::from_min_size(
                                Pos2::new(tx + 1.0, button.top()),
                                Vec2::new(16.0, 28.0),
                            ),
                            16.0,
                            theme::muted_foreground(),
                        );
                        tx += 23.0;
                    }
                    let text_width = widgets::text_in(
                        ui,
                        Rect::from_min_max(
                            Pos2::new(tx, button.top()),
                            Pos2::new(button.right() - 23.0, button.bottom()),
                        ),
                        text,
                        font(14.0, Weight::Medium),
                        theme::muted_foreground(),
                    );
                    theme::paint_icon(
                        ui,
                        "chevron-down",
                        Rect::from_min_size(
                            Pos2::new(tx + text_width + 4.0, button.top()),
                            Vec2::new(14.0, 28.0),
                        ),
                        14.0,
                        theme::muted_foreground(),
                    );
                    // The model button (the last one) opens the model picker,
                    // the traits button the traits menu.
                    let clicks = response.clicked();
                    if width < whole {
                        response.on_hover_text(*text);
                    }
                    if clicks {
                        let menu = format!("settings-{kind}:{}", row.id);
                        self.open_menu =
                            (self.open_menu.as_deref() != Some(menu.as_str())).then_some(menu);
                        self.settings_picker = Some((row.id.clone(), button));
                    }
                }
                None
            }
            // Drawn under the row, or by the page.
            Control::Lines { .. }
            | Control::Unconfirmed { .. }
            | Control::Page(_)
            | Control::None => None,
            Control::OutlineIcon {
                label,
                icon,
                icon_size,
            } => {
                let button = place(outline_icon_width(ui, label, *icon_size));
                let response = ui.interact(
                    button,
                    ui.id().with(("settings-outline", &row.id)),
                    Sense::click(),
                );
                name_row_button(&response, label, title);
                ui.painter().rect(
                    button,
                    CornerRadius::same(10),
                    if response.hovered() {
                        theme::overlay(0.05)
                    } else {
                        theme::control_surface()
                    },
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                theme::paint_icon(
                    ui,
                    icon,
                    Rect::from_min_size(
                        Pos2::new(button.left() + 8.0, center_y - icon_size / 2.0),
                        Vec2::splat(*icon_size),
                    ),
                    *icon_size,
                    theme::muted_foreground(),
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(button.left() + 14.0 + icon_size, button.top()),
                        button.max,
                    ),
                    label,
                    font(14.0, Weight::Medium),
                    theme::foreground(),
                );
                response.clicked().then_some(RowAction::Click)
            }
            Control::ProjectIcon(project) => {
                let mut x = right;
                let mut chosen = None;
                for label in ["Choose file", "Choose icon"] {
                    let width = widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 20.0;
                    let button = Rect::from_min_size(
                        Pos2::new(x - width, center_y - 14.0),
                        Vec2::new(width, 28.0),
                    );
                    x = button.left() - 8.0;
                    let response = ui.interact(
                        button,
                        ui.id().with(("project-icon-button", label)),
                        Sense::click(),
                    );
                    widgets::name_button(&response, label);
                    ui.painter().rect(
                        button,
                        CornerRadius::same(10),
                        if response.hovered() {
                            theme::overlay(0.05)
                        } else {
                            theme::control_surface()
                        },
                        Stroke::new(1.0, theme::input()),
                        StrokeKind::Inside,
                    );
                    widgets::text_in(
                        ui,
                        Rect::from_min_max(
                            Pos2::new(button.left() + 10.0, button.top()),
                            button.max,
                        ),
                        label,
                        font(14.0, Weight::Medium),
                        theme::foreground(),
                    );
                    if response.clicked() {
                        chosen = Some(RowAction::Select(label.to_owned()));
                    }
                }
                crate::ui::project_icon::paint(
                    ui,
                    Rect::from_min_size(Pos2::new(x - 24.0, center_y - 12.0), Vec2::splat(24.0)),
                    project,
                );
                chosen
            }
            Control::Destructive { label, icon } => {
                let destructive = theme::error_foreground();
                let width = widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 38.0;
                let button = place(width);
                let response = ui.interact(
                    button,
                    ui.id().with(("settings-destructive", &row.id)),
                    Sense::click(),
                );
                name_row_button(&response, label, title);
                ui.painter().rect(
                    button,
                    CornerRadius::same(10),
                    if response.hovered() {
                        theme::alpha(destructive, 0.08)
                    } else {
                        theme::control_surface()
                    },
                    Stroke::new(1.0, theme::alpha(destructive, 0.32)),
                    StrokeKind::Inside,
                );
                theme::paint_icon(
                    ui,
                    icon,
                    Rect::from_min_size(
                        Pos2::new(button.left() + 10.0, center_y - 8.0),
                        Vec2::splat(16.0),
                    ),
                    16.0,
                    destructive,
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(button.left() + 30.0, button.top()), button.max),
                    label,
                    font(14.0, Weight::Medium),
                    destructive,
                );
                response.clicked().then_some(RowAction::Click)
            }
            Control::OutlineXs { label, icon } => {
                // A bare label (no `ml-0.5`) starts 2px closer to the icon.
                let width = widgets::outline_button_width(ui, true, label) - 2.0;
                let button = Rect::from_min_size(
                    Pos2::new(right - width, center_y - 12.0),
                    Vec2::new(width, 24.0),
                );
                let response = widgets::outline_button(
                    ui,
                    button,
                    ("settings-outline", &row.id),
                    Some((icon, theme::muted_foreground())),
                    "",
                    CornerRadius::same(8),
                );
                name_row_button(&response, label, title);
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(button.left() + 22.0, button.top()), button.max),
                    label,
                    font(12.0, Weight::Medium),
                    theme::foreground(),
                );
                response.clicked().then_some(RowAction::Click)
            }
            Control::Button(label) => {
                let button = place(widgets::outline_button_width(ui, false, label) + 6.0);
                let response = ui.interact(
                    button,
                    ui.id().with(("settings-button", &row.id)),
                    Sense::click(),
                );
                name_row_button(&response, label, title);
                ui.painter().rect(
                    button,
                    CornerRadius::same(10),
                    if response.hovered() {
                        theme::overlay(0.05)
                    } else {
                        theme::control_surface()
                    },
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                let text_width = widgets::text_width(ui, label, font(14.0, Weight::Medium));
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(button.center().x - text_width / 2.0, button.top()),
                        button.max,
                    ),
                    label,
                    font(14.0, Weight::Medium),
                    theme::foreground(),
                );
                response.clicked().then_some(RowAction::Click)
            }
        }
    }
}

/// A page in the sidebar; returns whether it was clicked.
fn settings_nav_item(
    ui: &Ui,
    item: Rect,
    index: usize,
    label: &str,
    icon: &str,
    active: bool,
) -> bool {
    let response = ui.interact(item, ui.id().with(("settings-nav", index)), Sense::click());
    widgets::name_button(&response, label);
    crate::ui::settings_parts::show_focus(ui, &response, item, 8);
    if active {
        crate::app::panes::mark_current(&response);
        ui.painter().rect_filled(
            item,
            CornerRadius::same(8),
            theme::alpha(theme::sidebar_foreground(), 0.07),
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(item, CornerRadius::same(8), theme::accent());
    }
    let (icon_color, text_color) = if active || response.hovered() {
        (theme::sidebar_foreground(), theme::sidebar_foreground())
    } else {
        (
            theme::sidebar_icon(),
            theme::alpha(theme::sidebar_muted(), 0.8),
        )
    };
    theme::paint_icon(
        ui,
        icon,
        Rect::from_min_size(
            Pos2::new(item.left() + 10.0, item.center().y - 8.0),
            Vec2::splat(16.0),
        ),
        16.0,
        icon_color,
    );
    widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(item.left() + 34.0, item.top()), item.max),
        label,
        font(14.0, Weight::Medium),
        text_color,
    );
    response.clicked()
}

/// Says what a button at the end of a row does to a screen reader, which does not see its row.
fn name_row_button(response: &egui::Response, label: &str, row: &str) {
    if label == row {
        widgets::name_button(response, label);
    } else {
        widgets::name_button(response, &format!("{label}, {row}"));
    }
}

/// The label of the option that is chosen.
fn chosen<'a>(value: &'a str, options: &'a [(String, String)]) -> &'a str {
    let option = options.iter().find(|(v, _)| v == value);
    option.map_or(value, |(_, label)| label)
}

/// The width of a select: at least `width`, and all that its label takes.
fn select_width(ui: &Ui, label: &str, width: f32, icon: bool) -> f32 {
    let icon = if icon { 20.0 } else { 0.0 };
    // `px-2.5`, the value, `gap-1.5` and the chevron slot.
    let whole = widgets::text_width(ui, label, font(14.0, Weight::Regular)) + icon + 34.0;
    whole.ceil().max(width)
}

/// The button of a select, or of a menu of choices, which says `label`.
fn select_trigger(
    ui: &mut Ui,
    trigger: Rect,
    row: &Row,
    label: &str,
    icon: Option<&str>,
    open: bool,
) -> egui::Response {
    let response = ui.interact(
        trigger,
        ui.id().with(("settings-select", &row.id)),
        Sense::click(),
    );
    widgets::name_select(&response, &row.title, label);
    ui.painter().rect(
        trigger,
        CornerRadius::same(10),
        if response.hovered() || open {
            theme::overlay(0.05)
        } else {
            theme::control_surface()
        },
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let mut text_left = trigger.left() + 10.0;
    if let Some(icon) = icon {
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(text_left, trigger.top()), Vec2::new(14.0, 28.0)),
            14.0,
            theme::muted_foreground(),
        );
        text_left += 20.0;
    }
    let galley = widgets::galley_truncated(
        ui,
        label,
        font(14.0, Weight::Regular),
        theme::foreground(),
        20.0,
        // The value slot stops `gap-1.5` before the chevron.
        trigger.right() - 24.0 - text_left,
    );
    let cut = galley.elided;
    ui.painter().galley(
        Pos2::new(text_left, trigger.center().y - 10.0),
        galley,
        theme::foreground(),
    );
    theme::paint_icon(
        ui,
        "chevron-down",
        Rect::from_min_size(
            Pos2::new(trigger.right() - 18.0, trigger.top()),
            Vec2::new(12.0, 28.0),
        ),
        12.0,
        theme::muted_foreground(),
    );
    if cut {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// `w-40`.
const CHOICES_WIDTH: f32 = 160.0;

/// How many of `choices` show.
fn choices_label(choices: &[Choice]) -> String {
    let on = choices.iter().filter(|choice| choice.on).count();
    format!("{on} of {} on", choices.len())
}

fn note_width(ui: &Ui, words: &str) -> f32 {
    widgets::text_width(ui, words, font(12.0, Weight::Regular)).ceil()
}

/// A bordered single-line field with its name and its placeholder; returns (changed, committed,
/// text). Enter or losing focus commits.
pub(crate) fn number_or_text_field(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    text: &mut String,
    named: (&str, &str),
) -> (bool, bool, String) {
    let response = text_input(ui, rect, text, named, |edit| {
        edit.id_salt(("settings-field", id))
    });
    (response.changed(), response.lost_focus(), text.clone())
}

/// The field itself, with its name and its placeholder; `apart` gives the text edit its id, and
/// what else sets it apart.
pub(crate) fn text_input(
    ui: &mut Ui,
    rect: Rect,
    text: &mut String,
    (name, placeholder): (&str, &str),
    apart: impl for<'t> FnOnce(egui::TextEdit<'t>) -> egui::TextEdit<'t>,
) -> egui::Response {
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        theme::control_surface(),
        Stroke::new(1.0, theme::input()),
        StrokeKind::Inside,
    );
    let inner = Rect::from_min_max(
        rect.min + Vec2::new(10.0, 5.0),
        rect.max - Vec2::new(10.0, 3.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let response = child.add(
        apart(egui::TextEdit::singleline(text))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(font(14.0, Weight::Regular))
            .text_color(theme::foreground())
            .desired_width(rect.width() - 20.0)
            .vertical_align(egui::Align::Center),
    );
    widgets::name_field(&response, name);
    if !text.is_empty() {
        return response;
    }
    let line = Rect::from_min_size(
        Pos2::new(inner.left(), rect.top() + 4.0),
        Vec2::new(inner.width(), 20.0),
    );
    widgets::placeholder(ui, response, line, placeholder, font(14.0, Weight::Regular))
}

/// A button of the default model: its icon, its label and the chevron.
fn model_button_width(ui: &Ui, label: &str, icon: bool) -> f32 {
    let icon = if icon { 22.0 } else { 0.0 };
    let label = widgets::text_width(ui, label, font(14.0, Weight::Medium));
    (10.0 + icon + label + 4.0 + 14.0 + 10.0).ceil()
}

fn control_width(ui: &Ui, control: &Control) -> f32 {
    let control = control.drawn();
    match control {
        Control::Switch(_) => 30.0,
        Control::SwitchMenu(_) => 30.0 + 8.0 + 28.0,
        Control::Select {
            value,
            options,
            width,
            icon,
        } => select_width(ui, chosen(value, options), *width, icon.is_some()),
        Control::Choices { choices, .. } => {
            select_width(ui, &choices_label(choices), CHOICES_WIDTH, false)
        }
        Control::Number(_) => 96.0,
        Control::Retention(None) => {
            42.0 + widgets::text_width(ui, "Off", font(12.0, Weight::Regular))
        }
        Control::Retention(Some(days)) => 42.0 + retention_width(ui, &days.to_string()),
        Control::Text(_) => 288.0,
        Control::Field { width, .. } | Control::Secret { width, .. } | Control::Page(width) => {
            *width
        }
        Control::Note(words) => note_width(ui, words),
        // Under the row.
        Control::Lines { .. } | Control::Unconfirmed { .. } => 0.0,
        Control::Model {
            label,
            traits,
            switch,
            ..
        } => {
            let w = |t: &str| widgets::text_width(ui, t, font(14.0, Weight::Medium)) + 60.0;
            let switch = if *switch == Some(true) {
                MODEL_SWITCH
            } else {
                0.0
            };
            w(label) + traits.as_deref().map_or(0.0, |t| w(t) + 8.0) + switch
        }
        Control::Button(label) => widgets::outline_button_width(ui, false, label) + 6.0,
        Control::OutlineXs { label, .. } => widgets::outline_button_width(ui, true, label) - 2.0,
        Control::OutlineIcon {
            label, icon_size, ..
        } => outline_icon_width(ui, label, *icon_size),
        Control::ProjectIcon(_) => {
            let button =
                |label: &str| widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 20.0;
            24.0 + 8.0 + button("Choose icon") + 8.0 + button("Choose file")
        }
        Control::Destructive { label, .. } => {
            widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 38.0
        }
        Control::None => 0.0,
    }
}

/// What a result of the search calls a whole section of a page, the `index`th, where the other
/// results lead to a row.
fn section_target(page: usize, index: usize, title: &str) -> Option<&'static str> {
    match (page, title) {
        (0, "New threads") => Some("project-defaults"),
        (STORAGE_PAGE, "Worktrees") => Some("storage-worktrees"),
        (STORAGE_PAGE, "Artifacts and logs") => Some("storage-artifacts"),
        // The archive has a section for each project.
        (ARCHIVE_PAGE, _) if index == 0 => Some("archive"),
        (SCHEDULED_TASKS_PAGE, _) if index == 0 => Some("scheduled-tasks"),
        _ => None,
    }
}

/// Where a setting shows that the chosen scope cannot change.
fn inert(ui: &mut Ui, rect: Rect) -> Ui {
    let mut inert = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    inert.disable();
    inert.set_opacity(0.5);
    inert
}

/// An outline `sm` button: `px-[9px]`, the icon pulled in by `-mx-0.5`,
/// `gap-2`, the label.
fn outline_icon_width(ui: &Ui, label: &str, icon_size: f32) -> f32 {
    (24.0 + icon_size + widgets::text_width(ui, label, font(14.0, Weight::Medium))).round()
}

/// `formatRelativeTimeLabel`: "just now", "5m ago", "3h ago", "2d ago".
pub(crate) fn relative_time_label(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let Some(date) = crate::timeline::parse_time(iso) else {
        return String::new();
    };
    let seconds = (now - date).num_seconds();
    if seconds < 60 {
        return "just now".into();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m ago");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h ago");
    }
    format!("{}d ago", hours / 24)
}

impl App {
    /// Loads the archived threads (`orchestration.getArchivedShellSnapshot`).
    pub(crate) fn request_archived(&mut self) {
        self.archived = None;
        self.send_request(
            "archived".into(),
            "orchestration.getArchivedShellSnapshot",
            json!({}),
        );
    }

    /// `ArchivedThreadsPanel`: archived threads grouped by project, newest
    /// archive first, or the empty, loading or error row.
    fn archive_sections(&self) -> Vec<Section> {
        let empty = |title: &str, description: String| {
            vec![Section {
                title: "Archived threads".into(),
                project: None,
                unavailable: None,
                rows: vec![Row {
                    id: "archive-empty".into(),
                    title: title.into(),
                    description,
                    status: None,
                    layers: false,
                    reset: false,
                    control: Control::None,
                }],
            }]
        };
        let snapshot = match &self.archived {
            None => {
                return empty(
                    "Loading archived threads",
                    "Checking connected environments.".into(),
                );
            }
            Some(Err(error)) => return empty("Could not load archived threads", error.clone()),
            Some(Ok(snapshot)) => snapshot,
        };
        let projects: Vec<crate::model::Project> = snapshot["projects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| serde_json::from_value::<crate::model::Project>(p.clone()).ok())
            // A project scope lists only that project's threads.
            .filter(|p| {
                self.settings_project()
                    .is_none_or(|scoped| scoped.id == p.id)
            })
            .collect();
        let mut threads: Vec<&Value> = snapshot["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .collect();
        let hidden = self.tag_hidden_archived(&threads);
        threads.retain(|thread| !thread["id"].as_str().is_some_and(|id| hidden.contains(id)));
        let mut sections = Vec::new();
        for project in projects {
            let mut project_threads: Vec<&&Value> = threads
                .iter()
                .filter(|t| t["projectId"] == project.id.as_str())
                .collect();
            if project_threads.is_empty() {
                continue;
            }
            let key = |t: &Value| {
                t["archivedAt"]
                    .as_str()
                    .or(t["createdAt"].as_str())
                    .unwrap_or_default()
                    .to_owned()
            };
            project_threads.sort_by(|a, b| {
                key(b)
                    .cmp(&key(a))
                    .then_with(|| b["id"].as_str().cmp(&a["id"].as_str()))
            });
            let rows = project_threads
                .iter()
                .map(|thread| {
                    let created = thread["createdAt"].as_str().unwrap_or_default();
                    let archived = thread["archivedAt"].as_str().unwrap_or(created);
                    Row {
                        id: format!("archived:{}", thread["id"].as_str().unwrap_or_default()),
                        title: thread["title"].as_str().unwrap_or_default().to_owned(),
                        description: format!(
                            "Archived {} \u{b7} Created {}",
                            relative_time_label(archived, self.now),
                            relative_time_label(created, self.now)
                        ),
                        status: None,
                        layers: false,
                        reset: false,
                        control: Control::OutlineXs {
                            label: "Unarchive",
                            icon: "archive-x",
                        },
                    }
                })
                .collect();
            sections.push(Section {
                title: project.title.clone(),
                project: Some(project),
                unavailable: None,
                rows,
            });
        }
        if sections.is_empty() {
            return empty(
                "No archived threads",
                "Archived threads will appear here.".into(),
            );
        }
        sections
    }

    fn apply_archive(&mut self, id: &str, action: RowAction) {
        let Some(thread_id) = id.strip_prefix("archived:") else {
            return;
        };
        match action {
            RowAction::Click => self.unarchive(thread_id),
            RowAction::Menu(at) => {
                self.archive_menu = Some((thread_id.to_owned(), context_menu::State::new(at)))
            }
            _ => {}
        }
    }

    /// Unarchives a thread and drops it from the loaded list right away.
    fn unarchive(&mut self, thread_id: &str) {
        self.dispatch(crate::model::command("thread.unarchive", thread_id));
        if let Some(Ok(snapshot)) = &mut self.archived
            && let Some(threads) = snapshot["threads"].as_array_mut()
        {
            threads.retain(|t| t["id"] != thread_id);
        }
    }

    /// The archived row's context menu: Unarchive, Delete.
    fn archive_context_menu(&mut self, ui: &mut Ui) {
        let Some((thread_id, state)) = self.archive_menu.take() else {
            return;
        };
        let items = vec![
            context_menu::Item::new("unarchive", "Unarchive"),
            context_menu::Item {
                destructive: true,
                ..context_menu::Item::new("delete", "Delete")
            },
        ];
        let mut open = Some(state);
        let clicked = context_menu::show(ui, &mut open, &items);
        if let Some(state) = open {
            self.archive_menu = Some((thread_id.clone(), state));
        }
        match clicked.as_deref() {
            Some("unarchive") => self.unarchive(&thread_id),
            Some("delete") => {
                let title = self
                    .archived
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .and_then(|s| {
                        s["threads"]
                            .as_array()?
                            .iter()
                            .find(|t| t["id"] == thread_id.as_str())
                            .and_then(|t| t["title"].as_str().map(str::to_owned))
                    })
                    .unwrap_or_default();
                let command = crate::model::command("thread.delete", &thread_id);
                if self.client_settings["confirmThreadDelete"] == false {
                    self.dispatch(command);
                    self.request_archived();
                } else {
                    self.confirm = Some(crate::ui::thread_menu::Confirm {
                        title: format!("Delete thread \"{title}\"?"),
                        message: "This permanently clears conversation history for this thread."
                            .into(),
                        confirm_label: "Delete",
                        command,
                        more: Vec::new(),
                    });
                }
            }
            _ => {}
        }
    }
}

/// Usage commands sort as one block in page order (`usageCommandOrder`).
const USAGE_COMMANDS: [&str; 7] = [
    "usage.cost",
    "usage.tokens",
    "usage.limits",
    "usage.period.day",
    "usage.period.week",
    "usage.period.month",
    "usage.period.quarter",
];

/// `commandLabel`: "chat.newLocal" reads "Chat: New Local".
/// `compareCommands` keyed by label: Usage commands sort as one block in
/// page order where the first of them would.
pub(crate) fn command_order(command: &str, label: &str) -> (String, usize) {
    match USAGE_COMMANDS.iter().position(|c| *c == command) {
        Some(rank) => (command_label(USAGE_COMMANDS[0]).to_lowercase(), rank),
        None => (label.to_lowercase(), 0),
    }
}

pub(crate) fn command_label(command: &str) -> String {
    match command {
        "thread.copyReference" => return "Pull Request: Copy Link or Thread ID".into(),
        "thread.toggleRead" => return "Thread: Toggle Read/Unread".into(),
        "preview.find" => return "Preview: Find on Page".into(),
        _ => {}
    }
    let named = [
        ("workspace.focusNext", "Focus Next Workspace Area"),
        ("workspace.focusPrevious", "Focus Previous Workspace Area"),
        (
            "composer.sendAndNextThread",
            "Composer: Send and Go to Next Thread",
        ),
        ("thread.recent.next", "Recent Threads: Next"),
        ("thread.recent.previous", "Recent Threads: Previous"),
        ("usage.cost", "Usage: Cost"),
        ("usage.tokens", "Usage: Tokens"),
        ("usage.limits", "Usage: Limits"),
        ("usage.period.day", "Usage: Period: Past 24h"),
        ("usage.period.week", "Usage: Period: 7 days"),
        ("usage.period.month", "Usage: Period: 30 days"),
        ("usage.period.quarter", "Usage: Period: 90 days"),
    ];
    if let Some((_, label)) = named.iter().find(|(c, _)| *c == command) {
        return (*label).into();
    }
    let title_case = |segment: &str| -> String {
        let mut spaced = String::new();
        let mut previous: Option<char> = None;
        for c in segment.chars() {
            if c.is_uppercase() && previous.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit())
            {
                spaced.push(' ');
            }
            spaced.push(c);
            previous = Some(c);
        }
        spaced
            .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                chars
                    .next()
                    .map(|f| f.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    if let Some(script) = command
        .strip_prefix("script.")
        .and_then(|rest| rest.strip_suffix(".run"))
    {
        return format!("Run Script: {}", title_case(script));
    }
    command
        .split('.')
        .map(title_case)
        .collect::<Vec<_>>()
        .join(": ")
}

/// `whenAstToExpression`.
pub(crate) fn when_expression(node: &Value) -> String {
    let wrap = |n: &Value| match n["type"].as_str() {
        Some("identifier") | Some("not") => when_expression(n),
        _ => format!("({})", when_expression(n)),
    };
    match node["type"].as_str() {
        Some("identifier") => node["name"].as_str().unwrap_or_default().to_owned(),
        Some("not") => format!("!{}", wrap(&node["node"])),
        Some("and") => format!("{} && {}", wrap(&node["left"]), wrap(&node["right"])),
        Some("or") => format!("{} || {}", wrap(&node["left"]), wrap(&node["right"])),
        _ => String::new(),
    }
}

impl App {
    /// `KeybindingsSettings`: the bindings, sorted by command, with their
    /// keys; shortcuts edit in place (see `keybindings`).
    /// The JSON file action is not ported.
    fn keybindings_list(&mut self, ui: &mut Ui, left: f32, mut y: f32, width: f32) -> f32 {
        let mut rows =
            crate::ui::keybindings::build_rows(&self.state.config["keybindings"], when_expression);
        let order = |command: &str| -> (String, usize) {
            match USAGE_COMMANDS.iter().position(|c| *c == command) {
                Some(rank) => (USAGE_COMMANDS[0].to_owned(), rank),
                None => (command.to_owned(), 0),
            }
        };
        let all_rows =
            crate::ui::keybindings::build_rows(&self.state.config["keybindings"], when_expression);
        let pill = |key: &str| {
            crate::ui::keybindings::pill_parts(key)
                .join("+")
                .to_lowercase()
        };
        rows.sort_by(|a, b| {
            order(&a.command)
                .cmp(&order(&b.command))
                .then_with(|| pill(&a.key).cmp(&pill(&b.key)))
        });

        // `buildKeybindingRows`' query filter.
        if let Some(query) = &self.keybinding_search {
            let query = query.trim().to_lowercase();
            if !query.is_empty() {
                rows.retain(|row| {
                    let source = if row.custom { "custom" } else { "default" };
                    row.command.to_lowercase().contains(&query)
                        || command_label(&row.command).to_lowercase().contains(&query)
                        || row.key.to_lowercase().contains(&query)
                        || source.contains(&query)
                });
            }
        }
        let adding = self.new_keybinding.is_some();

        // Header: title, binding count, search, add and the (unported) file action.
        let title_width = widgets::text_in(
            ui,
            Rect::from_min_size(Pos2::new(left + 16.0, y), Vec2::new(200.0, 28.0)),
            "Keybindings",
            font(14.0, Weight::Regular),
            theme::alpha(theme::foreground(), 0.7),
        );
        let mut x = left + width - 16.0;
        let searching = self.keybinding_search.is_some();
        let actions: &[(&str, &str)] = if searching {
            &[
                ("file-braces", "Open keybindings.json"),
                ("plus", "Add keybinding"),
            ]
        } else {
            &[
                ("file-braces", "Open keybindings.json"),
                ("plus", "Add keybinding"),
                ("search", "Search keybindings"),
            ]
        };
        for (icon, tip) in actions {
            let button = Rect::from_min_size(Pos2::new(x - 24.0, y + 2.0), Vec2::splat(24.0));
            x = button.left() - 6.0;
            if widgets::icon_button(
                ui,
                button,
                ("keybindings-action", icon),
                icon,
                14.0,
                theme::muted_foreground(),
                tip,
            )
            .clicked()
            {
                match *icon {
                    "plus" => {
                        self.new_keybinding =
                            Some(crate::ui::keybindings::KeybindingEdit::new_binding())
                    }
                    "search" => {
                        self.keybinding_search = Some(String::new());
                        self.keybinding_search_focus = true;
                    }
                    _ => self.notify(
                        crate::ui::toasts::Kind::Info,
                        format!("{tip} is not implemented yet"),
                    ),
                }
            }
        }
        if searching {
            // `ExpandableHeaderSearch` open: an input group, w-44, under the title where the line
            // has no room for it.
            let title_right = left + 16.0 + title_width;
            let group = if x - 176.0 < title_right + 8.0 {
                y += 32.0;
                Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, 28.0))
            } else {
                Rect::from_min_size(Pos2::new(x - 176.0, y), Vec2::new(176.0, 28.0))
            };
            ui.painter().rect(
                group,
                CornerRadius::same(8),
                theme::control_surface(),
                Stroke::new(1.0, theme::input()),
                StrokeKind::Inside,
            );
            theme::paint_icon(
                ui,
                "search",
                Rect::from_min_size(
                    Pos2::new(group.left() + 10.0, group.center().y - 6.0),
                    Vec2::splat(12.0),
                ),
                12.0,
                theme::foreground(),
            );
            let field = Rect::from_min_max(
                Pos2::new(group.left() + 28.0, group.top() + 4.0),
                Pos2::new(group.right() - 8.0, group.bottom() - 4.0),
            );
            let mut query = self.keybinding_search.take().unwrap_or_default();
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
            let response = child.add(
                egui::TextEdit::singleline(&mut query)
                    .id(egui::Id::new("keybinding-search"))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(font(14.0, Weight::Regular))
                    .text_color(theme::foreground())
                    .vertical_align(egui::Align::Center)
                    .hint_text(
                        egui::RichText::new("Search keybindings")
                            .font(font(14.0, Weight::Regular))
                            .color(theme::muted_foreground()),
                    )
                    .desired_width(field.width()),
            );
            widgets::name_field(&response, "Search keybindings");
            if !response.has_focus()
                && !response.lost_focus()
                && query.is_empty()
                && self.keybinding_search_focus
            {
                response.request_focus();
            }
            self.keybinding_search_focus = false;
            let escape = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            // Blurring an empty search, or Escape, closes it.
            self.keybinding_search = if escape || (response.lost_focus() && query.is_empty()) {
                None
            } else {
                Some(query)
            };
            y += 28.0 + 10.0;
        } else {
            let bound = rows.iter().filter(|row| !row.key.is_empty()).count();
            let count = format!("{} bindings", bound + usize::from(adding));
            let count_width = widgets::text_width(ui, &count, font(11.0, Weight::Regular));
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x - count_width, y), Pos2::new(x, y + 28.0)),
                &count,
                font(11.0, Weight::Regular),
                theme::muted_foreground(),
            );
            y += 28.0 + 10.0;
        }

        let offset = usize::from(adding);
        let room = width - 2.0 - 2.0 * ROW_PAD_X;
        let new_lines = new_binding_lines(ui, room);
        let new_height = match new_lines {
            1 => 71.0,
            2 => 80.0,
            lines => 80.0 + f32::from(lines - 2) * NEW_BINDING_LINE,
        };
        let body = match (adding, rows.len()) {
            (true, others) => new_height + others as f32 * 72.0,
            (false, 0) => 116.0,
            (false, all) => all as f32 * 72.0 - 1.0,
        };
        let card = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, body + 2.0));
        ui.painter().rect(
            card,
            CornerRadius::same(14),
            card_fill(),
            Stroke::new(1.0, card_border()),
            StrokeKind::Inside,
        );
        let mut top = card.top() + 1.0;
        if rows.is_empty() && !adding {
            let message = "No keybindings match your search.";
            let width = widgets::text_width(ui, message, font(14.0, Weight::Regular));
            widgets::text_in(
                ui,
                Rect::from_center_size(card.center(), Vec2::new(width + 1.0, 20.0)),
                message,
                font(14.0, Weight::Regular),
                theme::muted_foreground(),
            );
        }
        if adding {
            // `NewKeybindingSettingsRow`: `bg-muted/15`, shaped like the rows.
            let row = Rect::from_min_size(
                Pos2::new(card.left() + 1.0, top),
                Vec2::new(width - 2.0, new_height),
            );
            top += new_height;
            ui.painter().rect(
                row,
                CornerRadius {
                    nw: 13,
                    ne: 13,
                    sw: 0,
                    se: 0,
                },
                theme::alpha(theme::muted(), 0.15),
                Stroke::NONE,
                StrokeKind::Inside,
            );
            let text_left = row.left() + ROW_PAD_X;
            let (title_y, center_y) = if new_lines == 1 {
                (row.center().y, row.center().y)
            } else {
                (
                    row.top() + ROW_PAD_Y + 10.0,
                    row.bottom() - ROW_PAD_Y - 14.0,
                )
            };
            widgets::text_in(
                ui,
                Rect::from_min_size(Pos2::new(text_left, title_y - 10.0), Vec2::new(300.0, 20.0)),
                "New keybinding",
                font(14.0, Weight::Medium),
                theme::foreground(),
            );
            let right = row.right() - ROW_PAD_X;
            self.new_keybinding_control(ui, &all_rows, right, center_y, new_lines);
        }
        let mut anchored = std::collections::HashSet::new();
        for (index, kb) in rows.iter().enumerate() {
            let index = index + offset;
            let command = &kb.command;
            let height = if index == 0 { 71.0 } else { 72.0 };
            let row = Rect::from_min_size(
                Pos2::new(card.left() + 1.0, top),
                Vec2::new(width - 2.0, height),
            );
            top += height;
            // Settings search lands on the first row of a command, on the screen or not.
            if self.settings_target.is_some() && anchored.insert(command.clone()) {
                self.settings_target_row(ui, &format!("keybinding-{command}"), row);
            }
            // One more on each side of what shows, for the keyboard to go on to, and the last,
            // which it goes to from the first.
            let next = row.expand2(Vec2::new(0.0, height));
            if !ui.is_rect_visible(next) && index + 1 < rows.len() + offset {
                continue;
            }
            let center_y = row.top() + (if index == 0 { 0.0 } else { 1.0 }) + 36.0
                - if index == 0 { 0.5 } else { 0.0 };
            if index > 0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(row.min, Vec2::new(row.width(), 1.0)),
                    0.0,
                    row_divider(),
                );
            }
            let text_left = row.left() + ROW_PAD_X;
            let label = command_label(command);
            // `KeybindingSourceBadge`: an outline `sm` badge.
            let source = kb.custom.then(|| {
                if command.starts_with("script.") {
                    "Project"
                } else {
                    "Custom"
                }
            });
            let source_width = source.map_or(0.0, |source| {
                (widgets::text_width(ui, source, font(10.0, Weight::Medium)) + 8.0).ceil()
            });
            let badge_room = if kb.custom { 8.0 + source_width } else { 0.0 };
            // Both lines of a row whose keys go under its title fit in the height of every row:
            // the list places the rows that are not on the screen without measuring them.
            let title_width = widgets::text_width(ui, &label, font(14.0, Weight::Medium));
            let taken = title_width + badge_room + 16.0 + self.keybinding_width(ui, kb);
            let (title_y, keys_y) = if taken > room {
                (center_y - 16.0, center_y + 12.0)
            } else {
                (center_y, center_y)
            };
            let title_width = told(
                ui,
                Rect::from_min_size(
                    Pos2::new(text_left, title_y - 10.0),
                    Vec2::new((room - badge_room).min(600.0), 20.0),
                ),
                ui.id().with(("keybinding-title", &kb.id)),
                &label,
                font(14.0, Weight::Medium),
                theme::foreground(),
                None,
            );
            if let Some(label) = source {
                let badge = Rect::from_min_size(
                    Pos2::new(text_left + title_width + 8.0, title_y - 8.0),
                    Vec2::new(source_width, 16.0),
                );
                ui.painter().rect(
                    badge,
                    CornerRadius::same(4),
                    theme::control_surface(),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(badge.left() + 4.0, badge.top()), badge.max),
                    label,
                    font(10.0, Weight::Medium),
                    theme::foreground(),
                );
            }
            // Keys: `KbdGroup` chips inside a 28px ghost button.
            let right = row.right() - ROW_PAD_X;
            self.keybinding_control(ui, row, kb, right, keys_y);
        }
        card.bottom()
    }
}

/// A settings `Switch` ending at `right`, called `name`; returns whether it was clicked.
pub(crate) fn switch(ui: &Ui, right: f32, center_y: f32, on: bool, id: &str, name: &str) -> bool {
    switch_response(ui, right, center_y, on, id, name).clicked()
}

/// The same switch, for who asks more of it than its click.
pub(crate) fn switch_response(
    ui: &Ui,
    right: f32,
    center_y: f32,
    on: bool,
    id: &str,
    name: &str,
) -> Response {
    let track = Rect::from_min_size(
        Pos2::new(right - 30.0, center_y - 9.0),
        Vec2::new(30.0, 18.0),
    );
    let response = ui.interact(track, ui.id().with(("settings-switch", id)), Sense::click());
    widgets::name_switch(&response, on, name);
    ui.painter().rect_filled(
        track,
        CornerRadius::same(9),
        if on {
            theme::primary()
        } else {
            theme::overlay(0.08)
        },
    );
    let thumb_x = if on {
        track.left() + 14.0
    } else {
        track.left() + 2.0
    };
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(thumb_x, track.top() + 2.0), Vec2::splat(14.0)),
        CornerRadius::same(7),
        theme::background(),
    );
    response
}

/// The `NumberField size="sm"` group of `RetentionControl`: decrement
/// (34), the day count (`px-[9px]`, tabular), "days" (`pr-2`), increment.
fn retention_width(ui: &Ui, text: &str) -> f32 {
    2.0 + 34.0
        + 18.0
        + widgets::tabular_width(ui, text, font(14.0, Weight::Regular)).max(7.0)
        + widgets::text_width(ui, "days", font(12.0, Weight::Regular))
        + 8.0
        + 34.0
}

/// The outline of a rounded rectangle, clockwise from the top-left arc.
fn rounded_rect_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    let corners = [
        (
            Pos2::new(rect.left() + radius, rect.top() + radius),
            180.0f32,
        ),
        (Pos2::new(rect.right() - radius, rect.top() + radius), 270.0),
        (
            Pos2::new(rect.right() - radius, rect.bottom() - radius),
            0.0,
        ),
        (
            Pos2::new(rect.left() + radius, rect.bottom() - radius),
            90.0,
        ),
    ];
    let mut points = Vec::new();
    for (center, start) in corners {
        for step in 0..=6 {
            let angle = (start + step as f32 * 15.0).to_radians();
            points.push(center + Vec2::new(angle.cos(), angle.sin()) * radius);
        }
    }
    points
}

#[cfg(test)]
mod width_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_client_settings_override_defaults_and_drop_unknown_keys() {
        let path =
            std::env::temp_dir().join(format!("t3-client-settings-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{"diffLayout":"split","bogus":1,"plutoMode":"chat"}"#,
        )
        .unwrap();
        let settings = load_client_settings(Some(&path));
        std::fs::remove_file(&path).ok();
        assert_eq!(settings["diffLayout"], "split");
        // Pluto's Code | Chat mode comes back too.
        assert_eq!(settings["plutoMode"], "chat");
        assert_eq!(settings["confirmThreadDelete"], true);
        assert!(settings.get("bogus").is_none());
        assert_eq!(load_client_settings(None), default_client_settings());
    }

    /// What a setting is until it is chosen is looked up at every frame.
    #[test]
    fn a_frame_builds_no_defaults() {
        use crate::ui::settings_parts::testing::Client;
        let size = Vec2::new(1440.0, 900.0);
        let mut client = Client::new("", size, Some(&[]));
        let unset = |client: &mut Client| client.app().client_setting("readAloud");
        assert_eq!(unset(&mut client), Value::Null);
        assert_eq!(client.app().client_setting("fontSizeCode"), 13);
        for (page, (name, _)) in PAGES.iter().enumerate() {
            client.open(page);
            let before = DEFAULTS_BUILT.get();
            client.steps(5);
            unset(&mut client);
            assert_eq!(DEFAULTS_BUILT.get(), before, "{name}");
        }
    }

    #[test]
    fn plan_mode_and_the_context_meter_are_behavior_rows_found_by_search() {
        use crate::app::{App, Options};
        let harness = egui_kittest::Harness::builder().build_eframe(|cc| {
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
        let behavior = harness
            .state()
            .general_sections()
            .into_iter()
            .find(|section| section.title == "Behavior")
            .unwrap();
        for (query, row) in [
            ("plan mode", "plan-mode"),
            ("context window", "context-window-indicator"),
        ] {
            assert!(behavior.rows.iter().any(|r| r.id == row));
            let found = crate::ui::settings_search::search(query, false);
            assert!(found.iter().any(|f| f.page == 0 && f.target == row));
        }
    }
}

/// `formatBytes`: binary units, two significant decimals below 10.
pub(crate) fn format_bytes(value: f64) -> String {
    if value < 1024.0 {
        return format!("{} B", value.round());
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut next = value;
    let mut unit = 0;
    next /= 1024.0;
    while next >= 1024.0 && unit < units.len() - 1 {
        next /= 1024.0;
        unit += 1;
    }
    let decimals = if next >= 100.0 {
        0
    } else if next >= 10.0 {
        1
    } else {
        2
    };
    format!("{next:.decimals$} {}", units[unit])
}

#[cfg(test)]
mod bytes_tests {
    #[test]
    fn bytes_read_in_binary_units() {
        assert_eq!(super::format_bytes(512.0), "512 B");
        assert_eq!(super::format_bytes(1536.0), "1.50 KB");
        assert_eq!(super::format_bytes(250.0 * 1024.0 * 1024.0), "250 MB");
    }
}
