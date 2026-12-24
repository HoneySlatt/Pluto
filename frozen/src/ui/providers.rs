//! The Providers settings page (`ProviderSettingsPanel.tsx`,
//! `ProviderInstanceCard.tsx`, `ProviderSettingsForm.tsx`,
//! `ProviderModelsSection.tsx`, `providerStatus.ts`, `providerDriverMeta.ts`).
//!
//! Ported: the provider instance list (status, version, update marker,
//! enable switch), the selected instance's editor (display name with the
//! redacted account, usage access, the sign-in and the dedicated API key of
//! `setup`, the driver's runtime fields, environment variables, models with
//! favorites, visibility and ordering) and adding or deleting an instance.
//! Edits are saved as `server.updateSettings` patches like upstream's
//! `buildProviderInstanceUpdatePatch` (without resetting the legacy
//! `providers` mirror), and taken back when they are refused (`saving`);
//! model preferences are client settings.
//!
//! An instance of a driver without a form here, one of a later server or the
//! one T3 retired (`retired`), is listed and kept as it is.
//!
//! Not ported: installing or updating a provider's program, and the ChatGPT
//! accounts Codex keeps itself.
//! Credential fields (`control: "password"`) are write-only where
//! `driver_secrets` lists them (Z Code's API key): the server sends only a
//! redaction, and a typed value is saved, then dropped. The others (the
//! Antigravity API key, the OpenCode server password) are not editable here.
//! None is ever read or shown.
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, Galley, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::usage_access::{DEFAULT_DISABLED_DRIVERS, saved_instance};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{RETIRED_DRIVER, is_retired};
use crate::theme::{self, Weight, font};
use crate::ui::accent_picker::{self, AccentPicker, PickerEvent};
use crate::ui::custom_model_editor::{CustomModelEditor, EditorEvent};
use crate::ui::settings::{
    Control, Flow, Row, RowAction, Store, card_border, card_fill, number_or_text_field,
    row_divider, row_height, split, switch,
};
use crate::ui::settings_parts::{follow_keyboard, told};
use crate::ui::settings_scope::Sentence;
use crate::ui::widgets;

pub(crate) mod add_instance;
mod environment;
#[cfg(test)]
mod page_tests;
mod retired;
mod saving;
mod setup;
mod sign_in;
#[cfg(test)]
pub(crate) mod testing;
mod text_generators;
pub(crate) use add_instance::AddInstance;
pub(crate) use environment::EnvDraft;
pub(crate) use saving::ProviderSaves;
pub(crate) use sign_in::{ProviderSignIn, SIGN_OUT_COMMAND};
pub(crate) use text_generators::{GENERATOR_ROW, TEXT_GENERATORS, TextGenerators};

/// `@min-[48rem]/providers:grid`: under it the list stands above the editor.
const SIDE_BY_SIDE: f32 = 768.0;
/// `providerCardHeightClassName`: the list and editor share a fixed height.
const CARD_HEIGHT: f32 = 704.0;
/// `grid-cols-[17rem_…]`.
const LIST_WIDTH: f32 = 272.0;
const FIELD_WIDTH: f32 = 224.0;
/// The narrowest line that holds the field of a new model and its buttons, and what a second line
/// takes.
const NEW_MODEL: f32 = 320.0;
const NEW_MODEL_LINE: f32 = 36.0;
const ACCENT_DEFAULT: Color32 = Color32::from_rgb(37, 99, 235); // blue-600

/// A select field of a driver's settings schema (`control: "select"`): key,
/// title, description, options as (value, label), and its decoding default.
type SelectField = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

fn driver_selects(driver: &str) -> &'static [SelectField] {
    match driver {
        "zcode" => &[(
            "platform",
            "Platform",
            "Where your GLM Coding Plan is: Z.ai, or BigModel in mainland China.",
            &[("zai", "Z.ai"), ("bigmodel", "BigModel")],
            "zai",
        )],
        "ollama" => &[
            (
                "contextLength",
                "Context length",
                "Tokens of conversation each model keeps, capped at the model's own limit. Longer contexts take more GPU memory.",
                &[
                    ("8192", "8K"),
                    ("16384", "16K"),
                    ("32768", "32K"),
                    ("65536", "64K"),
                    ("131072", "128K"),
                ],
                "32768",
            ),
            (
                "webSearch",
                "Web search",
                "Where local models search the web: a SearXNG instance, or Brave's Search API with a key.",
                &[
                    ("searxng", "SearXNG"),
                    ("brave", "Brave Search API"),
                    ("off", "Off"),
                ],
                "searxng",
            ),
            (
                "codeAgent",
                "Code projects",
                "Run local models in code projects through OpenCode, which reads and edits files and runs commands with approvals.",
                &[("off", "Off"), ("opencode", "OpenCode")],
                "off",
            ),
        ],
        _ => &[],
    }
}

/// A password field of a driver's settings schema (`control: "password"`):
/// key, title, description, placeholder. The server stores it apart and
/// sends only a redaction, so the client writes it and never reads it.
fn driver_secrets(driver: &str) -> &'static [Field] {
    match driver {
        "zcode" => &[(
            "apiKey",
            "API key",
            "GLM Coding Plan API key. Stored separately on the host.",
            "Required",
        )],
        "ollama" => &[(
            "braveApiKey",
            "Brave Search API key",
            "Key from api-dashboard.search.brave.com. Stored separately on the host.",
            "For Brave Search",
        )],
        _ => &[],
    }
}

/// `PROVIDER_CLIENT_DEFINITIONS`: driver, label, mark, early-access badge.
const DRIVERS: [(&str, &str, &str, Option<&str>); 10] = [
    ("codex", "Codex", "openai", None),
    ("claudeAgent", "Claude", "claude", None),
    // T3's own name for its `cursor` driver, which runs Grok (ADR-0088).
    ("cursor", "Grok Build", "provider-cursor", None),
    ("opencode", "OpenCode", "opencode", None),
    ("antigravity", "Antigravity", "provider-antigravity", None),
    // Pluto's own drivers (packages/provider-kimi-code, provider-mistral-vibe,
    // provider-zcode).
    ("kimiCode", "Kimi Code", "provider-kimi-dark", Some("Beta")),
    (
        "deepseekHarness",
        "DeepSeek Harness",
        "provider-deepseek",
        Some("Preview"),
    ),
    (
        "mistralVibe",
        "Mistral Vibe",
        "provider-mistral-vibe",
        Some("Beta"),
    ),
    ("zcode", "Z Code", "provider-zcode", Some("Beta")),
    // packages/provider-ollama: local models, chats only for now.
    ("ollama", "Ollama", "provider-ollama", Some("Beta")),
];

/// One runtime field of a driver's settings schema: key, title,
/// description, placeholder. Password fields are `driver_secrets`.
type Field = (&'static str, &'static str, &'static str, &'static str);

fn driver_fields(driver: &str) -> &'static [Field] {
    match driver {
        "codex" => &[
            (
                "binaryPath",
                "Binary path",
                "Path to the Codex binary used by this instance.",
                "codex",
            ),
            (
                "homePath",
                "CODEX_HOME path",
                "Custom Codex home and config directory.",
                "~/.codex",
            ),
            (
                "shadowHomePath",
                "Shadow home path",
                "Account-specific Codex home. Keeps auth.json separate while sharing state from CODEX_HOME.",
                "~/.codex-t3/personal",
            ),
            (
                "launchArgs",
                "Launch arguments",
                "Additional CLI arguments passed to codex app-server on session start.",
                "",
            ),
        ],
        "claudeAgent" => &[
            (
                "binaryPath",
                "Binary path",
                "Path to the Claude binary used by this instance.",
                "claude",
            ),
            (
                "homePath",
                "CLAUDE_CONFIG_DIR path",
                "Custom Claude home and config directory. Keeps .claude.json and .claude separate.",
                "~/.claude",
            ),
            (
                "autoCompactWindow",
                "Auto-compact after",
                "Compact after 100,000 to 1,000,000 tokens. Leave empty to use Claude's default.",
                "e.g. 300000",
            ),
            (
                "launchArgs",
                "Launch arguments",
                "Additional CLI arguments passed on session start.",
                "e.g. --chrome",
            ),
        ],
        "opencode" => &[
            (
                "binaryPath",
                "Binary path",
                "Path to the OpenCode binary.",
                "opencode",
            ),
            (
                "serverUrl",
                "Server URL",
                "Leave blank to let Pluto spawn the server when needed.",
                "http://127.0.0.1:4096",
            ),
        ],
        "antigravity" => &[
            (
                "gcpProject",
                "GCP project",
                "Required for Gemini Enterprise. Agent Platform uses it when no API key is set.",
                "my-project-id",
            ),
            (
                "gcpLocation",
                "GCP location",
                "Region for Gemini Enterprise or Agent Platform.",
                "us-central1",
            ),
            (
                "binaryPath",
                "Binary path",
                "Custom ACP executable. Leave empty to select automatically.",
                "Automatic",
            ),
        ],
        "kimiCode" => &[(
            "binaryPath",
            "Binary path",
            "Path to the Kimi Code binary on this environment. Sign in by running kimi and /login on that host.",
            "kimi",
        )],
        "deepseekHarness" => &[(
            "binaryPath",
            "Binary path",
            "Path to the DeepSeek Harness binary on this environment. Sign in once in that instance's Harness home before the first turn.",
            "dsh",
        )],
        "mistralVibe" => &[(
            "binaryPath",
            "Binary path",
            "Path to Mistral Vibe's vibe-app-server on this environment. It ships with the vibe CLI.",
            "vibe-app-server",
        )],
        "zcode" => &[(
            "binaryPath",
            "Binary path",
            "Path to the Z Code desktop app on this environment. Pluto runs the agent it bundles.",
            "zcode",
        )],
        "ollama" => &[
            (
                "baseUrl",
                "Server URL",
                "Address of the Ollama server, as seen from this environment.",
                "http://127.0.0.1:11434",
            ),
            (
                "searxngUrl",
                "SearXNG URL",
                "Address of the SearXNG instance, with its JSON format turned on.",
                "http://127.0.0.1:8888",
            ),
        ],
        _ => &[],
    }
}

fn driver_meta(
    driver: &str,
) -> Option<&'static (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
)> {
    DRIVERS.iter().find(|d| d.0 == driver)
}

/// A provider instance as the page shows it (`InstanceRow`).
#[derive(Clone)]
struct InstanceRow {
    id: String,
    driver: String,
    /// `ProviderInstanceConfig`: driver, enabled, displayName, accentColor, config.
    instance: Value,
}

impl InstanceRow {
    /// `resolveReportedProviderEnabled`: an explicit false on the envelope
    /// or the config wins, then the envelope, the config, and the driver's
    /// default. The retired driver is on only where the server, as `live`
    /// tells, still runs it.
    fn enabled(&self, live: Option<&Value>) -> bool {
        let envelope = self.instance["enabled"].as_bool();
        let config = self.instance["config"]["enabled"].as_bool();
        if envelope == Some(false) || config == Some(false) {
            return false;
        }
        if self.driver == RETIRED_DRIVER {
            return live.is_some_and(|provider| !is_retired(provider));
        }
        envelope
            .or(config)
            .unwrap_or(!DEFAULT_DISABLED_DRIVERS.contains(&self.driver.as_str()))
    }

    fn display_name(&self) -> String {
        self.instance["displayName"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                driver_meta(&self.driver)
                    .map_or_else(|| crate::ui::usage::driver_label(&self.driver), |d| d.1)
                    .to_owned()
            })
    }
}

/// `getProviderVersionLabel`.
fn version_label(version: Option<&str>) -> Option<String> {
    let version = version.filter(|v| !v.is_empty())?;
    // Antigravity's build: a date of eight digits, then a build and a release candidate.
    if let Some(rest) = version.strip_prefix("agy_acp_server_")
        && let Some(date) = rest
            .get(..8)
            .filter(|date| date.bytes().all(|byte| byte.is_ascii_digit()))
    {
        let candidate = rest.split('_').nth(2);
        return Some(format!(
            "{}-{}-{}{}",
            &date[..4],
            &date[4..6],
            &date[6..8],
            candidate.map(|c| format!(" {c}")).unwrap_or_default()
        ));
    }
    Some(if version.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{version}")
    } else {
        version.to_owned()
    })
}

/// `getProviderSummary`: the status headline (and its detail).
fn summary(provider: Option<&Value>, enabled: bool) -> (String, Option<String>) {
    let message = |p: &Value| p["message"].as_str().map(str::to_owned);
    if !enabled {
        return ("Disabled".into(), None);
    }
    let Some(p) = provider else {
        return (
            "Checking provider status".into(),
            Some(
                "Waiting for the server to report installation and authentication details.".into(),
            ),
        );
    };
    if p["enabled"] == false || p["status"] == "disabled" {
        return ("Disabled".into(), message(p));
    }
    if p["installed"] == false {
        return (
            "Not found".into(),
            message(p).or(Some("CLI not detected on PATH.".into())),
        );
    }
    if p["auth"]["status"] == "unauthenticated" {
        return ("Not authenticated".into(), message(p));
    }
    if p["status"] == "warning" {
        return ("Needs attention".into(), message(p));
    }
    if p["status"] == "error" {
        return ("Unavailable".into(), message(p));
    }
    if p["auth"]["status"] == "authenticated" {
        let label = p["auth"]["label"].as_str().or(p["auth"]["type"].as_str());
        return (
            label.map_or("Authenticated".into(), |l| format!("Authenticated · {l}")),
            message(p),
        );
    }
    ("Available".into(), message(p))
}

/// The label of the button that opens the field of a new model.
const ADD_MODEL: &str = "Add custom model";

/// `editorStatusNode`: "Authenticated as <account> · <plan>", or the status headline, wrapped like
/// `flex-wrap gap-x-1.5`. Its words and its account stand from its corner.
struct StatusLine {
    words: Vec<(Vec2, Arc<Galley>)>,
    account: Option<(Vec2, String)>,
    room: f32,
    /// The account alone is longer than a line.
    overflows: bool,
    height: f32,
}

impl StatusLine {
    fn of(ui: &Ui, row: &InstanceRow, live: Option<&Value>, room: f32) -> Self {
        let words = |text: &str| {
            let small = font(12.0, Weight::Regular);
            widgets::galley(ui, text, small, theme::muted_foreground(), 16.0, room)
        };
        let enabled = row.enabled(live);
        let email = live
            .and_then(|p| p["auth"]["email"].as_str())
            .map(str::trim)
            .filter(|e| !e.is_empty());
        let authenticated = enabled && live.is_some_and(|p| p["auth"]["status"] == "authenticated");
        let (true, Some(email)) = (authenticated, email) else {
            let headline = words(&summary(live, enabled).0);
            let height = headline.size().y + 1.0;
            return Self {
                words: vec![(Vec2::ZERO, headline)],
                account: None,
                room,
                overflows: false,
                height,
            };
        };
        let mut flow = Flow::new(Pos2::ZERO, room, 17.0);
        let mut place = |width: f32| flow.place(width, 6.0).to_vec2();
        let lead = words("Authenticated as");
        let mut placed = vec![(place(lead.size().x), lead)];
        let shown = crate::ui::source_control::redacted_placeholder(email);
        let shown = widgets::text_width(ui, &shown, theme::mono(11.0));
        let account = Some((place(shown), email.to_owned()));
        let plan = live.and_then(|p| p["auth"]["label"].as_str().or(p["auth"]["type"].as_str()));
        if let Some(plan) = plan {
            let plan = words(&format!("· {plan}"));
            placed.push((place(plan.size().x), plan));
        }
        Self {
            words: placed,
            account,
            room,
            overflows: shown > room,
            height: flow.top() + 17.0,
        }
    }
}

/// Where the names of the models start in their rows (`grid-cols-[1.5rem_…] gap-2`), and what
/// their switch and their buttons take at the end: 26px, then a column at least 5.5rem wide.
const MODEL_NAME: f32 = 32.0;
const MODEL_ACTIONS: f32 = 26.0 + 8.0 + 88.0 + 8.0;
/// Where they leave less than this to the words, they go under them.
const MODEL_WORDS: f32 = 120.0;

/// What a model's row says, from the row's corner: its name, its slug, whether it is a custom one
/// and what it can do, on one line, or one under the other where they do not fit.
struct ModelText {
    words: Vec<(Vec2, Arc<Galley>)>,
    /// The middle of the words, and of the switch and the buttons.
    middle: f32,
    actions: f32,
    height: f32,
}

impl ModelText {
    /// The row is `width` wide, its switch and its buttons included.
    fn of(ui: &Ui, model: &Value, width: f32) -> Self {
        let slug = model["slug"].as_str().unwrap_or_default();
        let name = model["name"].as_str().unwrap_or(slug);
        let beside = width - MODEL_ACTIONS - MODEL_NAME;
        let under = beside < MODEL_WORDS;
        let room = if under { width - MODEL_NAME } else { beside };
        let small = font(11.0, Weight::Regular);
        let words = |text: &str, font, line: f32, room: f32| {
            widgets::galley(ui, text, font, Color32::PLACEHOLDER, line, room)
        };
        let named = |room| words(name, font(12.0, Weight::Regular), 16.0, room);
        let after = |room| {
            let slug = (name != slug).then(|| words(slug, theme::mono(11.0), 16.0, room));
            let custom = model["isCustom"] == true;
            let custom = custom.then(|| words("custom", small.clone(), 16.0, room));
            slug.into_iter().chain(custom).collect::<Vec<_>>()
        };
        let abilities = capabilities(model);
        let able = |line, room| {
            (!abilities.is_empty()).then(|| words(&abilities, small.clone(), line, room))
        };

        let whole = f32::INFINITY;
        let (name_line, rest, abilities_line) = (named(whole), after(whole), able(14.0, whole));
        let taken = name_line.size().x
            + rest.iter().map(|part| 8.0 + part.size().x).sum::<f32>()
            + abilities_line.as_ref().map_or(0.0, |a| 4.0 + a.size().x);
        let mut placed = Vec::new();
        if taken <= beside {
            let mut at = Vec2::new(MODEL_NAME, 14.0 - 8.0);
            for part in std::iter::once(name_line).chain(rest) {
                let next = part.size().x + 8.0;
                placed.push((at, part));
                at.x += next;
            }
            if let Some(abilities) = abilities_line {
                let left = MODEL_NAME + room - abilities.size().x;
                placed.push((Vec2::new(left, 14.0 - 7.0), abilities));
            }
            return Self {
                words: placed,
                middle: 14.0,
                actions: 14.0,
                height: 28.0,
            };
        }
        let mut top = 6.0;
        let parts = std::iter::once(named(room)).chain(after(room));
        for part in parts.chain(able(16.0, room)) {
            let next = part.size().y;
            placed.push((Vec2::new(MODEL_NAME, top), part));
            top += next;
        }
        let middle = (top + 6.0) / 2.0;
        // The buttons are 20px high.
        Self {
            words: placed,
            middle,
            actions: if under { top + 4.0 + 10.0 } else { middle },
            height: top + 6.0 + if under { 4.0 + 20.0 } else { 0.0 },
        }
    }
}

/// `describeModelCapabilities`.
fn capabilities(model: &Value) -> String {
    let descriptors: Vec<&Value> = model["capabilities"]["optionDescriptors"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    let mut labels = Vec::new();
    let fast = descriptors.iter().any(|d| {
        d["id"] == "fastMode"
            || (d["id"] == "serviceTier"
                && d["type"] == "select"
                && d["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|o| o["id"] == "fast" || o["label"] == "Fast"))
    });
    if fast {
        labels.push("Fast mode");
    }
    if descriptors.iter().any(|d| d["id"] == "thinking") {
        labels.push("Thinking");
    }
    if descriptors.iter().any(|d| {
        d["type"] == "select"
            && matches!(
                d["id"].as_str(),
                Some("reasoningEffort" | "effort" | "reasoning" | "variant")
            )
    }) {
        labels.push("Reasoning");
    }
    labels.join(" · ")
}

/// A model row's display group: favorites, then visible, then hidden.
#[derive(Clone, Copy, PartialEq)]
enum Group {
    Favorite,
    Visible,
    Hidden,
}

/// `groupModelsForDisplay` over `sortModelsForProviderInstance`.
fn ordered_models(
    models: &[Value],
    favorites: &[String],
    hidden: &[String],
    order: &[String],
) -> Vec<(Value, Group)> {
    let slug = |m: &Value| m["slug"].as_str().unwrap_or_default().to_owned();
    let custom = |m: &Value| m["isCustom"] == true;
    let mut indexed: Vec<(usize, &Value)> = models.iter().enumerate().collect();
    indexed.sort_by_key(|(index, m)| {
        let s = slug(m);
        (
            !favorites.contains(&s),
            order.iter().position(|o| *o == s).unwrap_or(usize::MAX),
            *index,
        )
    });
    let group = |m: &Value| {
        let s = slug(m);
        if favorites.contains(&s) {
            Group::Favorite
        } else if !custom(m) && hidden.contains(&s) {
            Group::Hidden
        } else {
            Group::Visible
        }
    };
    let mut out = Vec::new();
    for wanted in [Group::Favorite, Group::Visible, Group::Hidden] {
        for (_, m) in &indexed {
            if group(m) == wanted {
                out.push(((*m).clone(), wanted));
            }
        }
    }
    out
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// Section title (`SettingsSection`): 14px at 70%, 28px tall.
fn section_title(ui: &Ui, pos: Pos2, text: &str) {
    section_title_in(ui, pos, 600.0, text);
}

fn section_title_in(ui: &Ui, pos: Pos2, room: f32, text: &str) {
    let place = Rect::from_min_size(pos, Vec2::new(room, 28.0));
    let color = theme::alpha(theme::foreground(), 0.7);
    let id = ui.id().with(("section-title", text));
    told(
        ui,
        place,
        id,
        text,
        font(14.0, Weight::Regular),
        color,
        None,
    );
}

fn paint_card(ui: &Ui, rect: Rect) {
    ui.painter().add(card_shape(rect));
}

/// The card alone, for one painted once its content gave its height.
fn card_shape(rect: Rect) -> egui::epaint::RectShape {
    let stroke = Stroke::new(1.0, card_border());
    let radius = CornerRadius::same(14);
    egui::epaint::RectShape::new(rect, radius, card_fill(), stroke, StrokeKind::Inside)
}

/// `readCustomModelEntries`: slugs (strings or `{slug, name}`), first
/// occurrence wins; returns (slug, name).
fn custom_model_entries(value: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for raw in value.as_array().into_iter().flatten() {
        let slug = raw
            .as_str()
            .or(raw["slug"].as_str())
            .map(str::trim)
            .unwrap_or_default();
        if slug.is_empty() || out.iter().any(|(s, _)| s == slug) {
            continue;
        }
        let name = raw["name"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(slug);
        out.push((slug.to_owned(), name.to_owned()));
    }
    out
}

/// `Button size="sm"`: outline (Add) or ghost (Cancel); returns whether clicked.
fn ghost_outline_button(ui: &Ui, rect: Rect, id: &str, label: &str, outline: bool) -> bool {
    let response = ui.interact(rect, ui.id().with(("small-button", id)), Sense::click());
    widgets::name_button(&response, label);
    if outline {
        ui.painter().rect(
            rect,
            CornerRadius::same(8),
            if response.hovered() {
                theme::overlay(0.06)
            } else {
                theme::control_surface()
            },
            Stroke::new(1.0, theme::input()),
            StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::accent());
    }
    let width = widgets::text_width(ui, label, font(14.0, Weight::Medium));
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(rect.center().x - width / 2.0, rect.top()),
            rect.max,
        ),
        label,
        font(14.0, Weight::Medium),
        theme::foreground(),
    );
    response.clicked()
}

/// `Button size="xs" variant="ghost-muted"`, its icon 12 or 14 wide; returns whether clicked.
fn ghost_button(ui: &Ui, rect: Rect, id: &str, icon: Option<(&str, f32)>, label: &str) -> bool {
    let response = ui.interact(rect, ui.id().with(("ghost", id)), Sense::click());
    widgets::name_button(&response, label);
    let color = if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::accent());
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    // `px-[7px]` inside a 1px border.
    let mut x = rect.left() + 8.0;
    if let Some((icon, size)) = icon {
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(
                Pos2::new(rect.left() + 6.0, rect.center().y - size / 2.0),
                Vec2::splat(size),
            ),
            size,
            color,
        );
        x = rect.left() + 8.0 + size;
    }
    widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(x, rect.top()), rect.max),
        label,
        font(12.0, Weight::Medium),
        color,
    );
    response.clicked()
}

impl App {
    /// The provider instances (`EnvironmentProviderSettings`): each known
    /// driver's default slot (an explicit `providerInstances` entry, one
    /// synthesized from the legacy `providers` blob, or, for Codex and
    /// Claude, which run unconfigured, the driver's default config), its
    /// custom instances, then instances of drivers this build does not know,
    /// the retired one among them.
    fn provider_rows(&self) -> Vec<InstanceRow> {
        let settings = &self.state.config["settings"];
        let instances = settings["providerInstances"].as_object();
        let mut rows = Vec::new();
        for (driver, ..) in DRIVERS {
            let saved = saved_instance(settings, driver);
            let unconfigured =
                matches!(driver, "codex" | "claudeAgent").then(|| json!({"driver": driver}));
            if let Some(instance) = saved.or(unconfigured) {
                rows.push(InstanceRow {
                    id: driver.into(),
                    driver: driver.into(),
                    instance,
                });
            }
            for (id, instance) in instances.into_iter().flatten() {
                if id != driver && instance["driver"] == driver {
                    rows.push(InstanceRow {
                        id: id.clone(),
                        driver: driver.into(),
                        instance: instance.clone(),
                    });
                }
            }
        }
        for (id, instance) in instances.into_iter().flatten() {
            let driver = instance["driver"].as_str().unwrap_or_default();
            if driver_meta(driver).is_none() {
                rows.push(InstanceRow {
                    id: id.clone(),
                    driver: driver.into(),
                    instance: instance.clone(),
                });
            }
        }
        // An older server that still runs the retired agent may hold its
        // settings where they were before instances.
        let listed = rows.iter().any(|row| row.id == RETIRED_DRIVER);
        let live = self.live_provider(RETIRED_DRIVER);
        if !listed
            && live.is_some_and(|provider| !is_retired(&provider))
            && let Some(instance) = saved_instance(settings, RETIRED_DRIVER)
        {
            rows.push(InstanceRow {
                id: RETIRED_DRIVER.into(),
                driver: RETIRED_DRIVER.into(),
                instance,
            });
        }
        rows
    }

    /// The instance as an edit of it saves it: its entry, or the one made of
    /// the settings it had before instances.
    pub(crate) fn saved_instance(&self, id: &str) -> Option<Value> {
        self.provider_rows()
            .into_iter()
            .find(|row| row.id == id)
            .map(|row| row.instance)
    }

    fn live_provider(&self, id: &str) -> Option<Value> {
        self.providers()
            .iter()
            .find(|p| p["instanceId"] == id)
            .cloned()
    }

    /// Saves one instance (`usePersistEnvironmentProviderInstanceMutation`):
    /// an `upsert` the server applies to its latest settings, so edits made
    /// elsewhere meanwhile stay. So does what was saved since `row` was read:
    /// the click that leaves a field may do something else in the same frame.
    fn save_instance(&mut self, row: &InstanceRow, instance: Value) {
        let mut latest = self.saved_instance(&row.id).unwrap_or_default();
        saving::apply_changes(&mut latest, &row.instance, &instance);
        self.mutate_provider_instance(json!({
            "operation": "upsert",
            "instanceId": row.id,
            "instance": latest,
        }));
    }

    /// `deleteProviderInstance`: the instance's `remove`.
    fn delete_instance(&mut self, id: &str) {
        self.mutate_provider_instance(json!({"operation": "remove", "instanceId": id}));
    }

    fn provider_instances_map(&self) -> serde_json::Map<String, Value> {
        self.state.config["settings"]["providerInstances"]
            .as_object()
            .cloned()
            .unwrap_or_default()
    }

    /// `updateAccentColor`: set when valid, otherwise dropped from the instance.
    fn save_accent_color(&mut self, row: &InstanceRow, value: &str) {
        let mut instance = row.instance.clone();
        if let Some(object) = instance.as_object_mut() {
            match accent_picker::normalize(value) {
                Some(color) => {
                    object.insert("accentColor".into(), json!(color));
                }
                None => {
                    object.remove("accentColor");
                }
            }
        }
        self.save_instance(row, instance);
    }

    /// `updateCustomModels`: the instance config's `customModels`, kept
    /// explicit even when empty.
    fn save_custom_models(&mut self, row: &InstanceRow, models: Vec<Value>) {
        let mut instance = row.instance.clone();
        if !instance["config"].is_object() {
            instance["config"] = json!({});
        }
        instance["config"]["customModels"] = Value::Array(models);
        self.save_instance(row, instance);
    }

    /// The Providers page from `top` (the scope sentence's top); returns the
    /// bottom of its last card.
    pub(crate) fn providers_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        let y = self.providers_scope_sentence(ui, left, top, width);
        let rows = self.provider_rows();
        let selected = self
            .providers_selected
            .clone()
            .filter(|id| rows.iter().any(|r| r.id == *id))
            .or_else(|| rows.first().map(|r| r.id.clone()));

        // Header: "Providers", the last check (refresh) and add.
        section_title(ui, Pos2::new(left + 16.0, y), "Providers");
        let right = left + width - 16.0;
        let add = Rect::from_min_size(Pos2::new(right - 24.0, y + 2.0), Vec2::splat(24.0));
        if widgets::icon_button(
            ui,
            add,
            "add-provider",
            "plus",
            14.0,
            theme::muted_foreground(),
            "Add provider",
        )
        .clicked()
        {
            self.open_add_instance();
        }
        let checked = self
            .providers()
            .iter()
            .filter_map(|p| p["checkedAt"].as_str().map(str::to_owned))
            .max();
        let label = if self.providers_refreshing {
            "Refreshing providers".to_owned()
        } else {
            checked
                .as_deref()
                .map(|at| {
                    let when = crate::ui::settings::relative_time_label(at, self.now);
                    format!("Checked {when}")
                })
                .unwrap_or_else(|| "Not checked yet".into())
        };
        let label_width = widgets::text_width(ui, &label, font(12.0, Weight::Medium));
        let refresh = Rect::from_min_size(
            Pos2::new(add.left() - 8.0 - (label_width + 30.0).round(), y + 2.0),
            Vec2::new((label_width + 30.0).round(), 24.0),
        );
        let icon = Some(("refresh-cw", 14.0));
        if ghost_button(ui, refresh, "refresh-providers", icon, &label)
            && !self.providers_refreshing
        {
            self.providers_refreshing = true;
            self.send_request(
                "providers-refresh".into(),
                "server.refreshProviders",
                json!({}),
            );
        }

        let row = rows
            .iter()
            .find(|r| Some(r.id.as_str()) == selected.as_deref())
            .cloned();
        // The two-pane card.
        let card = Rect::from_min_size(Pos2::new(left, y + 38.0), Vec2::new(width, CARD_HEIGHT));
        if let Some(row) = row.as_ref().filter(|_| width < SIDE_BY_SIDE) {
            return self.providers_stacked(ui, card.min, width, &rows, row);
        }
        paint_card(ui, card);
        let list = Rect::from_min_size(
            card.min + Vec2::splat(1.0),
            Vec2::new(LIST_WIDTH, CARD_HEIGHT - 2.0),
        );
        ui.painter().rect_filled(
            list,
            CornerRadius {
                nw: 13,
                sw: 13,
                ne: 0,
                se: 0,
            },
            theme::alpha(theme::muted(), 0.1),
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(list.right() - 1.0, list.top()),
                Vec2::new(1.0, list.height()),
            ),
            0.0,
            card_border(),
        );
        let mut row_top = list.top();
        for row in &rows {
            let height = self.provider_list_row(
                ui,
                row,
                Pos2::new(list.left(), row_top),
                LIST_WIDTH - 1.0,
                selected.as_deref() == Some(row.id.as_str()),
            );
            row_top += height;
        }
        let editor = Rect::from_min_max(
            Pos2::new(list.right(), card.top() + 1.0),
            card.max - Vec2::splat(1.0),
        );
        if let Some(row) = row {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(editor));
            child.set_clip_rect(editor.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt(("provider-editor", &row.id))
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    follow_keyboard(ui, editor, |ui| {
                        let inner_left = editor.left() + 16.0;
                        let content = Pos2::new(inner_left, ui.max_rect().top() + 16.0);
                        let bottom = self.provider_editor(ui, &row, content, editor.width() - 32.0);
                        ui.allocate_rect(
                            Rect::from_min_max(
                                Pos2::new(inner_left, ui.max_rect().top()),
                                Pos2::new(editor.right() - 16.0, bottom + 16.0),
                            ),
                            Sense::hover(),
                        );
                    });
                });
        } else {
            widgets::text(
                ui,
                editor.min + Vec2::splat(24.0),
                "No providers configured.",
                font(14.0, Weight::Regular),
                theme::muted_foreground(),
                20.0,
            );
        }
        card.bottom()
    }

    /// In a page narrower than `SIDE_BY_SIDE`, the card holds the list, then
    /// the editor of `selected` under it, each as tall as it is; returns the
    /// card's bottom.
    fn providers_stacked(
        &mut self,
        ui: &mut Ui,
        min: Pos2,
        width: f32,
        rows: &[InstanceRow],
        selected: &InstanceRow,
    ) -> f32 {
        // Painted last, under the content, whose height decides it.
        let backdrop = ui.painter().add(Shape::Noop);
        let mut top = min.y + 1.0;
        for row in rows {
            let place = Pos2::new(min.x + 1.0, top);
            top += self.provider_list_row(ui, row, place, width - 2.0, row.id == selected.id);
        }
        let content = Pos2::new(min.x + 16.0, top + 16.0);
        let bottom = self.provider_editor(ui, selected, content, width - 32.0) + 17.0;
        let card = Rect::from_min_max(min, Pos2::new(min.x + width, bottom));
        ui.painter().set(backdrop, card_shape(card));
        bottom
    }

    /// `SettingsScopeSentence` with one environment: "on" and its machine.
    fn providers_scope_sentence(&self, ui: &Ui, left: f32, top: f32, width: f32) -> f32 {
        let label = self.state.config["environment"]["label"]
            .as_str()
            .unwrap_or("This machine");
        let mut sentence = Sentence::new(left, top, width);
        sentence.words(ui, "Applying settings for");
        sentence.value(ui, "All projects", None, None);
        sentence.words(ui, "on");
        let (place, _, cut) = sentence.value(ui, label, None, Some("monitor"));
        if cut {
            let id = ui.id().with("providers-machine");
            ui.interact(place, id, Sense::hover()).on_hover_text(label);
        }
        sentence.bottom()
    }

    /// A provider in the list (`mode === "list"`); returns its height.
    fn provider_list_row(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        Pos2 { x: left, y: top }: Pos2,
        width: f32,
        selected: bool,
    ) -> f32 {
        let live = self.live_provider(&row.id);
        let enabled = row.enabled(live.as_ref());
        let (headline, _) = summary(live.as_ref(), enabled);
        let text_left = left + 16.0 + 20.0 + 12.0;
        let switch_left = left + width - 16.0 - 30.0;
        let summary_width = switch_left - 12.0 - text_left;
        let galley = widgets::galley(
            ui,
            &headline,
            font(12.0, Weight::Regular),
            theme::muted_foreground(),
            18.0,
            summary_width,
        );
        let lines = (galley.size().y / 18.0).round().clamp(1.0, 2.0);
        let natural = 12.0 + 20.0 + 2.0 + lines * 18.0 + 12.0 + 1.0;
        let height = natural.max(72.0);
        let rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height));
        let response = ui.interact(
            rect,
            ui.id().with(("provider-row", &row.id)),
            Sense::click(),
        );
        let name = row.display_name();
        widgets::name_button(&response, &name);
        if selected {
            ui.painter()
                .rect_filled(rect, 0.0, theme::alpha(theme::muted(), 0.45));
        } else if response.hovered() {
            ui.painter()
                .rect_filled(rect, 0.0, theme::alpha(theme::muted(), 0.25));
        }
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 1.0),
                Vec2::new(rect.width(), 1.0),
            ),
            0.0,
            row_divider(),
        );
        // Disabled rows fade to 60% until hovered or selected.
        let fade = if !enabled && !selected && !response.hovered() {
            0.6
        } else {
            1.0
        };
        // `min-h-18 items-center`: short rows center their content.
        let line = top + 12.0 + ((height - natural) / 2.0).ceil();
        self.paint_provider_mark(ui, &row.driver, Pos2::new(left + 16.0, line), fade);
        let name_font = font(14.0, Weight::Medium);
        let version = version_label(live.as_ref().and_then(|p| p["version"].as_str()));
        let version_width = version.as_ref().map_or(0.0, |version| {
            8.0 + widgets::text_width(ui, version, theme::mono(12.0))
        });
        // A long name keeps clear of the version and the switch.
        let name_right = switch_left - 4.0 - version_width;
        let name_place = Rect::from_min_max(
            Pos2::new(text_left, line),
            Pos2::new(name_right, line + 20.0),
        );
        let name_color = theme::alpha(theme::foreground(), fade);
        let name_id = ui.id().with(("provider-name", &row.id));
        let name_width = told(ui, name_place, name_id, &name, name_font, name_color, None);
        let x = text_left + name_width + 8.0;
        if let Some(version) = version {
            widgets::text(
                ui,
                Pos2::new(x, line + 2.0),
                &version,
                theme::mono(12.0),
                theme::alpha(theme::muted_foreground(), fade),
                16.0,
            );
        }
        ui.painter().galley(
            Pos2::new(text_left, line + 22.0),
            widgets::galley(
                ui,
                &headline,
                font(12.0, Weight::Regular),
                theme::alpha(theme::muted_foreground(), 0.8 * fade),
                18.0,
                summary_width,
            ),
            theme::muted_foreground(),
        );
        // Nothing turns the retired agent on; an instance keeps what it held.
        let place = egui::UiBuilder::new().max_rect(rect).id_salt(&row.id);
        let mut control = ui.new_child(place);
        if row.driver == RETIRED_DRIVER {
            control.disable();
        }
        if switch(
            &control,
            switch_left + 30.0,
            rect.center().y,
            enabled,
            &format!("provider-enable-{}", row.id),
            &name,
        ) {
            let mut instance = row.instance.clone();
            instance["enabled"] = json!(!enabled);
            self.save_instance(row, instance);
        } else if response.clicked() {
            self.providers_selected = Some(row.id.clone());
        }
        height
    }

    pub(crate) fn paint_provider_mark(&self, ui: &Ui, driver: &str, min: Pos2, fade: f32) {
        let Some((icon, tint)) = crate::ui::pickers::provider_icon(driver) else {
            return;
        };
        let rect = Rect::from_min_size(min + Vec2::splat(2.0), Vec2::splat(16.0));
        let tint = if driver == "codex" {
            theme::alpha(theme::foreground(), 0.8)
        } else {
            tint
        };
        theme::paint_icon(ui, icon, rect, 16.0, theme::alpha(tint, fade));
    }

    /// The selected instance's editor (`mode === "editor"`); returns the
    /// bottom of its content.
    fn provider_editor(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        Pos2 { x: left, y: top }: Pos2,
        width: f32,
    ) -> f32 {
        // The same in both layouts of the page: what has the keyboard keeps it, and what was
        // typed, as the page goes from one to the other.
        let id = egui::Id::new(("provider-editor", &row.id));
        let place = egui::UiBuilder::new().id(id);
        let ui = &mut ui.new_child(place.max_rect(ui.max_rect()));
        let live = self.live_provider(&row.id);
        let right = left + width;
        let name = row.display_name();

        // Title: mark, name and version.
        self.paint_provider_mark(ui, &row.driver, Pos2::new(left + 16.0, top + 4.0), 1.0);
        let mut x = right - 16.0;
        // Custom instances can be deleted (`Trash2Icon`, ghost-destructive).
        if row.id != row.driver {
            let button =
                Rect::from_min_size(Pos2::new(x + 6.0 - 24.0, top + 2.0), Vec2::splat(24.0));
            let response = ui.interact(
                button,
                ui.id().with(("delete-instance", &row.id)),
                Sense::click(),
            );
            widgets::name_button(&response, &format!("Delete {name}"));
            let color = if response.hovered() {
                let destructive = Color32::from_rgb(251, 65, 74);
                ui.painter().rect_filled(
                    button,
                    CornerRadius::same(6),
                    theme::alpha(destructive, 0.1),
                );
                destructive
            } else {
                theme::muted_foreground()
            };
            theme::paint_icon(ui, "trash-2", button, 14.0, color);
            if response.clicked() {
                self.delete_instance(&row.id);
            }
            x = button.left() - 2.0;
        }
        x -= 6.0;
        if let Some(version) = version_label(live.as_ref().and_then(|p| p["version"].as_str())) {
            let w = widgets::text_width(ui, &version, theme::mono(12.0));
            widgets::text(
                ui,
                Pos2::new(x - w, top + 6.0),
                &version,
                theme::mono(12.0),
                theme::muted_foreground(),
                16.0,
            );
            x -= w + 6.0;
        }
        if let Some(badge) = driver_meta(&row.driver).and_then(|d| d.3) {
            let badge_font = font(10.0, Weight::Medium);
            let w = widgets::text_width(ui, badge, badge_font.clone()) + 8.0;
            let rect = Rect::from_min_size(Pos2::new(x - w, top + 6.0), Vec2::new(w, 16.0));
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(4),
                theme::alpha(theme::warning(), 0.16),
            );
            widgets::text(
                ui,
                Pos2::new(rect.left() + 4.0, rect.top() + 3.0),
                badge,
                badge_font,
                theme::warning_foreground(),
                10.0,
            );
            x = rect.left() - 6.0;
        }
        let title = Pos2::new(left + 44.0, top);
        section_title_in(ui, title, (x - title.x).min(600.0), &name);

        // Display name: the status line, the accent color and the name input beside it or under
        // it; then usage access, in the same card.
        let room = width - 34.0;
        let field_width = FIELD_WIDTH.min(room - 28.0 - 8.0);
        let mut shared = split(room, 28.0 + 8.0 + field_width);
        let mut status = StatusLine::of(ui, row, live.as_ref(), shared.text);
        // An account is longer than what is left beside the input.
        if shared.under || status.overflows {
            shared.under = true;
            status = StatusLine::of(ui, row, live.as_ref(), room);
        }
        let text_bottom = 39.0 + status.height;
        let card_height = if shared.under {
            text_bottom + 8.0 + 28.0 + 13.0
        } else {
            (text_bottom + 12.0).max(85.0)
        };
        let card = Rect::from_min_size(Pos2::new(left, top + 38.0), Vec2::new(width, card_height));
        let access = crate::ui::usage_access::reads_in_full(&row.driver)
            .filter(|_| self.server_asks_usage_access())
            .map(|description| Row {
                id: format!("provider:{}:usageAccess", row.id),
                title: "Usage access".into(),
                description: description.into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Switch(row.instance["usageAccess"] == "allowed"),
            });
        let access_height = access
            .as_ref()
            .map_or(0.0, |access| row_height(ui, access, width));
        let whole = Rect::from_min_size(card.min, card.size() + Vec2::new(0.0, access_height));
        paint_card(ui, whole);
        let inner = card.left() + 17.0;
        widgets::text(
            ui,
            Pos2::new(inner, card.top() + 13.0),
            "Display name",
            font(14.0, Weight::Medium),
            theme::foreground(),
            20.0,
        );
        let input_top = if shared.under {
            card.bottom() - 13.0 - 28.0
        } else {
            (card.center().y - 14.0).floor()
        };
        let input = Rect::from_min_size(
            Pos2::new(card.right() - 17.0 - field_width, input_top),
            Vec2::new(field_width, 28.0),
        );
        let pipette = Rect::from_min_size(
            Pos2::new(input.left() - 8.0 - 28.0, input.top()),
            Vec2::splat(28.0),
        );
        let accent = self
            .accent_picker
            .as_ref()
            .filter(|p| p.row == row.id)
            .map(|p| p.value.clone())
            .or_else(|| row.instance["accentColor"].as_str().map(str::to_owned))
            .and_then(|hex| accent_picker::parse(&hex))
            .unwrap_or(ACCENT_DEFAULT);
        let pick = ui.interact(pipette, ui.id().with(("accent", &row.id)), Sense::click());
        widgets::name_button(&pick, "Accent color");
        let scale = if pick.is_pointer_button_down_on() {
            0.95
        } else if pick.hovered() {
            1.05
        } else {
            1.0
        };
        let pipette = Rect::from_center_size(pipette.center(), pipette.size() * scale);
        ui.painter().rect(
            pipette,
            CornerRadius::same(8),
            accent,
            Stroke::new(1.0, theme::input()),
            StrokeKind::Inside,
        );
        theme::paint_icon(
            ui,
            "pipette",
            pipette,
            12.0,
            theme::alpha(Color32::WHITE, 0.7),
        );
        let picker_open = self.accent_picker.as_ref().is_some_and(|p| p.row == row.id);
        if pick.clicked() && !picker_open {
            self.accent_picker = Some(AccentPicker::new(
                row.id.clone(),
                row.instance["accentColor"].as_str(),
            ));
        }
        if let Some(picker) = self.accent_picker.as_mut().filter(|p| p.row == row.id) {
            match picker.show(ui, &pick) {
                PickerEvent::None => {}
                PickerEvent::Commit(value) => self.save_accent_color(row, &value),
                PickerEvent::Close(pending) => {
                    self.accent_picker = None;
                    if let Some(value) = pending {
                        self.save_accent_color(row, &value);
                    }
                }
            }
        }
        let edit_key = format!("provider:{}:displayName", row.id);
        let current = row.instance["displayName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let placeholder = driver_meta(&row.driver).map_or("Instance label", |d| d.1);
        let text = self
            .settings_edits
            .entry(edit_key.clone())
            .or_insert_with(|| current.clone());
        let named = ("Display name", placeholder);
        let (_, done, buffer) = number_or_text_field(ui, input, &edit_key, text, named);
        *self
            .settings_edits
            .get_mut(&edit_key)
            .expect("inserted above") = buffer.clone();
        if done {
            self.settings_edits.remove(&edit_key);
            if buffer.trim() != current {
                let mut instance = row.instance.clone();
                match instance.as_object_mut() {
                    Some(object) if buffer.trim().is_empty() => {
                        object.remove("displayName");
                    }
                    Some(object) => {
                        object.insert("displayName".into(), json!(buffer.trim()));
                    }
                    None => {}
                }
                self.save_instance(row, instance);
            }
        }
        let at = Pos2::new(inner, card.top() + 39.0);
        for (offset, words) in &status.words {
            let place = at + *offset;
            ui.painter()
                .galley(place, words.clone(), theme::muted_foreground());
        }
        if let Some((offset, email)) = &status.account {
            let key = format!("provider-email-{}", row.id);
            let tips = ("Click to reveal email", "Click to hide email");
            self.redacted_text(ui, at + *offset, status.room, email, &key, tips);
        }
        if let Some(access) = access {
            let place = Rect::from_min_size(
                Pos2::new(left + 1.0, card.bottom() - 1.0),
                Vec2::new(width - 2.0, access_height),
            );
            ui.painter().hline(
                place.x_range(),
                place.top(),
                Stroke::new(1.0, row_divider()),
            );
            if let Some(RowAction::Toggle(allowed)) = self.settings_row(ui, place, &access, true) {
                let agent = crate::ui::usage_access::Request {
                    instance: row.id.clone(),
                    driver: row.driver.clone(),
                };
                self.answer_usage_access(&[(agent, allowed)]);
            }
        }

        // Setup: the sign-in and the key that replaces it.
        let mut y = whole.bottom() + 24.0;
        y = self.provider_setup(ui, row, live.as_ref(), Pos2::new(left, y), width);

        // Runtime: the driver's settings fields.
        let config = row.instance["config"].clone();
        let mut field_rows: Vec<Row> = driver_fields(&row.driver)
            .iter()
            .map(|(key, title, description, placeholder)| Row {
                id: format!("provider:{}:{key}", row.id),
                title: (*title).into(),
                description: (*description).into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Field {
                    value: config[*key].as_str().map(str::to_owned).unwrap_or_else(|| {
                        config[*key]
                            .to_string()
                            .trim_matches('"')
                            .replace("null", "")
                    }),
                    placeholder: (*placeholder).into(),
                    width: FIELD_WIDTH,
                },
            })
            .collect();
        for (key, title, description, choices, default) in driver_selects(&row.driver) {
            field_rows.push(Row {
                id: format!("provider:{}:{key}", row.id),
                title: (*title).into(),
                description: (*description).into(),
                status: None,
                layers: false,
                reset: false,
                control: Control::Select {
                    value: config[*key].as_str().unwrap_or(default).to_owned(),
                    options: choices
                        .iter()
                        .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                        .collect(),
                    width: FIELD_WIDTH,
                    icon: None,
                },
            });
        }
        for (key, title, description, placeholder) in driver_secrets(&row.driver) {
            field_rows.push(Row {
                id: format!("provider:{}:{key}", row.id),
                title: (*title).into(),
                description: (*description).into(),
                status: None,
                layers: false,
                reset: false,
                control: self.secret_control(row, placeholder, |instance| {
                    let value = &instance["config"][*key];
                    !value.is_null() && value != ""
                }),
            });
        }
        // A driver neither this page nor the server knows, or the retired one.
        let gone = driver_meta(&row.driver).is_none()
            && live
                .as_ref()
                .is_none_or(|p| p["availability"] == "unavailable" || is_retired(p));
        if gone {
            field_rows.push(Row {
                id: format!("provider:{}:driver", row.id),
                title: "Driver".into(),
                description: self
                    .retired_agent(&row.id)
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        format!(
                            "This instance uses `{}`, which is not available in this build. Its configuration is preserved.",
                            row.driver
                        )
                    }),
                status: None,
                layers: false,
                reset: false,
                control: Control::None,
            });
        }
        let mut actions = Vec::new();
        if !field_rows.is_empty() {
            section_title(ui, Pos2::new(left + 16.0, y), "Runtime");
            actions = self.provider_card_rows(ui, left, y + 38.0, width, &field_rows);
            y += 38.0 + self.rows_height(ui, &field_rows, width) + 24.0;
        }
        for (id, action) in actions {
            if let (Some(key), RowAction::Text(value) | RowAction::Select(value)) =
                (id.rsplit(':').next(), action)
            {
                let mut instance = row.instance.clone();
                if !instance["config"].is_object() {
                    instance["config"] = json!({});
                }
                if value.is_empty() {
                    if let Some(object) = instance["config"].as_object_mut() {
                        object.remove(key);
                    }
                } else {
                    instance["config"][key] = json!(value);
                }
                self.save_instance(row, instance);
            }
        }

        // Environment variables (sensitive values never reach the client).
        section_title(ui, Pos2::new(left + 16.0, y), "Environment");
        y += 38.0 + self.provider_environment(ui, row, left, y + 38.0, width);
        if gone {
            return y;
        }
        y += 24.0;

        // Models.
        section_title(ui, Pos2::new(left + 16.0, y), "Models");
        self.provider_models(ui, row, live.as_ref(), left, y + 38.0, width)
    }

    fn rows_height(&self, ui: &Ui, rows: &[Row], width: f32) -> f32 {
        rows.iter()
            .enumerate()
            .map(|(i, row)| row_height(ui, row, width) - if i == 0 { 1.0 } else { 0.0 })
            .sum::<f32>()
            + 2.0
    }

    /// A card of settings rows; returns their actions.
    fn provider_card_rows(
        &mut self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        width: f32,
        rows: &[Row],
    ) -> Vec<(String, RowAction)> {
        let card = Rect::from_min_size(
            Pos2::new(left, top),
            Vec2::new(width, self.rows_height(ui, rows, width)),
        );
        paint_card(ui, card);
        let mut actions = Vec::new();
        let mut row_top = card.top() + 1.0;
        for (index, row) in rows.iter().enumerate() {
            let height = row_height(ui, row, width) - if index == 0 { 1.0 } else { 0.0 };
            let rect = Rect::from_min_size(
                Pos2::new(card.left() + 1.0, row_top),
                Vec2::new(width - 2.0, height),
            );
            if index > 0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), 1.0)),
                    0.0,
                    row_divider(),
                );
            }
            if let Some(action) = self.settings_row(ui, rect, row, index > 0) {
                actions.push((row.id.clone(), action));
            }
            row_top += height;
        }
        actions
    }

    /// `ProviderModelsSection` in its card; returns the card's bottom.
    fn provider_models(
        &mut self,
        ui: &mut Ui,
        row: &InstanceRow,
        live: Option<&Value>,
        left: f32,
        top: f32,
        width: f32,
    ) -> f32 {
        // `deriveProviderModelsForDisplay`: built-ins from the probe, custom
        // rows from the instance config so edits show at once.
        let live_models: Vec<Value> = live
            .and_then(|p| p["models"].as_array())
            .cloned()
            .unwrap_or_default();
        let custom_models = custom_model_entries(&row.instance["config"]["customModels"]);
        let mut models: Vec<Value> = live_models
            .iter()
            .filter(|m| m["isCustom"] != true)
            .cloned()
            .collect();
        if row.driver != "antigravity" {
            for (slug, name) in &custom_models {
                let capabilities = live_models
                    .iter()
                    .find(|m| m["isCustom"] == true && m["slug"] == slug.as_str())
                    .map(|m| m["capabilities"].clone())
                    .unwrap_or(Value::Null);
                models.push(json!({"slug": slug, "name": name, "isCustom": true, "capabilities": capabilities}));
            }
        }
        let adding = self
            .custom_model_input
            .as_ref()
            .filter(|(id, _, _)| *id == row.id)
            .map(|(_, text, error)| (text.clone(), error.clone()));
        let prefs = self.client_settings["providerModelPreferences"][&row.id].clone();
        let hidden = strings(&prefs["hiddenModels"]);
        let order = strings(&prefs["modelOrder"]);
        let favorites: Vec<String> = self.client_settings["favorites"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|f| f["provider"] == row.id.as_str())
            .filter_map(|f| f["model"].as_str().map(str::to_owned))
            .collect();
        let display = ordered_models(&models, &favorites, &hidden, &order);
        let favorite_count = display
            .iter()
            .filter(|(_, g)| *g == Group::Favorite)
            .count();
        let hidden_count = display
            .iter()
            .filter(|(m, _)| {
                m["isCustom"] != true
                    && hidden.contains(&m["slug"].as_str().unwrap_or_default().to_owned())
            })
            .count();
        // Group labels: "Favorites" and "All" when there are favorites, and
        // "Hidden from picker" before the hidden rows.
        let mut labels = 0.0;
        let mut previous: Option<Group> = None;
        for (index, (_, group)) in display.iter().enumerate() {
            if previous != Some(*group) && (favorite_count > 0 || *group == Group::Hidden) {
                labels += if index == 0 { 4.0 } else { 20.0 } + 16.0 + 6.0;
            }
            previous = Some(*group);
        }
        // The custom model editor opens under its row (`editingSlug`).
        let mut editor = self.custom_model_editor.take().filter(|e| {
            e.row == row.id
                && display
                    .iter()
                    .any(|(m, _)| m["isCustom"] == true && m["slug"] == e.slug.as_str())
        });
        let candidates: Vec<Value> = models
            .iter()
            .filter(|m| m["isCustom"] != true)
            .filter(|m| {
                m["capabilities"]["optionDescriptors"]
                    .as_array()
                    .is_some_and(|d| !d.is_empty())
            })
            .cloned()
            .collect();
        let room = width - 34.0;
        let editor_height = editor
            .as_ref()
            .map_or(0.0, |e| e.height(ui, !candidates.is_empty(), room));
        let texts: Vec<ModelText> = display
            .iter()
            .map(|(model, _)| ModelText::of(ui, model, room))
            .collect();
        let list_height = if display.is_empty() {
            32.0
        } else {
            texts.iter().map(|text| text.height).sum::<f32>() + labels + editor_height
        };
        let caption = widgets::galley(
            ui,
            "Favorites, visibility, and ordering are saved on this device. Custom models are saved on the selected environment.",
            font(12.0, Weight::Regular),
            theme::muted_foreground(),
            16.0,
            room,
        );
        let caption_height = caption.size().y;
        let mut count = format!(
            "{} model{}",
            models.len(),
            if models.len() == 1 { "" } else { "s" }
        );
        if favorite_count > 0 {
            count.push_str(&format!(
                " · {favorite_count} favorite{}",
                if favorite_count == 1 { "" } else { "s" }
            ));
        }
        if hidden_count > 0 {
            count.push_str(&format!(" · {hidden_count} hidden"));
        }
        let built_in: Vec<String> = models
            .iter()
            .filter(|m| m["isCustom"] != true)
            .filter_map(|m| m["slug"].as_str().map(str::to_owned))
            .collect();
        let all_hidden = built_in.iter().all(|s| hidden.contains(s));
        let bulk = if all_hidden {
            "Enable all"
        } else {
            "Disable all"
        };
        let small = font(12.0, Weight::Medium);
        let bulk_width = (widgets::text_width(ui, bulk, small.clone()) + 16.0).round();
        let add_width = (widgets::text_width(ui, ADD_MODEL, small) + 34.0).round();
        let can_add = row.driver != "antigravity" && adding.is_none();
        // The count has a line of its own where it does not fit between the buttons.
        let before = if built_in.is_empty() {
            0.0
        } else {
            bulk_width + 8.0
        };
        let after = if can_add { add_width } else { 0.0 };
        let count_width = widgets::text_width(ui, &count, font(12.0, Weight::Regular));
        let count_below = before + count_width + after > room;
        // So have the buttons of a new model where its field would show a few letters.
        let buttons_under = room < NEW_MODEL;
        let toolbar_height = if count_below { 24.0 + 20.0 } else { 24.0 };
        let card = Rect::from_min_size(
            Pos2::new(left, top),
            Vec2::new(
                width,
                1.0 + 12.0
                    + caption_height
                    + 12.0
                    + toolbar_height
                    + 8.0
                    + list_height
                    + 12.0
                    + 1.0
                    + adding.as_ref().map_or(0.0, |(_, error)| {
                        12.0 + 28.0
                            + if buttons_under { NEW_MODEL_LINE } else { 0.0 }
                            + if error.is_some() { 24.0 } else { 0.0 }
                    }),
            ),
        );
        paint_card(ui, card);
        let inner_left = card.left() + 17.0;
        let inner_right = card.right() - 17.0;
        ui.painter().galley(
            Pos2::new(inner_left, card.top() + 13.0),
            caption,
            theme::muted_foreground(),
        );
        let toolbar = card.top() + 13.0 + caption_height + 12.0;
        let mut new_hidden: Option<Vec<String>> = None;
        let mut new_order: Option<Vec<String>> = None;
        let mut toggle_favorite: Option<String> = None;
        let bulk_place = Pos2::new(inner_left, toolbar);
        let bulk_place = Rect::from_min_size(bulk_place, Vec2::new(bulk_width, 24.0));
        if !built_in.is_empty() && ghost_button(ui, bulk_place, "models-bulk", None, bulk) {
            // `nextHiddenModelsForBulkToggle`.
            new_hidden = Some(if all_hidden {
                hidden
                    .iter()
                    .filter(|s| !built_in.contains(s))
                    .cloned()
                    .collect()
            } else {
                let mut next = hidden.clone();
                for slug in &built_in {
                    if !next.contains(slug) {
                        next.push(slug.clone());
                    }
                }
                next
            });
        }
        let count_place = if count_below {
            Pos2::new(inner_left, toolbar + 24.0 + 4.0)
        } else {
            Pos2::new(inner_left + before, toolbar + 4.0)
        };
        widgets::text(
            ui,
            count_place,
            &count,
            font(12.0, Weight::Regular),
            theme::muted_foreground(),
            16.0,
        );
        if can_add {
            let place = Pos2::new(inner_right - add_width, toolbar);
            let add = Rect::from_min_size(place, Vec2::new(add_width, 24.0));
            if ghost_button(ui, add, "add-custom-model", Some(("plus", 12.0)), ADD_MODEL) {
                self.custom_model_input = Some((row.id.clone(), String::new(), None));
            }
        }
        let mut remove_custom: Option<String> = None;
        let mut save_custom: Option<Value> = None;

        let mut y = toolbar + toolbar_height + 8.0;
        if display.is_empty() {
            widgets::text(
                ui,
                Pos2::new(inner_left, y + 8.0),
                "No models reported for this provider yet.",
                font(12.0, Weight::Regular),
                theme::muted_foreground(),
                16.0,
            );
        }
        let slugs: Vec<String> = display
            .iter()
            .map(|(m, _)| m["slug"].as_str().unwrap_or_default().to_owned())
            .collect();
        let mut previous: Option<Group> = None;
        for (index, ((model, group), text)) in display.iter().zip(&texts).enumerate() {
            if previous != Some(*group) && (favorite_count > 0 || *group == Group::Hidden) {
                y += if index == 0 { 4.0 } else { 20.0 };
                let label = match group {
                    Group::Favorite => "Favorites",
                    Group::Visible => "All",
                    Group::Hidden => "Hidden from picker",
                };
                widgets::text(
                    ui,
                    Pos2::new(inner_left, y),
                    label,
                    font(11.0, Weight::Regular),
                    theme::muted_foreground(),
                    16.0,
                );
                y += 16.0 + 6.0;
            }
            previous = Some(*group);
            let slug = &slugs[index];
            let custom = model["isCustom"] == true;
            let is_hidden = !custom && hidden.contains(slug);
            let fade = if is_hidden { 0.5 } else { 1.0 };
            let rect = Rect::from_min_max(
                Pos2::new(card.left() + 9.0, y),
                Pos2::new(card.right() - 9.0, y + text.height),
            );
            if ui.rect_contains_pointer(rect) {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(6),
                    theme::alpha(theme::muted(), 0.3),
                );
            }
            // Star (favorite).
            let star = Pos2::new(inner_left, y + text.middle - 10.0);
            let star = Rect::from_min_size(star, Vec2::splat(20.0));
            let favorite = *group == Group::Favorite;
            let response = ui.interact(
                star,
                ui.id().with(("model-star", &row.id, slug)),
                Sense::click(),
            );
            let shown_name = model["name"].as_str().unwrap_or(slug);
            let star_tip = if favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            };
            widgets::name_button(&response, &format!("{shown_name}: {star_tip}"));
            theme::paint_icon(
                ui,
                if favorite { "star-filled" } else { "star" },
                star,
                12.0,
                theme::alpha(
                    if favorite {
                        theme::warning()
                    } else {
                        theme::muted_foreground()
                    },
                    fade,
                ),
            );
            if response.on_hover_text(star_tip).clicked() {
                toggle_favorite = Some(slug.clone());
            }
            let name_color = if is_hidden {
                theme::muted_foreground()
            } else {
                theme::alpha(theme::foreground(), 0.9)
            };
            let faint = theme::alpha(theme::muted_foreground(), 0.7 * fade);
            for (part, (offset, words)) in text.words.iter().enumerate() {
                // The name comes first.
                let color = if part == 0 {
                    theme::alpha(name_color, fade)
                } else {
                    faint
                };
                let place = Pos2::new(inner_left, y) + *offset;
                ui.painter()
                    .galley_with_override_text_color(place, words.clone(), color);
            }
            // Switch (shown in picker), arrows, capabilities, right to left.
            let center = y + text.actions;
            let switch_rect = Rect::from_min_size(
                Pos2::new(inner_right - 26.0, center - 8.0),
                Vec2::new(26.0, 16.0),
            );
            let shown = !is_hidden;
            let switch_response = ui.interact(
                switch_rect,
                ui.id().with(("model-shown", &row.id, slug)),
                if custom {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            widgets::name_switch(&switch_response, shown, &format!("{shown_name}: in picker"));
            let track = if shown {
                theme::primary()
            } else {
                theme::overlay(0.08)
            };
            ui.painter().rect_filled(
                switch_rect,
                CornerRadius::same(8),
                theme::alpha(track, if custom { 0.64 } else { 1.0 } * fade),
            );
            let thumb_x = if shown {
                switch_rect.right() - 14.0
            } else {
                switch_rect.left() + 2.0
            };
            ui.painter().rect_filled(
                Rect::from_min_size(
                    Pos2::new(thumb_x, switch_rect.top() + 2.0),
                    Vec2::splat(12.0),
                ),
                CornerRadius::same(6),
                theme::background(),
            );
            let tip = if custom {
                "Custom models are always shown in the picker"
            } else if is_hidden {
                "Hidden from picker"
            } else {
                "Shown in picker"
            };
            if switch_response.on_hover_text(tip).clicked() && !custom {
                let mut next = hidden.clone();
                if shown {
                    next.push(slug.clone());
                } else {
                    next.retain(|s| s != slug);
                }
                new_hidden = Some(next);
            }
            let mut actions_right = switch_rect.left() - 8.0;
            if custom {
                // Remove (`XIcon`), then edit (`PencilIcon`) to its left.
                let button = Rect::from_min_size(
                    Pos2::new(actions_right - 20.0, center - 10.0),
                    Vec2::splat(20.0),
                );
                actions_right -= 22.0;
                if widgets::icon_button(
                    ui,
                    button,
                    ("model-remove", &row.id, slug),
                    "x",
                    12.0,
                    theme::muted_foreground(),
                    "Remove custom model",
                )
                .clicked()
                {
                    remove_custom = Some(slug.clone());
                }
                let button = Rect::from_min_size(
                    Pos2::new(actions_right - 20.0, center - 10.0),
                    Vec2::splat(20.0),
                );
                actions_right -= 22.0;
                if widgets::icon_button(
                    ui,
                    button,
                    ("model-edit", &row.id, slug),
                    "pencil",
                    12.0,
                    theme::muted_foreground(),
                    "Edit name and options",
                )
                .clicked()
                {
                    editor = if editor.as_ref().is_some_and(|e| e.slug == *slug) {
                        None
                    } else {
                        let entry = row.instance["config"]["customModels"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .find(|e| {
                                e.as_str().or(e["slug"].as_str()).map(str::trim)
                                    == Some(slug.as_str())
                            })
                            .cloned()
                            .unwrap_or_else(|| json!(slug));
                        Some(CustomModelEditor::new(&row.id, &row.driver, &entry))
                    };
                }
            }
            if !is_hidden {
                let same_group = |other: usize| display.get(other).is_some_and(|(_, g)| g == group);
                for (direction, icon) in [(1i32, "arrow-down"), (-1, "arrow-up")] {
                    let button = Rect::from_min_size(
                        Pos2::new(actions_right - 20.0, center - 10.0),
                        Vec2::splat(20.0),
                    );
                    actions_right -= 22.0;
                    let target = index as i32 + direction;
                    let enabled = target >= 0 && same_group(target as usize);
                    let response = ui.interact(
                        button,
                        ui.id().with(("model-move", &row.id, slug, direction)),
                        if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let way = if direction > 0 { "down" } else { "up" };
                    widgets::name_button(&response, &format!("Move {shown_name} {way}"));
                    if enabled && response.hovered() {
                        ui.painter()
                            .rect_filled(button, CornerRadius::same(6), theme::accent());
                    }
                    theme::paint_icon(
                        ui,
                        icon,
                        button,
                        12.0,
                        theme::alpha(theme::muted_foreground(), if enabled { 1.0 } else { 0.5 }),
                    );
                    if enabled && response.clicked() {
                        let mut next = slugs.clone();
                        next.swap(index, target as usize);
                        new_order = Some(next);
                    }
                }
            }
            y += text.height;
            if let Some(open) = editor.as_mut().filter(|e| e.slug == *slug) {
                let height = open.height(ui, !candidates.is_empty(), room);
                let rect = Rect::from_min_max(
                    Pos2::new(card.left() + 17.0, y + 4.0),
                    Pos2::new(card.right() - 17.0, y + height - 8.0),
                );
                match open.show(ui, rect, &candidates) {
                    EditorEvent::None => {}
                    EditorEvent::Cancel => editor = None,
                    EditorEvent::Save(setting) => {
                        save_custom = Some(setting);
                        editor = None;
                    }
                }
                y += height;
            }
        }

        // The add row: slug input, Add and Cancel, and the error below.
        let mut add_custom: Option<String> = None;
        if let Some((mut text, error)) = adding {
            let top = y + 12.0 + if buttons_under { NEW_MODEL_LINE } else { 0.0 };
            let add_label = "Add";
            let cancel_label = "Cancel";
            let add_w =
                (widgets::text_width(ui, add_label, font(14.0, Weight::Medium)) + 20.0).round();
            let cancel_w =
                (widgets::text_width(ui, cancel_label, font(14.0, Weight::Medium)) + 20.0).round();
            let cancel = Rect::from_min_size(
                Pos2::new(inner_right - cancel_w, top),
                Vec2::new(cancel_w, 28.0),
            );
            let add = Rect::from_min_size(
                Pos2::new(cancel.left() - 8.0 - add_w, top),
                Vec2::new(add_w, 28.0),
            );
            let input = if buttons_under {
                Rect::from_min_size(Pos2::new(inner_left, y + 12.0), Vec2::new(room, 28.0))
            } else {
                Rect::from_min_max(
                    Pos2::new(inner_left, top),
                    Pos2::new(add.left() - 8.0, top + 28.0),
                )
            };
            ui.painter().rect(
                input,
                CornerRadius::same(8),
                theme::control_surface(),
                Stroke::new(1.0, theme::input()),
                StrokeKind::Inside,
            );
            let field = Rect::from_min_max(
                input.min + Vec2::new(10.0, 5.0),
                input.max - Vec2::new(10.0, 5.0),
            );
            let placeholder = match row.driver.as_str() {
                "codex" => "gpt-6.7-codex-ultra-preview",
                "claudeAgent" => "claude-sonnet-5",
                "cursor" => "claude-sonnet-4-6",
                "opencode" => "openai/gpt-5",
                _ => "model-slug",
            };
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
            let response = child.add(
                egui::TextEdit::singleline(&mut text)
                    .id(egui::Id::new(("custom-model-input", &row.id)))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(font(14.0, Weight::Regular))
                    .text_color(theme::foreground())
                    .vertical_align(egui::Align::Center)
                    .hint_text(
                        egui::RichText::new(placeholder)
                            .font(font(14.0, Weight::Regular))
                            .color(theme::muted_foreground()),
                    )
                    .desired_width(field.width()),
            );
            widgets::name_field(&response, "Model slug");
            if !response.has_focus() && !response.lost_focus() && text.is_empty() && error.is_none()
            {
                response.request_focus();
            }
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let escape = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
            let add_clicked = ghost_outline_button(ui, add, "custom-model-add", add_label, true);
            let cancel_clicked =
                ghost_outline_button(ui, cancel, "custom-model-cancel", cancel_label, false);
            if let Some(error) = &error {
                widgets::text(
                    ui,
                    Pos2::new(inner_left, top + 28.0 + 8.0),
                    error,
                    font(12.0, Weight::Regular),
                    Color32::from_rgb(251, 65, 74), // --destructive
                    16.0,
                );
            }
            let edited = text
                != self
                    .custom_model_input
                    .as_ref()
                    .map(|(_, t, _)| t.clone())
                    .unwrap_or_default();
            if escape || cancel_clicked {
                self.custom_model_input = None;
            } else if enter || add_clicked {
                add_custom = Some(text);
            } else if let Some((_, current, current_error)) = &mut self.custom_model_input {
                if edited {
                    *current_error = None;
                }
                *current = text;
            }
        }
        if let Some(text) = add_custom {
            // `handleAdd`.
            let slug = text.trim().to_owned();
            let error = if slug.is_empty() {
                Some("Enter a model slug.".to_owned())
            } else if models
                .iter()
                .any(|m| m["isCustom"] != true && m["slug"] == slug.as_str())
            {
                Some("That model is already built in.".to_owned())
            } else if slug.chars().count() > 256 {
                Some("Model slugs must be 256 characters or less.".to_owned())
            } else if custom_models.iter().any(|(s, _)| *s == slug) {
                Some("That custom model is already saved.".to_owned())
            } else {
                None
            };
            match error {
                Some(error) => {
                    self.custom_model_input = Some((row.id.clone(), text, Some(error)));
                }
                None => {
                    let mut next: Vec<Value> = row.instance["config"]["customModels"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    next.push(json!(slug));
                    self.save_custom_models(row, next);
                    self.custom_model_input = None;
                }
            }
        }
        if let Some(setting) = save_custom {
            // `handleSaveEdit`: the edited entry replaces its slug's.
            let slug = setting
                .as_str()
                .or(setting["slug"].as_str())
                .unwrap_or_default()
                .to_owned();
            let next: Vec<Value> = row.instance["config"]["customModels"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| {
                    if entry.as_str().or(entry["slug"].as_str()).map(str::trim)
                        == Some(slug.as_str())
                    {
                        setting.clone()
                    } else {
                        entry.clone()
                    }
                })
                .collect();
            self.save_custom_models(row, next);
        }
        if remove_custom.is_some()
            && editor
                .as_ref()
                .is_some_and(|e| Some(&e.slug) == remove_custom.as_ref())
        {
            editor = None;
        }
        if editor.is_some() {
            self.custom_model_editor = editor;
        }
        if let Some(slug) = remove_custom {
            // `handleRemove`: also drop it from the order and favorites.
            let next: Vec<Value> = row.instance["config"]["customModels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|entry| entry.as_str().or(entry["slug"].as_str()) != Some(slug.as_str()))
                .cloned()
                .collect();
            self.save_custom_models(row, next);
            if order.contains(&slug) {
                new_order = Some(order.iter().filter(|s| **s != slug).cloned().collect());
            }
            if self.favorite_models.remove(&format!("{}/{slug}", row.id)) {
                self.save_favorites();
            }
        }

        // Model preferences are client settings (`providerModelPreferences`, `favorites`).
        if new_hidden.is_some() || new_order.is_some() {
            let hidden = new_hidden.unwrap_or(hidden);
            let order = new_order.unwrap_or(order);
            let mut all = self.client_settings["providerModelPreferences"].clone();
            if !all.is_object() {
                all = json!({});
            }
            if hidden.is_empty() && order.is_empty() {
                if let Some(object) = all.as_object_mut() {
                    object.remove(&row.id);
                }
            } else {
                all[&row.id] = json!({"hiddenModels": hidden, "modelOrder": order});
            }
            self.update_setting(Store::Client, "providerModelPreferences", all);
        }
        if let Some(slug) = toggle_favorite {
            let key = format!("{}/{slug}", row.id);
            if !self.favorite_models.remove(&key) {
                self.favorite_models.insert(key);
            }
            self.save_favorites();
        }
        card.bottom()
    }

    /// A `NumberField size="sm"` of seconds (decrement, digits, increment);
    /// returns the new value.
    pub(crate) fn interval_field(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        value: i64,
        (key, name): (&str, &str),
        step: i64,
    ) -> Option<i64> {
        ui.painter().rect(
            rect,
            CornerRadius::same(10),
            theme::control_surface(),
            Stroke::new(1.0, theme::input()),
            StrokeKind::Inside,
        );
        let mut result = None;
        for (index, icon) in ["minus", "plus"].into_iter().enumerate() {
            let button = if index == 0 {
                Rect::from_min_size(rect.min + Vec2::splat(1.0), Vec2::new(34.0, 26.0))
            } else {
                Rect::from_min_size(
                    Pos2::new(rect.right() - 35.0, rect.top() + 1.0),
                    Vec2::new(34.0, 26.0),
                )
            };
            let response = ui.interact(button, ui.id().with((key, "step", index)), Sense::click());
            let verb = ["Decrease", "Increase"][index];
            widgets::name_button(&response, &format!("{verb} {name}"));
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
                let delta = if index == 0 { -step } else { step };
                result = Some((value + delta).max(0));
            }
        }
        let key = key.to_owned();
        let digits = Rect::from_min_max(
            Pos2::new(rect.left() + 35.0, rect.top() + 4.0),
            Pos2::new(rect.right() - 35.0, rect.bottom() - 4.0),
        );
        let mut buffer = self
            .settings_edits
            .get(&key)
            .cloned()
            .unwrap_or_else(|| value.to_string());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(digits));
        let response = child.add(
            egui::TextEdit::singleline(&mut buffer)
                .id_salt((&key, "field"))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(font(14.0, Weight::Regular))
                .text_color(theme::foreground())
                .horizontal_align(egui::Align::Center)
                .vertical_align(egui::Align::Center)
                .desired_width(digits.width()),
        );
        widgets::name_field(&response, name);
        if response.changed() {
            buffer.retain(|c| c.is_ascii_digit());
            self.settings_edits.insert(key.clone(), buffer.clone());
        }
        if response.lost_focus() {
            self.settings_edits.remove(&key);
            if let Ok(next) = buffer.trim().parse::<i64>()
                && next != value
            {
                result = Some(next);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_model_entries_dedupe_and_name() {
        let config =
            json!(["a", {"slug": " b ", "name": "Bee"}, "a", "", {"slug": "c", "name": " "}]);
        assert_eq!(
            custom_model_entries(&config),
            vec![
                ("a".to_owned(), "a".to_owned()),
                ("b".to_owned(), "Bee".to_owned()),
                ("c".to_owned(), "c".to_owned()),
            ]
        );
    }

    #[test]
    fn enabled_follows_resolve_provider_instance_enabled() {
        let row = |instance: Value| InstanceRow {
            id: "x".into(),
            driver: instance["driver"].as_str().unwrap().into(),
            instance,
        };
        let on = |instance: Value| row(instance).enabled(None);
        assert!(on(json!({"driver": "codex"})));
        assert!(!on(json!({"driver": "kimiCode"})));
        assert!(!on(json!({"driver": "deepseekHarness"})));
        assert!(on(json!({"driver": "deepseekHarness", "enabled": true})));
        assert!(on(
            json!({"driver": "kimiCode", "config": {"enabled": true}})
        ));
        assert!(!on(
            json!({"driver": "codex", "enabled": true, "config": {"enabled": false}})
        ));
        assert!(!on(json!({"driver": "cursor"})));
        assert!(on(json!({"driver": "cursor", "enabled": true})));
        // The retired driver: what the server runs decides, and never over an explicit false.
        let grok = |instance: Value, live: Value| row(instance).enabled(Some(&live));
        let runs = || json!({"driver": "grok", "enabled": true, "installed": true});
        let gone = json!({"driver": "grok", "enabled": false});
        assert!(!on(json!({"driver": "grok", "enabled": true})));
        assert!(!grok(json!({"driver": "grok", "enabled": true}), gone));
        assert!(grok(json!({"driver": "grok"}), runs()));
        assert!(!grok(json!({"driver": "grok", "enabled": false}), runs()));
    }

    #[test]
    fn an_instance_without_a_name_reads_as_its_driver_s_label() {
        let name = |instance: Value| {
            InstanceRow {
                id: "x".into(),
                driver: instance["driver"].as_str().unwrap_or_default().into(),
                instance,
            }
            .display_name()
        };
        assert_eq!(name(json!({"driver": "muse"})), "Muse Code");
        assert_eq!(name(json!({"driver": "acpRegistry"})), "ACP Registry");
        assert_eq!(name(json!({"driver": "kiro", "displayName": " "})), "Kiro");
        assert_eq!(name(json!({"driver": "pi", "displayName": "Mine"})), "Mine");
        assert_eq!(name(json!({"driver": "someNewAgent"})), "someNewAgent");
    }

    #[test]
    fn versions_and_summaries_follow_upstream() {
        assert_eq!(version_label(Some("0.163.0")).as_deref(), Some("v0.163.0"));
        assert_eq!(
            version_label(Some("agy_acp_server_20260818_01_RC01")).as_deref(),
            Some("2026-08-18 RC01")
        );
        // A version the server sends with a character of several bytes where the date's digits
        // go is shown as it came, never sliced inside that character.
        assert_eq!(
            version_label(Some("agy_acp_server_123é567_x")).as_deref(),
            Some("agy_acp_server_123é567_x")
        );
        let provider = json!({"enabled": true, "installed": true, "status": "ready",
            "auth": {"status": "authenticated", "label": "Pro"}});
        assert_eq!(summary(Some(&provider), true).0, "Authenticated · Pro");
        assert_eq!(summary(Some(&provider), false).0, "Disabled");
        assert_eq!(summary(None, true).0, "Checking provider status");
    }

    #[test]
    fn models_group_favorites_then_visible_then_hidden() {
        let models: Vec<Value> = ["a", "b", "c", "d"]
            .iter()
            .map(|s| json!({"slug": s, "name": s}))
            .collect();
        let favorites = vec!["c".to_owned()];
        let hidden = vec!["a".to_owned()];
        let order = vec!["d".to_owned()];
        let display: Vec<(String, Group)> = ordered_models(&models, &favorites, &hidden, &order)
            .into_iter()
            .map(|(m, g)| (m["slug"].as_str().unwrap().to_owned(), g))
            .collect();
        let slugs: Vec<&str> = display.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(slugs, ["c", "d", "b", "a"]);
        assert!(display[3].1 == Group::Hidden);
    }

    #[test]
    fn capability_words_match_the_composer() {
        let model = json!({"capabilities": {"optionDescriptors": [
            {"id": "serviceTier", "type": "select", "options": [{"id": "fast", "label": "Fast"}]},
            {"id": "reasoningEffort", "type": "select", "options": []}
        ]}});
        assert_eq!(capabilities(&model), "Fast mode · Reasoning");
    }
}
