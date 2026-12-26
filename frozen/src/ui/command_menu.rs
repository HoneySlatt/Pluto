//! The composer's suggestion menu (`chat/ComposerCommandMenu.tsx`, with
//! `detectComposerTrigger` from `composer-logic.ts`, the items and
//! `onSelectComposerItem` of `ChatComposer.tsx`, `composerMenuHighlight.ts`,
//! `composerSlashCommandSearch.ts`, `providerSkillSearch.ts`,
//! `providerSkills.ts` and `shared/searchRanking.ts`).
//!
//! "/" at the start of a line lists `/model`, `/side` and `/btw` (a side chat,
//! where one can be had), `/plan` and `/default` (plan mode on), the
//! provider's commands (at the prompt's start) and its skills;
//! "@" lists the threads, the models (`models.rs`) and the projects
//! (`projects.rs`) that have the words typed, then the workspace's files and
//! folders (`projects.searchEntries`): it inserts a reference to a thread, a
//! model's name, the link of a folder or a file. "$" lists the provider's
//! skills and names one; ":" lists them too and writes one's instructions
//! (`skill_text.rs`). Arrows move the
//! highlight, Enter or Tab picks, Escape closes; Shift+Enter is a new line, as
//! without a menu. Unlike upstream, Enter picks after ":", or after a "$"
//! alone, only once an arrow moved the highlight: a French sentence often ends
//! with the one, and a price with the other. "#" lists the
//! project's pull requests and inserts a reference to one. `/fork`, `/clear`,
//! `/usage-limits` and `/compact` are listed where they can run
//! (`composer/commands.rs`). Not ported: the exact-number pull request lookup.
use eframe::egui::{self, CornerRadius, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2};
use serde_json::{Value, json};

use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::{cite, widgets};

mod models;
mod projects;
mod skill_text;
pub(crate) mod workspace_catalog;

pub(crate) use projects::{fold, fold_letter};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TriggerKind {
    Path,
    PullRequest,
    Slash,
    /// `$`: a skill's name.
    Skill,
    /// `:`: a skill's instructions.
    SkillText,
}

/// An active trigger: its kind, query and character range in the
/// composer's display text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Trigger {
    pub kind: TriggerKind,
    pub query: String,
    pub start: usize,
    pub end: usize,
}

/// Whether what is written may as well be the end of a message, a sentence's `:` or a price's `$`:
/// Enter then sends it, unless an arrow chose in the menu.
fn arrow_chooses(trigger: &Trigger) -> bool {
    match trigger.kind {
        TriggerKind::SkillText => true,
        TriggerKind::Skill => trigger.query.is_empty(),
        _ => false,
    }
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\t' | '\r') || cite::placeholder_index(c).is_some()
}

/// `\p{Sc}`: currency symbols.
pub(crate) fn is_currency(c: char) -> bool {
    matches!(
        c,
        '$' | '¢'
            | '£'
            | '¤'
            | '¥'
            | '֏'
            | '؋'
            | '৲'
            | '৳'
            | '฿'
            | '៛'
            | '﷼'
            | '＄'
            | '￠'
            | '￡'
            | '￥'
            | '￦'
    ) || ('\u{20A0}'..='\u{20C0}').contains(&c)
}

/// `detectComposerTrigger` (without "#" pull requests), over characters.
pub(crate) fn detect_trigger(text: &str, cursor: usize) -> Option<Trigger> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let line_start = chars[..cursor]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let line: String = chars[line_start..cursor].iter().collect();
    if let Some(query) = line.strip_prefix('/')
        && !query.chars().any(char::is_whitespace)
    {
        return Some(Trigger {
            kind: TriggerKind::Slash,
            query: query.to_owned(),
            start: line_start,
            end: cursor,
        });
    }
    let token_start = chars[..cursor]
        .iter()
        .rposition(|c| is_space(*c))
        .map_or(0, |i| i + 1);
    let token: String = chars[token_start..cursor].iter().collect();
    // `#` then a letter or digit and letters, digits, `_` or `-`.
    if let Some(rest) = token.strip_prefix('#')
        && (rest.is_empty()
            || (rest.starts_with(char::is_alphanumeric)
                && rest
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '-')))
    {
        return Some(Trigger {
            kind: TriggerKind::PullRequest,
            query: rest.to_owned(),
            start: token_start,
            end: cursor,
        });
    }
    let mut rest = token.chars();
    let first = rest.next()?;
    // `COLON_SKILL_TRIGGER_PATTERN`: ":" alone or before a letter, a digit, `_` or `-`.
    let named = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
    let kind = if is_currency(first) {
        TriggerKind::Skill
    } else if first == ':' && rest.next().is_none_or(named) {
        TriggerKind::SkillText
    } else if first == '@' {
        TriggerKind::Path
    } else {
        return None;
    };
    Some(Trigger {
        kind,
        query: token.chars().skip(1).collect(),
        start: token_start,
        end: cursor,
    })
}

/// `normalizeSearchQuery` with a leading pattern of `strip` characters.
fn normalize_query(query: &str, strip: impl Fn(char) -> bool) -> String {
    query.trim().trim_start_matches(strip).to_lowercase()
}

/// `scoreSubsequenceMatch`.
fn subsequence_score(value: &str, query: &str) -> Option<i64> {
    let value: Vec<char> = value.chars().collect();
    let query: Vec<char> = query.chars().collect();
    if query.is_empty() {
        return Some(0);
    }
    let (mut q, mut first, mut previous, mut gaps) = (0, None, None, 0i64);
    for (i, c) in value.iter().enumerate() {
        if *c != query[q] {
            continue;
        }
        let start = *first.get_or_insert(i);
        if let Some(p) = previous {
            gaps += (i - p - 1) as i64;
        }
        previous = Some(i);
        q += 1;
        if q == query.len() {
            let span = (i - start + 1 - query.len()) as i64;
            let length = (value.len() - query.len()).min(64) as i64;
            return Some(start as i64 * 2 + gaps * 3 + span + length);
        }
    }
    None
}

#[derive(Default)]
struct Bases {
    exact: i64,
    prefix: Option<i64>,
    boundary: Option<i64>,
    includes: Option<i64>,
    fuzzy: Option<i64>,
    markers: &'static [&'static str],
}

/// `scoreQueryMatch` (inputs already trimmed and lowercased).
fn score_match(value: &str, query: &str, bases: &Bases) -> Option<i64> {
    if value.is_empty() || query.is_empty() {
        return None;
    }
    let penalty = (value.chars().count().saturating_sub(query.chars().count())).min(64) as i64;
    if value == query {
        return Some(bases.exact);
    }
    if let Some(base) = bases.prefix
        && value.starts_with(query)
    {
        return Some(base + penalty);
    }
    if let Some(base) = bases.boundary {
        let markers: &[&str] = if bases.markers.is_empty() {
            &[" ", "-", "_", "/"]
        } else {
            bases.markers
        };
        let index = markers
            .iter()
            .filter_map(|m| {
                value
                    .find(&format!("{m}{query}"))
                    .map(|i| value[..i].chars().count() + m.chars().count())
            })
            .min();
        if let Some(index) = index {
            return Some(base + index as i64 * 2 + penalty);
        }
    }
    if let Some(base) = bases.includes
        && let Some(i) = value.find(query)
    {
        return Some(base + value[..i].chars().count() as i64 * 2 + penalty);
    }
    bases
        .fuzzy
        .and_then(|base| subsequence_score(value, query).map(|s| base + s))
}

/// `ProviderSkillSourceKind` (`resolveProviderSkillSourceKind`).
fn skill_source(skill: &Value) -> &'static str {
    let path = skill["path"]
        .as_str()
        .unwrap_or_default()
        .replace('\\', "/");
    if path.contains("/.codex/plugins/") || path.contains("/.agents/plugins/") {
        return "App";
    }
    match skill["scope"]
        .as_str()
        .map(|s| s.trim().to_lowercase())
        .as_deref()
    {
        Some("repo" | "repository") => "Repo",
        Some("project" | "workspace" | "local") => "Project",
        Some("user" | "personal") => "Personal",
        Some("system") => "System",
        _ => "Provider",
    }
}

fn source_icon(source: &str) -> &'static str {
    match source {
        "App" => "blocks",
        "Repo" | "Project" => "folder",
        "Personal" => "user-round",
        "System" => "settings",
        _ => "package",
    }
}

/// `formatProviderSkillDisplayName`.
fn skill_display_name(skill: &Value) -> String {
    if let Some(name) = skill["displayName"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        return name.to_owned();
    }
    title_case(skill["name"].as_str().unwrap_or_default())
}

/// `titleCaseWords`: words split on spaces, `:`, `_` and `-`, capitalized.
pub(crate) fn title_case(name: &str) -> String {
    name.split([' ', ':', '_', '-', '\t', '\n'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `scoreProviderSkill`.
fn skill_score(skill: &Value, query: &str) -> Option<i64> {
    let lower = |key: &str| skill[key].as_str().unwrap_or_default().to_lowercase();
    let name = lower("name");
    let label = skill_display_name(skill).to_lowercase();
    let tiers = |exact, prefix, boundary, includes| Bases {
        exact,
        prefix: Some(prefix),
        boundary,
        includes: Some(includes),
        ..Default::default()
    };
    [
        score_match(
            &name,
            query,
            &Bases {
                fuzzy: Some(100),
                markers: &["-", "_", "/"],
                ..tiers(0, 2, Some(4), 6)
            },
        ),
        score_match(
            &label,
            query,
            &Bases {
                fuzzy: Some(110),
                ..tiers(1, 3, Some(5), 7)
            },
        ),
        score_match(
            &lower("shortDescription"),
            query,
            &tiers(20, 22, Some(24), 26),
        ),
        score_match(&lower("description"), query, &tiers(30, 32, Some(34), 36)),
        score_match(&lower("scope"), query, &tiers(40, 42, None, 44)),
    ]
    .into_iter()
    .flatten()
    .min()
}

/// Skills a pick can start (`isProviderSkillUserInvocable`), one per name.
fn invocable_skills(skills: &[Value]) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    skills
        .iter()
        .filter(|s| s["enabled"] == true && s["userInvocable"] != false)
        .filter(|s| seen.insert(s["name"].as_str().unwrap_or_default().trim().to_lowercase()))
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ItemKind {
    Path {
        path: String,
        directory: bool,
    },
    Builtin(&'static str),
    ProviderCommand(String),
    Skill {
        name: String,
        source: &'static str,
    },
    PullRequest(Box<Value>),
    /// Another thread (`composerThreadItems`).
    Thread {
        thread_id: String,
    },
    Model {
        /// The agent that runs it, and the driver behind.
        instance: String,
        driver: String,
        model: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub id: String,
    pub kind: ItemKind,
    pub label: String,
    pub description: String,
}

/// The menu's highlight and dismissal, kept between frames.
#[derive(Default)]
pub(crate) struct MenuState {
    highlighted: Option<(String, String)>,
    dismissed: Option<String>,
    /// The trigger and items shown last frame, for the keys of this one.
    shown: Option<(Trigger, Vec<Item>, bool)>,
    /// Where it was drawn.
    place: Option<Rect>,
    /// What the skill chips' names were built from.
    skills_key: Option<(String, usize, Option<String>, Option<String>)>,
    /// Those names, while another thread's are the ones in use (`cite::skill_meta`).
    skills: std::collections::HashMap<String, cite::SkillMeta>,
    /// `pullRequests.list` answers by (project, text query).
    pr_lists: std::collections::HashMap<String, Result<Value, String>>,
    pr_requested: std::collections::HashSet<String>,
    /// What `/clear` asked, by thread.
    pub(crate) fresh: crate::ui::composer::FreshSessions,
    /// What the agents suggest to ask next, by thread.
    pub(crate) suggestions: crate::ui::composer::PromptSuggestions,
    /// The skills whose instructions are read for a composer.
    skill_texts: skill_text::SkillTexts,
    /// The folders whose skills and commands the server was asked for.
    asked: workspace_catalog::Asked,
}

impl MenuState {
    /// Exchanges the menu of the thread being drawn with that of another. The pull requests stay,
    /// for both: they are kept by project, and are answered outside a thread's drawing. So does
    /// what is kept by thread.
    pub(crate) fn trade(&mut self, other: &mut Self) {
        std::mem::swap(self, other);
        std::mem::swap(&mut self.pr_lists, &mut other.pr_lists);
        std::mem::swap(&mut self.pr_requested, &mut other.pr_requested);
        std::mem::swap(&mut self.skills, &mut other.skills);
        std::mem::swap(&mut self.fresh, &mut other.fresh);
        std::mem::swap(&mut self.suggestions, &mut other.suggestions);
        std::mem::swap(&mut self.skill_texts, &mut other.skill_texts);
        std::mem::swap(&mut self.asked, &mut other.asked);
        cite::trade_skill_metas(&mut other.skills);
    }
}

fn search_key(trigger: &Trigger) -> String {
    format!("{:?}:{}", trigger.kind, trigger.query.trim().to_lowercase())
}

/// `composerFileLinkBasename`, `serializeComposerFileLink`.
pub(crate) fn file_link(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let mut label = String::new();
    for c in name.chars() {
        match c {
            // An escaped bracket could open a formula.
            '[' => label.push_str("&#91;"),
            ']' => label.push_str("&#93;"),
            '\\' | '*' | '_' | '~' | '&' | '`' | '<' => label.extend(['\\', c]),
            c => label.push(c),
        }
    }
    let mut destination = String::new();
    for c in path.chars() {
        match c {
            '(' => destination.push_str("%28"),
            ')' => destination.push_str("%29"),
            '&' => destination.push_str("%26"),
            '#' => destination.push_str("%23"),
            '?' => destination.push_str("%3F"),
            '\\' => destination.push_str("%5C"),
            // `encodeURI` keeps these as they are.
            c if c.is_ascii_alphanumeric() || ";,/:@=+$-_.!~*'".contains(c) => destination.push(c),
            c => {
                let mut buffer = [0; 4];
                for byte in c.encode_utf8(&mut buffer).bytes() {
                    destination.push_str(&format!("%{byte:02X}"));
                }
            }
        }
    }
    format!("[{label}]({destination})")
}

impl App {
    /// The selected provider's entry in the server config.
    pub(crate) fn composer_provider(&self, draft: bool) -> Option<&Value> {
        let instance = self.composer_model_selection(draft).instance_id;
        self.providers()
            .iter()
            .find(|p| p["instanceId"] == instance.as_str())
    }

    /// `resolveProviderSkillsForCwd` / `resolveProviderSlashCommandsForCwd`.
    pub(crate) fn provider_list(&self, draft: bool, key: &str) -> Vec<Value> {
        let Some(provider) = self.composer_provider(draft) else {
            return Vec::new();
        };
        let cwd = self.workspace_cwd();
        let snapshot = provider["workspaceSnapshots"]
            .as_array()
            .and_then(|s| s.iter().find(|s| cwd.as_deref() == s["cwd"].as_str()));
        snapshot
            .map_or(&provider[key], |s| &s[key])
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Names the composer's skill chips after the selected provider's
    /// skills, rebuilt when those change.
    pub(crate) fn refresh_skill_metas(&mut self, draft: bool) {
        let skills = self.provider_list(draft, "skills");
        let key = (
            self.composer_model_selection(draft).instance_id,
            skills.len(),
            skills.first().map(|s| s["name"].to_string()),
            skills.last().map(|s| s["name"].to_string()),
        );
        if self.command_menu.skills_key.as_ref() == Some(&key) {
            return;
        }
        let mut metas = skills
            .iter()
            .filter_map(|skill| {
                let name = skill["name"].as_str()?.to_owned();
                let text = |key: &str| {
                    skill[key]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                };
                let meta = cite::SkillMeta {
                    label: skill_display_name(skill),
                    description: text("shortDescription").or_else(|| text("description")),
                    path: text("path"),
                };
                Some((name, meta))
            })
            .collect();
        cite::trade_skill_metas(&mut metas);
        self.command_menu.skills_key = Some(key);
    }

    /// The project and repository a `#` lists pull requests of, when the
    /// environment offers them (`supportsPullRequests`, the project's
    /// `sourceControlRepositorySelector`).
    fn pull_request_scope(&self, draft: bool) -> Option<(String, String)> {
        if self.state.config["environment"]["capabilities"]["pullRequests"] != true {
            return None;
        }
        let project = if draft {
            self.draft_project()
        } else {
            let thread = self.current_thread()?;
            self.state.project(&thread.project_id).cloned()
        }?;
        let repository = repository_selector(project.repository_identity.as_ref()?)?;
        Some((project.id, repository))
    }

    /// `#` items: the project's pull requests (`pullRequests.list`, all
    /// states, 99), by number while the query is digits
    /// (`filterComposerPullRequestMatches`), else searched and ranked
    /// (`rankPullRequestMatches`); 12 at most.
    fn pull_request_items(&mut self, trigger: &Trigger, draft: bool) -> (Vec<Item>, bool) {
        let Some((project, repository)) = self.pull_request_scope(draft) else {
            return (Vec::new(), false);
        };
        let query = trigger.query.trim().to_owned();
        let numeric = query.chars().all(|c| c.is_ascii_digit());
        let text_query = if numeric {
            String::new()
        } else {
            query.clone()
        };
        let key = format!("{project}\0{text_query}");
        if !self.command_menu.pr_requested.contains(&key) {
            self.command_menu.pr_requested.insert(key.clone());
            let mut input = json!({"state": "all", "projectId": project, "limit": 99});
            if !text_query.is_empty() {
                input["query"] = json!(text_query);
            }
            self.send_request(format!("composer-prs:{key}"), "pullRequests.list", input);
        }
        let Some(Ok(list)) = self.command_menu.pr_lists.get(&key) else {
            return (Vec::new(), !self.command_menu.pr_lists.contains_key(&key));
        };
        let repository = repository.trim().to_lowercase();
        let ours = |entry: &&Value| {
            entry["projectId"] == project.as_str()
                && entry["repository"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase()
                    == repository
        };
        let entries: Vec<&Value> = list["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(ours)
            .collect();
        let updated = |e: &Value| e["updatedAt"].as_str().unwrap_or_default().to_owned();
        let mut matches: Vec<&Value> = if numeric {
            let mut seen = std::collections::HashSet::new();
            let mut found: Vec<&Value> = entries
                .into_iter()
                .filter(|e| {
                    e["number"]
                        .as_u64()
                        .is_some_and(|n| n.to_string().contains(&query))
                })
                .filter(|e| seen.insert(e["number"].as_u64()))
                .collect();
            let exact =
                |e: &Value| e["number"].as_u64().map(|n| n.to_string()) == Some(query.clone());
            found.sort_by(|a, b| {
                exact(b)
                    .cmp(&exact(a))
                    .then_with(|| updated(b).cmp(&updated(a)))
            });
            found
        } else {
            let searches_on_host = |e: &Value| {
                list["providers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|p| p["host"] == e["host"] && p["searchesOnHost"] == true)
            };
            let mut found: Vec<&Value> = entries
                .into_iter()
                .filter(|e| searches_on_host(e) || matches_pull_request(e, &query))
                .collect();
            found.sort_by(|a, b| {
                score_pull_request(b, &query)
                    .cmp(&score_pull_request(a, &query))
                    .then_with(|| updated(b).cmp(&updated(a)))
            });
            found
        };
        matches.truncate(12);
        let items = matches
            .into_iter()
            .map(|entry| Item {
                id: format!(
                    "pull-request:{project}:{}:{}",
                    entry["repository"].as_str().unwrap_or_default(),
                    entry["number"]
                ),
                kind: ItemKind::PullRequest(Box::new(entry.clone())),
                label: format!("#{}", entry["number"]),
                description: entry["title"].as_str().unwrap_or_default().to_owned(),
            })
            .collect();
        (items, false)
    }

    /// A `pullRequests.list` answer for the `#` menu, a skill's instructions for `:`, or an agent's
    /// suggestion for the empty composer; `false` for other keys.
    pub(crate) fn command_menu_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if self.prompt_suggestion_result(key, result) || self.skill_text_result(key, result) {
            return true;
        }
        let Some(list_key) = key.strip_prefix("composer-prs:") else {
            return false;
        };
        self.command_menu
            .pr_lists
            .insert(list_key.to_owned(), result.clone());
        true
    }

    /// The menu's text without items (`composerMenuEmptyState`).
    fn menu_empty_text(&self, trigger: &Trigger, loading: bool, draft: bool) -> String {
        if loading {
            return match trigger.kind {
                TriggerKind::Skill | TriggerKind::SkillText => "Searching workspace skills...",
                TriggerKind::PullRequest => "Finding pull request...",
                _ => "Searching workspace files...",
            }
            .to_owned();
        }
        match trigger.kind {
            TriggerKind::Skill | TriggerKind::SkillText => {
                "No skills found. Try / to browse provider commands.".into()
            }
            TriggerKind::Path => "No matching files or folders.".into(),
            TriggerKind::Slash => "No matching command.".into(),
            TriggerKind::PullRequest => {
                let Some((project, _)) = self.pull_request_scope(draft) else {
                    return "Pull requests are not available for this project.".into();
                };
                let query = trigger.query.trim();
                let text_query = if query.chars().all(|c| c.is_ascii_digit()) {
                    ""
                } else {
                    query
                };
                let failed = match self
                    .command_menu
                    .pr_lists
                    .get(&format!("{project}\0{text_query}"))
                {
                    Some(Err(_)) => true,
                    Some(Ok(list)) => list["errors"].as_array().is_some_and(|errors| {
                        errors.iter().any(|e| e["projectId"] == project.as_str())
                    }),
                    None => false,
                };
                if failed {
                    "Pull requests could not be read for this project.".into()
                } else if trigger.query.is_empty() {
                    "No pull requests found in this repository.".into()
                } else {
                    format!("No pull request matches {}.", trigger.query)
                }
            }
        }
    }

    /// The items for a trigger, and whether they are still loading.
    pub(super) fn menu_items(&mut self, trigger: &Trigger, draft: bool) -> (Vec<Item>, bool) {
        match trigger.kind {
            TriggerKind::PullRequest => self.pull_request_items(trigger, draft),
            TriggerKind::Path => {
                let query = trigger.query.trim();
                // Threads whose title has the query, newest first, before
                // the files; a bare `@` stays a file picker.
                let lower = query.to_lowercase();
                let hidden = if query.is_empty() {
                    Default::default()
                } else {
                    self.tag_hidden_threads()
                };
                let mut threads: Vec<_> = self
                    .state
                    .threads
                    .iter()
                    .filter(|_| !query.is_empty())
                    .filter(|t| !hidden.contains(t.id.as_str()))
                    .filter(|t| t.archived_at.is_none() && t.deleted_at.is_none())
                    .filter(|t| self.selected.as_deref() != Some(t.id.as_str()))
                    // The open thread's own side chats too, once written in.
                    .filter(|t| {
                        t.is_listed()
                            || t.is_side_chat()
                                && t.latest_user_message_at.is_some()
                                && self.selected.is_some()
                                && t.lineage.parent_thread_id == self.selected
                    })
                    .filter(|t| t.title.to_lowercase().contains(&lower))
                    .collect();
                threads.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                let mut items: Vec<Item> = threads
                    .into_iter()
                    .take(5)
                    .map(|t| Item {
                        id: format!("thread:{}", t.id),
                        label: t.title.clone(),
                        description: if t.is_side_chat() {
                            "Side chat".into()
                        } else {
                            "Thread".into()
                        },
                        kind: ItemKind::Thread {
                            thread_id: t.id.clone(),
                        },
                    })
                    .collect();
                items.extend(self.model_items(query, draft));
                items.extend(self.project_items(query));
                let Some(cwd) = self.workspace_cwd().filter(|_| !query.is_empty()) else {
                    return (items, false);
                };
                let found = match self.composer_path_search(&cwd, query) {
                    None => return (items, true),
                    Some(found) => found.unwrap_or_default(),
                };
                items.extend(found.into_iter().map(|(path, directory)| {
                    let (folder, name) = path
                        .rsplit_once('/')
                        .map_or(("", path.as_str()), |(f, n)| (f, n));
                    Item {
                        id: format!("path:{directory}:{path}"),
                        label: name.to_owned(),
                        description: folder.to_owned(),
                        kind: ItemKind::Path {
                            path: path.clone(),
                            directory,
                        },
                    }
                }));
                (items, false)
            }
            TriggerKind::Slash => (self.slash_items(trigger, draft), false),
            TriggerKind::Skill | TriggerKind::SkillText => {
                let mut skills = invocable_skills(&self.provider_list(draft, "skills"));
                if trigger.kind == TriggerKind::SkillText {
                    skills.retain(skill_text::has_file);
                }
                let query = normalize_query(&trigger.query, is_currency);
                let mut ranked: Vec<(i64, String, Value)> = skills
                    .into_iter()
                    .filter_map(|skill| {
                        let score = if query.is_empty() {
                            0
                        } else {
                            skill_score(&skill, &query)?
                        };
                        let tie = format!(
                            "{}\0{}",
                            skill_display_name(&skill).to_lowercase(),
                            skill["name"].as_str().unwrap_or_default()
                        );
                        Some((score, tie, skill))
                    })
                    .collect();
                if !query.is_empty() {
                    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                }
                let items = ranked
                    .into_iter()
                    .map(|(_, _, skill)| {
                        skill_item(&skill, skill_display_name(&skill), "Run provider skill")
                    })
                    .collect();
                (items, false)
            }
        }
    }

    /// `/` items: built-ins, provider commands (at the prompt's start) and
    /// skills, ranked by `searchSlashCommandItems`.
    fn slash_items(&self, trigger: &Trigger, draft: bool) -> Vec<Item> {
        let mut items = vec![Item {
            id: "slash:model".into(),
            kind: ItemKind::Builtin("model"),
            label: "/model".into(),
            description: "Switch response model for this thread".into(),
        }];
        if self.side_chat_offered() {
            // Why none can start now takes the place of what it does.
            let blocked = self.side_chat_blocked();
            for (command, does) in [
                ("side", "Ask a side question in a new side chat"),
                ("btw", "Same as /side"),
            ] {
                items.push(Item {
                    id: format!("slash:{command}"),
                    kind: ItemKind::Builtin(command),
                    label: format!("/{command}"),
                    description: blocked.unwrap_or(does).to_owned(),
                });
            }
        }
        if self.plan_mode_enabled(draft) {
            items.push(Item {
                id: "slash:plan".into(),
                kind: ItemKind::Builtin("plan"),
                label: "/plan".into(),
                description: "Switch this thread into plan mode".into(),
            });
            items.push(Item {
                id: "slash:default".into(),
                kind: ItemKind::Builtin("default"),
                label: "/default".into(),
                description: "Switch this thread back to normal build mode".into(),
            });
        }
        // `isTriggerAtPromptStart`: nothing but blanks before it.
        let mut before = self.composer.chars().take(trigger.start);
        let at_start = before.all(char::is_whitespace);
        let fresh = at_start && !draft && self.fresh_session_offered();
        for (command, does, offered) in [
            (
                "fork",
                "Fork from the last response",
                at_start && !draft && self.fork_offered(),
            ),
            (
                "clear",
                "Start a fresh session; earlier messages stay visible",
                fresh,
            ),
            (
                "usage-limits",
                "Show this provider's usage limits",
                at_start && self.limits_offered(draft),
            ),
        ] {
            if offered {
                items.push(Item {
                    id: format!("slash:{command}"),
                    kind: ItemKind::Builtin(command),
                    label: format!("/{command}"),
                    description: does.into(),
                });
            }
        }
        let skills = if self.client_setting("showSkillsInSlashMenu") == false {
            Vec::new()
        } else {
            invocable_skills(&self.provider_list(draft, "skills"))
        };
        let skill_names: std::collections::HashSet<String> = skills
            .iter()
            .map(|s| s["name"].as_str().unwrap_or_default().trim().to_lowercase())
            .collect();
        if at_start {
            let compact = self.compact_offered(trigger, draft);
            for command in self.provider_list(draft, "slashCommands") {
                let name = command["name"].as_str().unwrap_or_default().to_owned();
                if name.is_empty() || skill_names.contains(&name.trim().to_lowercase()) {
                    continue;
                }
                // The client's own take the place of the agent's: its `/clear` would clear a
                // session that the server still takes for the thread's.
                let hidden = match &*name {
                    "compact" => !compact,
                    "clear" => fresh,
                    "fork" | "usage-limits" => true,
                    _ => false,
                };
                if hidden {
                    continue;
                }
                let description = command["description"]
                    .as_str()
                    .or(command["input"]["hint"].as_str())
                    .unwrap_or("Run provider command")
                    .to_owned();
                items.push(Item {
                    id: format!("provider-slash-command:{name}"),
                    kind: ItemKind::ProviderCommand(name.clone()),
                    label: format!("/{name}"),
                    description,
                });
            }
        }
        for skill in &skills {
            let name = skill["name"].as_str().unwrap_or_default();
            items.push(skill_item(skill, format!("/skill:{name}"), ""));
        }
        let query = normalize_query(&trigger.query, |c| c == '/');
        if query.is_empty() {
            return items;
        }
        let mut ranked: Vec<(i64, String, Item)> = items
            .into_iter()
            .filter_map(|item| {
                let (score, tie) = match &item.kind {
                    ItemKind::Skill { name, .. } => {
                        let skill = skills.iter().find(|s| s["name"] == name.as_str())?;
                        let skill_query = query.strip_prefix("skill:").unwrap_or(&query);
                        let score = if query == "skill" || skill_query.is_empty() {
                            Some(0)
                        } else {
                            skill_score(skill, skill_query)
                        }
                        .or_else(|| "skill".starts_with(&query).then_some(i64::MAX))?;
                        (score, format!("2\0{name}"))
                    }
                    ItemKind::Builtin(command) => (
                        command_score(command, &item.description, &query)?,
                        format!("0\0{command}"),
                    ),
                    ItemKind::ProviderCommand(command) => (
                        command_score(command, &item.description, &query)?,
                        format!("1\0{command}"),
                    ),
                    ItemKind::Path { .. }
                    | ItemKind::PullRequest(_)
                    | ItemKind::Thread { .. }
                    | ItemKind::Model { .. } => return None,
                };
                Some((score, tie, item))
            })
            .collect();
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        ranked.into_iter().map(|(_, _, item)| item).collect()
    }

    /// The trigger at the composer's caret, and its items; None while the
    /// composer is unfocused or the menu was dismissed for this query.
    fn current_menu(
        &mut self,
        ui: &Ui,
        editor_id: egui::Id,
        draft: bool,
    ) -> Option<(Trigger, Vec<Item>, bool)> {
        if !ui.memory(|m| m.has_focus(editor_id)) {
            return None;
        }
        let caret = egui::TextEdit::load_state(ui.ctx(), editor_id)
            .and_then(|state| state.cursor.char_range())
            .filter(|range| range.primary == range.secondary)?
            .primary
            .index
            .0;
        let display = cite::collapse(&self.composer).display;
        let trigger = detect_trigger(&display, caret)?;
        if self.command_menu.dismissed.as_deref() == Some(search_key(&trigger).as_str()) {
            return None;
        }
        self.command_menu.dismissed = None;
        let (items, mut loading) = self.menu_items(&trigger, draft);
        if matches!(trigger.kind, TriggerKind::Skill | TriggerKind::SkillText) {
            loading |= self.looks_for_skills(draft);
        }
        Some((trigger, items, loading))
    }

    /// The highlighted item, which Enter picks (`resolveComposerMenuActiveItemId`): the first one
    /// until an arrow or the pointer moves. Where [`arrow_chooses`], none until an arrow does, for
    /// Enter then sends what is written.
    fn active_item<'a>(&self, trigger: &Trigger, items: &'a [Item]) -> Option<&'a Item> {
        let key = search_key(trigger);
        let highlighted = self.command_menu.highlighted.as_ref();
        let chosen = highlighted
            .filter(|(k, _)| *k == key)
            .and_then(|(_, id)| items.iter().find(|i| i.id == *id));
        if arrow_chooses(trigger) {
            chosen
        } else {
            chosen.or(items.first())
        }
    }

    /// A click on the menu would take the keyboard off the prompt, and the menu with it, in the
    /// frame of its release, before the row knows of it.
    fn keep_keyboard_from_menu(&self, ui: &Ui, editor_id: egui::Id) {
        // The release has no origin any more.
        let pressed = ui.input(|i| {
            let pointer = &i.pointer;
            let released = pointer.any_released().then(|| pointer.interact_pos());
            pointer.press_origin().or(released.flatten())
        });
        let place = self
            .command_menu
            .place
            .filter(|_| self.command_menu.shown.is_some());
        if place
            .zip(pressed)
            .is_some_and(|(place, at)| place.contains(at))
        {
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
    }

    /// Before the editor: the menu's keys.
    pub(crate) fn command_menu_keys(&mut self, ui: &mut Ui, editor_id: egui::Id, draft: bool) {
        let Some((trigger, items, _)) = self.command_menu.shown.clone() else {
            return;
        };
        if !ui.memory(|m| m.has_focus(editor_id)) {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.command_menu.dismissed = Some(search_key(&trigger));
            self.command_menu.shown = None;
            return;
        }
        // With Shift they are the editor's (`composerCommandKey.ts`).
        let pressed = |key| crate::ui::composer::takes_unshifted(ui, key);
        for (key, step) in [(Key::ArrowDown, 1isize), (Key::ArrowUp, -1)] {
            if !items.is_empty() && pressed(key) {
                let current = self
                    .active_item(&trigger, &items)
                    .and_then(|a| items.iter().position(|i| i.id == a.id));
                let len = items.len() as isize;
                let index = match current {
                    Some(i) => (i as isize + step).rem_euclid(len),
                    None if step > 0 => 0,
                    None => len - 1,
                };
                self.command_menu.highlighted =
                    Some((search_key(&trigger), items[index as usize].id.clone()));
            }
        }
        let active = self.active_item(&trigger, &items);
        let picked = if let Some(item) = active
            && pressed(Key::Enter)
        {
            Some(item)
        } else if let Some(item) = active.or(items.first())
            && pressed(Key::Tab)
        {
            // Tab would give the keyboard to the next control too.
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            Some(item)
        } else {
            None
        };
        if let Some(item) = picked.cloned() {
            self.pick_command_item(ui.ctx(), editor_id, &trigger, &item, draft);
        }
    }

    /// `onSelectComposerItem`: the trigger replaced by the item's text, or
    /// a built-in run.
    fn pick_command_item(
        &mut self,
        ctx: &egui::Context,
        editor_id: egui::Id,
        trigger: &Trigger,
        item: &Item,
        draft: bool,
    ) {
        let mut run = None;
        let replacement = match &item.kind {
            ItemKind::Path { path, .. } => format!("{} ", file_link(path)),
            ItemKind::ProviderCommand(name) => format!("/{name} "),
            ItemKind::Skill { name, .. } if trigger.kind == TriggerKind::SkillText => {
                return self.read_skill_text(ctx, trigger, name, draft);
            }
            ItemKind::Skill { name, .. } => format!("${name} "),
            ItemKind::Model {
                instance, model, ..
            } => format!("{} ", models::model_mention(instance, model)),
            ItemKind::PullRequest(entry) => {
                // `buildPullRequestReferenceContext` as an inline reference.
                let record = crate::ui::composer_context::pull_request_record(entry);
                let reference = crate::ui::composer_context::format_reference(
                    "review-comment",
                    record["contextId"].as_str().unwrap_or_default(),
                    record["label"].as_str().unwrap_or_default(),
                );
                self.composer_contexts.push(record);
                format!("{reference} ")
            }
            ItemKind::Thread { thread_id } => {
                // The live title; a thread gone meanwhile adds nothing.
                let Some(title) = self
                    .state
                    .threads
                    .iter()
                    .find(|t| &t.id == thread_id)
                    .map(|t| t.title.clone())
                else {
                    return;
                };
                let environment = self.state.config["environment"]["environmentId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let record =
                    crate::ui::composer_context::thread_record(thread_id, &environment, &title);
                let id = record["contextId"].as_str().unwrap_or_default().to_owned();
                let reference = crate::ui::composer_context::format_reference(
                    "thread",
                    &id,
                    record["label"].as_str().unwrap_or_default(),
                );
                if !self
                    .composer_contexts
                    .iter()
                    .any(|r| r["contextId"] == id.as_str())
                {
                    self.composer_contexts.push(record);
                }
                format!("{reference} ")
            }
            ItemKind::Builtin(command @ ("side" | "btw")) => {
                if self.side_chat_blocked().is_some() {
                    return;
                }
                format!("/{command} ")
            }
            ItemKind::Builtin(command) => {
                match *command {
                    "model" => self.open_menu = Some("model-picker".into()),
                    "clear" | "fork" | "usage-limits" => run = Some(*command),
                    mode => {
                        let key = self.composer_key(draft);
                        self.composer_interaction.insert(key, mode.into());
                    }
                }
                String::new()
            }
        };
        let (before, after) = replaced(&self.composer, trigger, &replacement);
        self.write_around_caret(ctx, editor_id, before, &after);
        // Once it left the composer: a fork opens another thread.
        if let Some(command) = run {
            self.run_slash_command(command, draft);
        }
    }

    /// The prompt becomes `before`, the caret, then `after`; nothing is highlighted any more.
    fn write_around_caret(
        &mut self,
        ctx: &egui::Context,
        editor_id: egui::Id,
        before: String,
        after: &str,
    ) {
        crate::ui::composer::caret_at_end(ctx, editor_id, &before);
        self.composer = before + after;
        self.command_menu.highlighted = None;
        self.command_menu.shown = None;
    }

    /// After the editor: the menu for this frame's text, drawn attached
    /// above the composer `surface` (`ComposerCommandMenuLayer`).
    pub(crate) fn composer_command_menu(
        &mut self,
        ui: &mut Ui,
        surface: Rect,
        editor_id: egui::Id,
        draft: bool,
    ) {
        self.settle_skill_text(ui.ctx(), editor_id, draft);
        self.keep_keyboard_from_menu(ui, editor_id);
        let current = self.current_menu(ui, editor_id, draft);
        self.follow_workspace_catalog(draft, current.is_some());
        // What an arrow chose goes with its menu: another word that is searched alike, as each `:`
        // that ends a sentence, chooses anew.
        let place = |menu: &Trigger| (menu.kind, menu.start);
        if current.as_ref().map(|(t, ..)| place(t))
            != self.command_menu.shown.as_ref().map(|(t, ..)| place(t))
        {
            self.command_menu.highlighted = None;
        }
        if current.as_ref().map(|(t, i, l)| (t, i, l))
            != self.command_menu.shown.as_ref().map(|(t, i, l)| (t, i, l))
        {
            ui.ctx().request_repaint();
        }
        self.command_menu.shown = current.clone();
        let Some((trigger, items, loading)) = current else {
            return;
        };
        const ROW: f32 = 28.0;
        const OVERLAP: f32 = crate::ui::requests_panel::OVERLAP;
        let content = if items.is_empty() {
            14.0 + 16.0 + 28.0
        } else {
            (items.len() as f32 * ROW + 16.0).min(288.0)
        };
        let rect = Rect::from_min_max(
            Pos2::new(
                surface.left() + 22.0,
                surface.top() + OVERLAP - content - OVERLAP,
            ),
            Pos2::new(surface.right() - 22.0, surface.top() + OVERLAP),
        );
        self.command_menu.place = Some(rect);
        let empty_text = self.menu_empty_text(&trigger, loading, draft);
        let active = self.active_item(&trigger, &items).map(|i| i.id.clone());
        let mut picked = None;
        let mut hovered = None;
        egui::Area::new(ui.id().with("composer-command-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                crate::ui::requests_panel::plan_banner_surface(ui, rect);
                let body =
                    Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.bottom() - OVERLAP));
                if items.is_empty() {
                    widgets::text(
                        ui,
                        Pos2::new(body.left() + 20.0, body.top() + 14.0),
                        &empty_text,
                        font(12.0, Weight::Regular),
                        theme::secondary_label(),
                        16.0,
                    );
                    return;
                }
                let list = body.shrink(8.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
                child.set_clip_rect(list.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical()
                    .id_salt(("composer-command-list", search_key(&trigger)))
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        let top = ui.max_rect().top();
                        for (index, item) in items.iter().enumerate() {
                            let row = Rect::from_min_size(
                                Pos2::new(list.left(), top + index as f32 * ROW),
                                Vec2::new(list.width(), ROW),
                            );
                            let response = ui.interact(
                                row,
                                ui.id().with(("command-item", &item.id)),
                                Sense::click(),
                            );
                            // Where Enter would send, only an arrow says what it takes.
                            if !arrow_chooses(&trigger)
                                && response.hovered()
                                && ui.input(|i| i.pointer.delta() != Vec2::ZERO)
                            {
                                hovered = Some(item.id.clone());
                            }
                            if response.clicked() {
                                picked = Some(item.clone());
                            }
                            let is_active = active.as_deref() == Some(item.id.as_str());
                            if is_active {
                                ui.painter().rect_filled(
                                    row,
                                    CornerRadius::same(6),
                                    theme::accent(),
                                );
                                if ui.input(|i| {
                                    i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp)
                                }) {
                                    ui.scroll_to_rect(row, None);
                                }
                            }
                            command_row(ui, row, item, trigger.kind);
                        }
                        ui.allocate_rect(
                            Rect::from_min_size(
                                Pos2::new(list.left(), top),
                                Vec2::new(list.width(), items.len() as f32 * ROW),
                            ),
                            Sense::hover(),
                        );
                    });
            });
        if let Some(id) = hovered {
            self.command_menu.highlighted = Some((search_key(&trigger), id));
        }
        if let Some(item) = picked {
            self.pick_command_item(ui.ctx(), editor_id, &trigger, &item, draft);
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
    }
}

/// `prompt` with `text` in the place of `trigger`: what is up to its end, and what follows.
fn replaced(prompt: &str, trigger: &Trigger, text: &str) -> (String, String) {
    let collapsed = cite::collapse(prompt);
    let chars: Vec<char> = collapsed.display.chars().collect();
    let mut end = trigger.end.min(chars.len());
    let start = trigger.start.min(end);
    // `extendReplacementRangeForTrailingSpace`.
    if text.ends_with(' ') && chars.get(end) == Some(&' ') {
        end += 1;
    }
    let written = |chars: &[char]| {
        let display: String = chars.iter().collect();
        cite::expand(&display, &collapsed.tokens)
    };
    (written(&chars[..start]) + text, written(&chars[end..]))
}

/// `scoreSlashCommandItem` for a built-in or provider command.
fn command_score(command: &str, description: &str, query: &str) -> Option<i64> {
    let primary = score_match(
        &command.to_lowercase(),
        query,
        &Bases {
            exact: 0,
            prefix: Some(2),
            boundary: Some(4),
            includes: Some(6),
            fuzzy: Some(100),
            markers: &["-", "_", "/"],
        },
    );
    let description = score_match(
        &description.to_lowercase(),
        query,
        &Bases {
            exact: 20,
            prefix: Some(22),
            boundary: Some(24),
            includes: Some(26),
            ..Default::default()
        },
    );
    primary.into_iter().chain(description).min()
}

/// `sourceControlRepositorySelector`.
fn repository_selector(identity: &Value) -> Option<String> {
    let text = |key: &str| identity[key].as_str().filter(|s| !s.is_empty());
    if let Some(name) = text("displayName") {
        return Some(name.to_owned());
    }
    Some(format!("{}/{}", text("owner")?, text("name")?))
}

/// `matchesPullRequestQuery`.
fn matches_pull_request(entry: &Value, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    let field = |key: &str| entry[key].as_str().unwrap_or_default();
    format!(
        "#{} {} {} {} {}",
        entry["number"],
        field("title"),
        field("repository"),
        field("headBranch"),
        entry["author"]["login"].as_str().unwrap_or_default()
    )
    .to_lowercase()
    .contains(&query)
}

/// `scorePullRequestMatch`.
fn score_pull_request(entry: &Value, query: &str) -> u32 {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return 0;
    }
    let number = needle.trim_start_matches('#');
    if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
        return if entry["number"].as_u64().map(|n| n.to_string()).as_deref() == Some(number) {
            100
        } else {
            0
        };
    }
    let lower = |key: &str| entry[key].as_str().unwrap_or_default().to_lowercase();
    let title = lower("title");
    let terms: Vec<&str> = needle.split_whitespace().collect();
    if title == needle {
        90
    } else if title.contains(&needle) {
        80
    } else if terms.len() > 1 && terms.iter().all(|t| title.contains(t)) {
        70
    } else if lower("headBranch").contains(&needle) {
        60
    } else if entry["author"]["login"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase()
        .contains(&needle)
    {
        50
    } else if lower("repository").contains(&needle) {
        40
    } else if terms.iter().any(|t| title.contains(t)) {
        30
    } else {
        10
    }
}

fn skill_item(skill: &Value, label: String, fallback: &str) -> Item {
    let name = skill["name"].as_str().unwrap_or_default().to_owned();
    let description = skill["shortDescription"]
        .as_str()
        .or(skill["description"].as_str())
        .map(str::to_owned)
        .or_else(|| skill["scope"].as_str().map(|s| format!("{s} skill")))
        .unwrap_or_else(|| fallback.to_owned());
    Item {
        id: format!("skill:{name}"),
        kind: ItemKind::Skill {
            name,
            source: skill_source(skill),
        },
        label,
        description,
    }
}

/// `ComposerCommandMenuItem`: the entry's icon, its label (at most 45%) and
/// description, and a skill's source badge.
fn command_row(ui: &Ui, row: Rect, item: &Item, trigger: TriggerKind) {
    let mut x = row.left() + 8.0;
    if let ItemKind::PullRequest(entry) = &item.kind {
        let (icon, color) =
            crate::ui::pull_requests::state_glyph(&pluto_core::pull_requests::Standing::of(entry));
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(x, row.center().y - 8.0), Vec2::splat(16.0)),
            16.0,
            color,
        );
        x += 16.0 + 8.0;
    }
    if let ItemKind::Thread { .. } = &item.kind {
        theme::paint_icon(
            ui,
            "messages-square",
            Rect::from_min_size(Pos2::new(x, row.center().y - 8.0), Vec2::splat(16.0)),
            16.0,
            theme::secondary_label(),
        );
        x += 16.0 + 8.0;
    }
    if let ItemKind::Model { driver, .. } = &item.kind {
        let neutral = ("bot", theme::muted_foreground());
        let (icon, color) = crate::ui::pickers::provider_icon(driver).unwrap_or(neutral);
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(x, row.center().y - 8.0), Vec2::splat(16.0)),
            16.0,
            color,
        );
        x += 16.0 + 8.0;
    }
    if let ItemKind::Path { path, directory } = &item.kind {
        let (icon, color) = if *directory {
            ("folder", theme::muted_foreground())
        } else {
            crate::ui::files::file_icon(path)
        };
        theme::paint_icon(
            ui,
            icon,
            Rect::from_min_size(Pos2::new(x, row.center().y - 8.0), Vec2::splat(16.0)),
            16.0,
            color,
        );
        x += 16.0 + 8.0;
    }
    let mut right = row.right() - 8.0;
    if let ItemKind::Skill { source, .. } = &item.kind {
        let label = if trigger == TriggerKind::Slash {
            (*source).to_owned()
        } else {
            format!("{source} Skill")
        };
        let badge_font = font(12.0, Weight::Medium);
        let width = widgets::text_width(ui, &label, badge_font.clone()) + 6.0 + 12.0 + 4.0;
        let badge = Rect::from_min_size(
            Pos2::new(right - width, row.center().y - 9.0),
            Vec2::new(width, 18.0),
        );
        ui.painter()
            .rect_filled(badge, CornerRadius::same(6), theme::overlay(0.08));
        theme::paint_icon(
            ui,
            source_icon(source),
            Rect::from_min_size(
                Pos2::new(badge.left() + 3.0, badge.center().y - 6.0),
                Vec2::splat(12.0),
            ),
            12.0,
            theme::alpha(theme::foreground(), 0.8),
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(badge.left() + 19.0, badge.top()), badge.max),
            &label,
            badge_font,
            theme::foreground(),
        );
        right = badge.left() - 8.0;
    }
    let label_font = font(12.0, Weight::Medium);
    let max_label = ((right - x) * 0.45).max(20.0);
    let slash_skill = trigger == TriggerKind::Slash && matches!(item.kind, ItemKind::Skill { .. });
    let label_width = if slash_skill {
        // "/skill:" in the secondary color, then the skill's name.
        let name = item.label.trim_start_matches("/skill:");
        let prefix = widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(x, row.top()),
                Pos2::new(x + max_label, row.bottom()),
            ),
            "/skill:",
            label_font.clone(),
            theme::secondary_label(),
        );
        prefix
            + widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(x + prefix, row.top()),
                    Pos2::new(x + max_label, row.bottom()),
                ),
                name,
                label_font,
                theme::foreground(),
            )
    } else {
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(x, row.top()),
                Pos2::new(x + max_label, row.bottom()),
            ),
            &item.label,
            label_font,
            theme::foreground(),
        )
    };
    let description_left = x + label_width + 8.0;
    if description_left < right {
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(description_left, row.top()),
                Pos2::new(right, row.bottom()),
            ),
            &item.description,
            font(12.0, Weight::Regular),
            theme::secondary_label(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_follow_the_caret() {
        let t = |text: &str| detect_trigger(text, text.chars().count());
        assert_eq!(
            t("/mo"),
            Some(Trigger {
                kind: TriggerKind::Slash,
                query: "mo".into(),
                start: 0,
                end: 3
            })
        );
        assert_eq!(t("/model x"), None);
        assert_eq!(
            t("voir @src/ap").map(|t| (t.kind, t.query, t.start)),
            Some((TriggerKind::Path, "src/ap".into(), 5))
        );
        assert_eq!(
            t("lance $rev").map(|t| (t.kind, t.query)),
            Some((TriggerKind::Skill, "rev".into()))
        );
        assert_eq!(t("ligne\n/pl").map(|t| t.start), Some(6));
        assert_eq!(t("mail@x"), None);
        assert_eq!(t("plain"), None);
    }

    #[test]
    fn matches_rank_like_upstream() {
        let bases = Bases {
            exact: 0,
            prefix: Some(2),
            boundary: Some(4),
            includes: Some(6),
            fuzzy: Some(100),
            markers: &["-", "_", "/"],
        };
        assert_eq!(score_match("model", "model", &bases), Some(0));
        assert_eq!(score_match("model", "mo", &bases), Some(5));
        assert_eq!(score_match("code-review", "rev", &bases), Some(4 + 10 + 8));
        assert_eq!(score_match("compact", "mpa", &bases), Some(6 + 4 + 4));
        assert!(score_match("model", "mdl", &bases).is_some_and(|s| s >= 100));
        assert_eq!(score_match("model", "xyz", &bases), None);
    }

    #[test]
    fn mentions_offer_listed_threads_and_the_open_threads_side_chats() {
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let at = "2026-01-01T00:00:00.000Z";
        let thread = |id: &str, parent: &str, mark: &str, message: Value| {
            let mut lineage = json!({"parentThreadId": parent, "relationshipToParent": "fork",
                "rootThreadId": parent});
            lineage[mark] = json!(true);
            json!({"id": id, "projectId": "p", "title": format!("Plan {id}"), "updatedAt": at,
                "lineage": lineage, "latestUserMessageAt": message})
        };
        let config = json!({"type": "snapshot", "config": {}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "projects": [],
            "threads": [
                thread("open", "root", "other", at.into()),
                thread("fork", "open", "other", Value::Null),
                thread("own", "open", "sideChat", at.into()),
                thread("empty", "open", "sideChat", Value::Null),
                thread("foreign", "fork", "sideChat", at.into()),
                thread("step", "open", "workflowStep", at.into())]}});
        app.load_offline(&config, &shell).unwrap();
        app.select_thread(Some("open".into()));
        let trigger = detect_trigger("@plan", 5).unwrap();
        let (items, _) = app.menu_items(&trigger, false);
        let mut found: Vec<(String, String)> = items
            .into_iter()
            .map(|item| (item.label, item.description))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                ("Plan fork".to_owned(), "Thread".to_owned()),
                ("Plan own".to_owned(), "Side chat".to_owned()),
            ]
        );
    }

    #[test]
    fn file_links_escape_like_upstream() {
        assert_eq!(file_link("src/app.rs"), "[app.rs](src/app.rs)");
        assert_eq!(
            file_link("docs/a b(1).md"),
            "[a b(1).md](docs/a%20b%281%29.md)"
        );
        assert_eq!(
            file_link("x/[tag]#1.md"),
            "[&#91;tag&#93;#1.md](x/%5Btag%5D%231.md)"
        );
        assert_eq!(
            file_link("pkg/R&D/__init__.py"),
            "[\\_\\_init\\_\\_.py](pkg/R%26D/__init__.py)"
        );
        assert_eq!(
            file_link("a*~&`<.md"),
            "[a\\*\\~\\&\\`\\<.md](a*~%26%60%3C.md)"
        );
    }
}
