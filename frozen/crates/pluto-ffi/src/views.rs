//! What each screen shows, built from the session (the Dioxus app's
//! components computed the same before drawing): the shell's connection
//! state and toast, the home draft, a composer, the drawer's lists and a
//! thread with its timeline (`pluto_core::timeline`) and request cards
//! (`pluto_core::requests`). The actions the screens take are here too.

use std::collections::BTreeMap;
use std::sync::Arc;

use pluto_core::background_tasks;
use pluto_core::forge::one_line;
use pluto_core::model::{Detail, Run, needs_user_action};
use pluto_core::notifications::{Status, is_unread, status};
use pluto_core::requests::{self, DraftAnswer, PendingApproval, PendingUserInput, Question};
use pluto_core::timeline::{self, Row, RunChanges, WorkEntry};
use pluto_core::undrawn;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::asks::{self, RequestCard, SecretCard};
use crate::badge::{Badge, badge};
use crate::compose::{self, Target};
use crate::markdown::{self, Block, BlockKind};
use crate::session::older::OlderThreads;
use crate::session::{Net, Sent, Session, last_activity};
use crate::times::{chat_time, day_group, relative_time};
use crate::{App, Core, catalog};

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Toast {
    pub text: String,
    pub serial: u64,
}

/// The app's frame: which screen, and the connection's state.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ShellView {
    pub net: Net,
    pub host: String,
    /// A launch from the remembered server: `Some(true)` once it was
    /// unreachable.
    pub launch: Option<bool>,
    pub chat: bool,
    pub selected: Option<String>,
    pub toast: Option<Toast>,
    /// The server is out of reach because the phone has no network: nothing
    /// is tried until there is one.
    pub no_network: bool,
    /// Why the last connection failed.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Latest {
    pub id: String,
    pub title: String,
}

/// The home draft (`#home`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct HomeView {
    pub chat: bool,
    pub temporary: bool,
    pub research: bool,
    pub image: bool,
    /// The Code draft's project.
    pub project: Option<Badge>,
    /// Continue: the space's latest thread.
    pub latest: Option<Latest>,
    pub worktree: bool,
    pub base: String,
}

/// A composer's controls.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ComposerView {
    pub model_label: String,
    /// The model's provider mark (`mark_png`).
    pub mark: Option<String>,
    pub access_icon: String,
    pub plan: bool,
    /// The thread works: an empty field shows Stop.
    pub running: bool,
    pub online: bool,
    /// Code's access and mode button shows.
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SendOutcome {
    /// Why nothing went (empty: refused without a message).
    pub error: Option<String>,
    /// The new thread of a draft.
    pub created: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Dot {
    Ok,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ThreadRow {
    pub id: String,
    pub title: String,
    pub project: Option<Badge>,
    pub branch: Option<String>,
    /// `approval`, `input`, `working` or `waiting`: for work in the background, or another thread.
    pub status: Option<String>,
    pub when: String,
    /// A run left something to read since the thread was last read (`.trow.unread`).
    pub unread: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DayGroup {
    pub label: String,
    pub rows: Vec<ThreadRow>,
}

/// The drawer (`#drawer`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct DrawerView {
    pub chat: bool,
    pub host: String,
    pub state: String,
    pub dot: Dot,
    pub projects: u32,
    pub tasks: Option<u32>,
    pub listed: bool,
    pub selected: Option<String>,
    /// Code: the threads that wait on the user, the others, and those settled.
    pub attention: Vec<ThreadRow>,
    pub active: Vec<ThreadRow>,
    pub settled: Vec<ThreadRow>,
    /// Those the phone does not hold included.
    pub settled_count: u32,
    /// Chat: the chats by day.
    pub days: Vec<DayGroup>,
    /// Those below, when the list lacks some.
    pub older: Option<OlderThreads>,
    /// The server still looks for older threads that match.
    pub searching: bool,
    pub empty: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Chip {
    pub icon: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ImageRef {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FileStat {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Changes {
    pub run: String,
    /// The files that the server listed, the first ones of a great many.
    pub files: Vec<FileStat>,
    /// All the changed files, those it did not list included, as in the lines' counts.
    pub count: u64,
    /// How many it did not list.
    pub unlisted: u64,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Work {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub code: Option<String>,
    pub failed: bool,
    pub live: bool,
    /// Its label is a text to read: as many lines as it takes, where another row has one.
    pub whole: bool,
}

/// A timeline row, with its stable key.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Item {
    User {
        key: String,
        text: String,
        chips: Vec<Chip>,
        images: Vec<ImageRef>,
    },
    /// An answer or a plan: its markdown comes from `answer_blocks(key)`,
    /// asked again only when `hash` changes (the answer still streaming).
    Answer {
        key: String,
        hash: u64,
        changes: Option<Changes>,
    },
    /// A fold or a tool group's toggle; `toggle` flips it.
    Fold {
        key: String,
        label: String,
        expanded: bool,
        toggle: String,
        turn: bool,
        failure: bool,
    },
    Works {
        key: String,
        thought: Option<String>,
        entries: Vec<Work>,
        live: bool,
    },
    /// "Working for …" from `started_at` (Unix seconds), else "Working…".
    Working {
        key: String,
        started_at: Option<i64>,
    },
    Thinking {
        key: String,
    },
    Note {
        key: String,
        text: String,
    },
    /// An image Codex generated, by its path on the server's host
    /// (`generated_image`).
    Image {
        key: String,
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ApprovalChoice {
    pub decision: String,
    pub label: String,
}

/// A part of a text to approve: as it is, or (`named`) the names of
/// characters in it that would not show.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TextPart {
    pub text: String,
    pub named: bool,
}

/// One thing an approval names. A hook's name and its command are two, the
/// second without a label.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ApprovalRow {
    pub label: String,
    pub text: Vec<TextPart>,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ApprovalCard {
    pub request_id: String,
    pub label: String,
    pub app: Option<String>,
    /// What would run, or the question the `hooks` answer.
    pub detail: Vec<TextPart>,
    /// The detail is a command or a path, not a sentence.
    pub code: bool,
    /// What a push would run, when that is what is asked.
    pub hooks: Vec<ApprovalRow>,
    /// Why the agent asks, in its words.
    pub reason: Vec<TextPart>,
    /// Why this is asked although the thread has full access.
    pub why: Option<String>,
    /// Said when the agent can no longer take the answer: `pair` then waits.
    pub gone: Option<String>,
    pub warnings: Vec<String>,
    /// Decline and Approve side by side, the other options under them.
    pub pair: Vec<ApprovalChoice>,
    pub rest: Vec<ApprovalChoice>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AnswerOption {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    /// What choosing it would give.
    pub preview: Option<String>,
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct QuestionView {
    pub id: String,
    pub title: String,
    pub multi: bool,
    /// How many options to check, and whether it may be left unanswered.
    pub hint: Option<String>,
    pub options: Vec<AnswerOption>,
    pub custom_allowed: bool,
    pub custom: String,
    /// The field starts from a text and is taken as written, lines included.
    pub literal: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct QuestionCard {
    pub request_id: String,
    pub questions: Vec<QuestionView>,
    /// Said in place of questions that cannot be read.
    pub unreadable: Option<String>,
    /// Said when the agent can no longer take the answer.
    pub gone: Option<String>,
    pub dismissible: bool,
    /// Every question that needs an answer has one.
    pub ready: bool,
    /// How many need one, and how many of these have it.
    pub needed: u32,
    pub answered: u32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SubagentCard {
    pub id: String,
    pub title: String,
    pub question: bool,
}

/// A message that the server has not confirmed: it is on its way, or waits
/// for the connection to go again.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SendingMessage {
    /// For `take_back`.
    pub key: String,
    /// The key of its row once the conversation holds it.
    pub row: String,
    pub text: String,
    /// "2 attachments".
    pub attachments: Option<String>,
    /// Its connection was cut, its receipt is late, or one before it waits:
    /// it goes by itself.
    pub waits: bool,
}

/// A thread (`#thread`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ThreadView {
    pub listed: bool,
    pub title: String,
    pub chat: bool,
    /// The chat's day group and model, for its header.
    pub day: String,
    pub model_label: String,
    pub project: Option<Badge>,
    pub branch: Option<String>,
    pub worktree: bool,
    pub items: Vec<Item>,
    /// After the conversation, until it holds them.
    pub sending: Vec<SendingMessage>,
    pub approvals: Vec<ApprovalCard>,
    pub questions: Vec<QuestionCard>,
    pub secrets: Vec<SecretCard>,
    /// To link a machine, move the thread or send a report.
    pub requests: Vec<RequestCard>,
    pub subagent: Option<SubagentCard>,
    /// What the agent waits for the user to do elsewhere, such as to open a sign-in link.
    pub waits: Vec<String>,
    pub loaded: bool,
    /// Why it could not be followed.
    pub failure: Option<String>,
    pub launching: bool,
    /// The server no longer lists it.
    pub gone: bool,
    pub partial: bool,
    pub loading_history: bool,
    pub history_error: Option<String>,
    pub online: bool,
    pub running: bool,
}

/// A tracked command or request: still waiting, or its failure.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ReplyState {
    pub waiting: bool,
    pub done: bool,
    pub error: Option<String>,
}

fn thread_row(
    session: &Session,
    t: &pluto_core::model::Thread,
    chat: bool,
    now: chrono::DateTime<chrono::Utc>,
    clock_24h: bool,
) -> ThreadRow {
    let format = session
        .prefs
        .get("timestampFormat")
        .as_str()
        .unwrap_or("locale")
        .to_owned();
    ThreadRow {
        id: t.id.clone(),
        title: t.title.clone(),
        project: session.state.project(&t.project_id).map(badge),
        branch: t.branch.clone(),
        // A subagent below waiting on the user shows on its parent.
        status: match status(t) {
            Status::Approval => Some("approval".into()),
            Status::Input => Some("input".into()),
            Status::Working => Some("working".into()),
            Status::Waiting => Some("waiting".into()),
            Status::Failed | Status::Limited | Status::Ready => None,
        },
        when: if chat {
            chat_time(last_activity(t), now, &format, clock_24h)
        } else {
            relative_time(last_activity(t), now)
        },
        // The server keeps the time of the last visit.
        unread: is_unread(t, t.last_visited_at.as_ref().and_then(Option::as_deref)),
    }
}

/// Whether `thread`, or a thread below it, waits on the user.
pub(crate) fn asks_user(thread: &pluto_core::model::Thread) -> bool {
    matches!(status(thread), Status::Approval | Status::Input)
}

/// `work_icon` (pluto-core), with catalog icons for the desktop's own
/// glyphs.
fn work_icon(entry: &WorkEntry) -> &'static str {
    mobile_icon(pluto_core::timeline::work_icon(entry))
}

fn mobile_icon(icon: &'static str) -> &'static str {
    match icon {
        "browser-app" => "app-window",
        "t3-code" => "orbit",
        icon => icon,
    }
}

/// A row of `thread`'s work.
fn work(entry: &WorkEntry, live: bool, thread: &str) -> Work {
    let item = entry.item.as_deref();
    if let Some(item) = item.filter(|item| item.kind == "secret_request") {
        let (icon, label) = asks::secret_row(item, thread);
        return Work {
            id: entry.id.clone(),
            label,
            icon: icon.into(),
            code: None,
            failed: false,
            live: false,
            whole: false,
        };
    }
    // The core's words where they say more than the call's title: what the command was for, that it
    // was refused, which tool of the server it was.
    let label = timeline::changed_file(entry).unwrap_or_else(|| {
        if entry.command.is_some() || timeline::t3_presentation(entry, None).is_some() {
            timeline::live_label(entry, live)
        } else {
            entry.label.clone()
        }
    });
    // Its command, else its first changed file or detail line, which the label may end with.
    let code = entry
        .command
        .clone()
        .or_else(|| entry.changed_files.first().cloned())
        .or_else(|| {
            entry
                .detail
                .as_ref()
                .and_then(|d| d.lines().next().map(str::to_owned))
        })
        .filter(|code| {
            let before = label.strip_suffix(code.as_str());
            let repeated = before.is_some_and(|b| b.is_empty() || b.ends_with(' '));
            !repeated && !code.trim().is_empty()
        });
    Work {
        id: entry.id.clone(),
        label,
        icon: work_icon(entry).into(),
        code,
        failed: timeline::indicates_failure(entry),
        live,
        whole: false,
    }
}

/// The rows of `entries`: one each, but for the questions that the user answered. Each of those has
/// one, and so has its answer: on the same line a long question would push it off the screen.
fn works<'a>(
    entries: impl IntoIterator<Item = &'a WorkEntry>,
    live: bool,
    thread: &str,
) -> Vec<Work> {
    let mut rows = Vec::new();
    for entry in entries {
        let row = work(entry, live, thread);
        let asked = entry.question.as_deref().unwrap_or_default();
        if asked.iter().all(|asked| asked.question.is_empty()) {
            rows.push(row.clone());
        }
        for (index, asked) in asked.iter().enumerate() {
            let text = |part: &str, text: &str| Work {
                id: format!("{}:{index}{part}", entry.id),
                label: text.to_owned(),
                whole: true,
                ..row.clone()
            };
            if !asked.question.is_empty() {
                rows.push(text("", &asked.question));
            }
            rows.extend(asked.answer.as_deref().map(|answer| Work {
                icon: "check".into(),
                ..text(":answer", answer)
            }));
        }
    }
    rows
}

/// A row's key: its own id, so loading earlier turns keeps the rows below.
fn row_key(row: &Row) -> String {
    match row {
        Row::User(message) => format!("u:{}", message.id),
        Row::Assistant { message, .. } => format!("a:{}", message.id),
        Row::TurnFold { run_id, .. } => format!("fold:{run_id}"),
        Row::Work { id, .. } => format!("work:{id}"),
        Row::WorkToggle { group_id, .. } => format!("toggle:{group_id}"),
        Row::WorkDetails { group_id, .. } => format!("details:{group_id}"),
        Row::Working { .. } => "working".into(),
        Row::LiveWork { group_id, .. } => format!("live:{group_id}"),
        Row::AttemptFold { attempt_id, .. } => format!("attempt:{attempt_id}"),
        Row::Compaction { id, .. } => format!("compaction:{id}"),
        Row::Thinking { .. } => "thinking".into(),
        Row::Plan(plan) => format!("plan:{}", plan.id),
        Row::HtmlRender(entry) => format!("html:{}", entry.id),
        Row::McpApp(entry) => format!("mcp:{}", entry.id),
        Row::Event { id, .. } => format!("event:{id}"),
        Row::GeneratedImage { image } => format!("image:{}", image.path.display()),
        Row::WorktreeSetup { .. } => "worktree-setup".into(),
    }
}

/// The user message's text without its context references, and their chips.
fn user_parts(text: &str) -> (String, Vec<(String, String)>) {
    let references = pluto_core::context::collect(text);
    let mut out = String::new();
    let mut last = 0;
    let mut chips = Vec::new();
    for reference in references {
        out.push_str(&text[last..reference.range.start]);
        last = reference.range.end;
        chips.push((reference.kind.clone(), reference.label.clone()));
    }
    out.push_str(&text[last..]);
    (out.trim().to_owned(), chips)
}

fn chip_icon(kind: &str) -> &'static str {
    match kind {
        "research" => "globe",
        "image-request" | "image" => "image",
        "terminal" => "terminal",
        "file" | "mention" => "file",
        _ => "paperclip",
    }
}

fn user_item(key: String, message: &timeline::Message) -> Item {
    let (text, mut chips) = user_parts(&message.text);
    // Context the message carries without a link in its text.
    let records = message.context["records"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let linked = pluto_core::context::referenced(&message.text, &records);
    for record in records.iter().filter(|r| !linked.contains(r)) {
        let kind = pluto_core::context::display_kind(
            record["kind"].as_str().unwrap_or_default(),
            Some(record),
        );
        let label = record["label"]
            .as_str()
            .or(record["title"].as_str())
            .unwrap_or("Context")
            .to_owned();
        chips.push((kind, label));
    }
    let images = message
        .attachments
        .iter()
        .filter(|a| a["type"] == "image")
        .map(|a| ImageRef {
            id: a["id"].as_str().unwrap_or_default().to_owned(),
            name: a["name"].as_str().unwrap_or("Image").to_owned(),
        })
        .collect();
    for file in message.attachments.iter().filter(|a| a["type"] != "image") {
        chips.push((
            "file".into(),
            file["name"].as_str().unwrap_or("File").to_owned(),
        ));
    }
    Item::User {
        key,
        text,
        chips: chips
            .into_iter()
            .map(|(kind, label)| Chip {
                icon: chip_icon(&kind).into(),
                label,
            })
            .collect(),
        images,
    }
}

/// An answer's markdown: its text's hash, its text, the run it answers
/// (whose tool calls are its sources), and its blocks once asked for.
struct Answer {
    hash: u64,
    text: String,
    run_id: Option<String>,
    blocks: Option<Arc<Vec<Block>>>,
}

/// The answers by row key. A thread's view sends the hash alone; Compose
/// asks for the blocks of an answer whose hash changed.
type Answers = std::collections::HashMap<String, Answer>;

fn answers() -> std::sync::MutexGuard<'static, Answers> {
    static ANSWERS: std::sync::OnceLock<std::sync::Mutex<Answers>> = std::sync::OnceLock::new();
    ANSWERS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Leaving the server forgets its answers.
pub fn reset_answers() {
    answers().clear();
}

/// The source hosts of each run of the open thread, for the state revision
/// and the thread they were read at.
type RunSources = (
    u64,
    Option<String>,
    std::collections::HashMap<String, Arc<std::collections::HashSet<String>>>,
);

/// The hosts of the sources of a run's answer (ADR-0022,
/// `pluto_core::media::source_hosts`), read again for every run of the open
/// thread in one pass when the state changes.
fn answer_sources(core: &Core, run_id: Option<&str>) -> Arc<std::collections::HashSet<String>> {
    static RUN_SOURCES: std::sync::OnceLock<std::sync::Mutex<RunSources>> =
        std::sync::OnceLock::new();
    let Some(run_id) = run_id else {
        return Arc::default();
    };
    let app = core.hub.lock();
    let state = &app.session.state;
    let thread = state.detail.as_ref().map(|detail| detail.id().to_owned());
    let mut cache = RUN_SOURCES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if (cache.0, &cache.1) != (state.revision, &thread) {
        let runs = state
            .detail
            .as_ref()
            .map_or_else(Default::default, |detail| {
                pluto_core::media::source_hosts_by_run(
                    detail.turn_items.iter().map(|item| item.as_ref()),
                )
            });
        let runs = runs
            .into_iter()
            .map(|(run, hosts)| (run, Arc::new(hosts)))
            .collect();
        *cache = (state.revision, thread, runs);
    }
    cache.2.get(run_id).cloned().unwrap_or_default()
}

/// Whether an answer's image loads without a tap: a workspace file or a
/// `data:` URL, or a remote image ADR-0022's rule allows for its `sources`.
fn image_loads_by_itself(src: &str, sources: &std::collections::HashSet<String>) -> bool {
    use pluto_core::media::{ImageSource, classify};
    match classify(src, None) {
        ImageSource::Direct(url) if !url.starts_with("data:") => {
            pluto_core::media::remote_image_url(&url)
                .is_some_and(|url| pluto_core::media::loads_by_itself(&url, sources))
        }
        _ => true,
    }
}

/// Records an answer's text and run under its row key; its hash.
fn remember_answer(key: &str, text: &str, run_id: Option<&str>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    let hash = hasher.finish();
    let mut answers = answers();
    if answers.get(key).is_none_or(|known| known.hash != hash) {
        // Many threads later, the cache starts over.
        if answers.len() > 4000 {
            answers.clear();
        }
        let answer = Answer {
            hash,
            text: text.to_owned(),
            run_id: run_id.map(str::to_owned),
            blocks: None,
        };
        answers.insert(key.to_owned(), answer);
    }
    hash
}

fn sending_message((sent, waits): (&Sent, bool)) -> SendingMessage {
    SendingMessage {
        key: sent.key.clone(),
        row: format!("u:{}", sent.message),
        text: sent.text.clone(),
        attachments: match sent.attachments.len() {
            0 => None,
            1 => Some("1 attachment".into()),
            count => Some(format!("{count} attachments")),
        },
        waits,
    }
}

/// The user's messages waiting in the queue, in its order. The conversation
/// leaves them out until their run starts, as the desktop's queue shows them;
/// the phone has no queue, so a thread's view ends with them.
fn queued_messages(detail: &Detail) -> Vec<Row> {
    let mut runs: Vec<&Run> = detail
        .runs
        .iter()
        .filter(|run| run.status == "queued")
        .collect();
    runs.sort_by_key(|run| (run.queue_position.unwrap_or(run.ordinal), run.ordinal));
    runs.into_iter()
        .filter_map(|run| {
            let message = detail
                .messages
                .iter()
                .find(|m| m["id"] == run.user_message_id.as_str());
            // A snapshot brings the message alone; its turn item may come
            // first in the events.
            let item = detail.turn_items.iter().find(|item| {
                item.kind == "user_message" && item.run_id.as_deref() == Some(run.id.as_str())
            });
            // What wakes the agent by itself is not the user's.
            let automatic = message.is_some_and(|m| {
                m.get("delegatedCompletion").is_some() || m.get("notification").is_some()
            });
            let id = item
                .and_then(|item| item.str("messageId"))
                .unwrap_or(&run.user_message_id);
            let shown = detail.visible.iter().any(|row| {
                row.item.kind == "user_message" && row.item.str("messageId") == Some(id)
            });
            if automatic || shown {
                return None;
            }
            let field = |key: &str| match (message, item) {
                (Some(message), _) => message[key].clone(),
                (None, Some(item)) => item.get(key).clone(),
                (None, None) => Value::Null,
            };
            Some(Row::User(timeline::Message {
                id: id.to_owned(),
                role: "user".into(),
                text: field("text")
                    .as_str()
                    .unwrap_or("Queued message")
                    .to_owned(),
                attachments: field("attachments").as_array().cloned().unwrap_or_default(),
                context: field("context"),
                run_id: Some(run.id.clone()),
                ..Default::default()
            }))
        })
        .collect()
}

/// What `thread` waits for the user to do, in the agent's words.
fn waits(thread: &pluto_core::model::Thread) -> Vec<String> {
    let tasks = thread.pending_background_tasks.iter();
    tasks
        .filter(|task| needs_user_action(task))
        .map(|task| one_line(background_tasks::label(task)))
        .collect()
}

/// The files a run changed in every folder, each under the name its turn's diff gives it: a tap
/// finds it there. A run that lists no file has no card.
fn changes(run: RunChanges) -> Option<Changes> {
    let files: Vec<FileStat> = run
        .folders
        .iter()
        .flat_map(|folder| folder.files.iter().map(move |file| (folder, file)))
        .map(|(folder, file)| FileStat {
            // No path leads to a folder on another disk: its file keeps its own name.
            path: folder
                .diff_path(&file.path)
                .unwrap_or_else(|| file.path.clone()),
            additions: file.additions,
            deletions: file.deletions,
        })
        .collect();
    let totals = run.totals();
    (!files.is_empty()).then(|| Changes {
        count: totals.count,
        unlisted: run.unlisted(),
        additions: totals.additions,
        deletions: totals.deletions,
        run: run.run_id,
        files,
    })
}

fn items(rows: Vec<Row>, thread: &str) -> Vec<Item> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let mut key = row_key(&row);
        if !seen.insert(key.clone()) {
            key = format!("{key}#{index}");
        }
        let fold =
            |label: String, expanded: bool, toggle: String, turn: bool, failure: bool| Item::Fold {
                key: key.clone(),
                label,
                expanded,
                toggle,
                turn,
                failure,
            };
        out.push(match row {
            Row::User(message) => user_item(key, &message),
            Row::Assistant {
                message,
                run_changes,
                ..
            } => Item::Answer {
                hash: remember_answer(&key, &message.text, message.run_id.as_deref()),
                changes: run_changes.and_then(changes),
                key,
            },
            Row::Plan(plan) => Item::Answer {
                hash: remember_answer(&key, &plan.plan_markdown, None),
                key,
                changes: None,
            },
            Row::TurnFold {
                run_id,
                label,
                expanded,
                ..
            } => fold(label, expanded, run_id, true, false),
            Row::WorkToggle {
                group_id,
                summary,
                expanded,
                has_failure,
                ..
            } => fold(summary, expanded, group_id, false, has_failure),
            Row::AttemptFold {
                attempt_id,
                expanded,
            } => fold(
                "Superseded attempt · Cut off by a steer".into(),
                expanded,
                timeline::attempt_fold_key(&attempt_id),
                false,
                false,
            ),
            Row::WorkDetails { entries, .. } | Row::Event { entries, .. } => Item::Works {
                key,
                thought: None,
                entries: works(&entries, false, thread),
                live: false,
            },
            Row::Work { entry, .. } => Item::Works {
                key,
                thought: None,
                entries: works([&*entry], false, thread),
                live: false,
            },
            Row::LiveWork {
                entry,
                thought,
                active,
                ..
            } => Item::Works {
                key,
                thought,
                entries: works([&*entry], active, thread),
                live: true,
            },
            Row::Working { started_at } => Item::Working {
                key,
                started_at: started_at
                    .as_deref()
                    .and_then(timeline::parse_time)
                    .map(|at| at.timestamp()),
            },
            Row::Thinking { .. } => Item::Thinking { key },
            Row::Compaction { label, .. } => Item::Note { key, text: label },
            // The desktop's setup card; the core never lists it.
            Row::WorktreeSetup { .. } => continue,
            Row::GeneratedImage { image } => Item::Image {
                key,
                path: image.path.display().to_string(),
            },
            Row::HtmlRender(_) | Row::McpApp(_) => Item::Note {
                key,
                text: "Open this thread in Pluto on the computer to see this page".into(),
            },
        });
    }
    out
}

fn text_parts(text: &str) -> Vec<TextPart> {
    undrawn::parts(text)
        .into_iter()
        .map(|(text, named)| TextPart {
            text: text.into_owned(),
            named,
        })
        .collect()
}

fn hook_rows(approval: &PendingApproval) -> Vec<ApprovalRow> {
    let mut rows = Vec::new();
    for hook in &approval.push_hooks {
        let mut label = hook.label.clone();
        if let Some(name) = &hook.name {
            rows.push(ApprovalRow {
                label: std::mem::take(&mut label),
                text: text_parts(name),
                code: false,
            });
        }
        rows.push(ApprovalRow {
            label,
            text: text_parts(&hook.code),
            code: true,
        });
    }
    rows
}

fn approval_card(approval: &PendingApproval) -> ApprovalCard {
    let options = approval.options();
    let hooks = hook_rows(approval);
    let choice = |o: &requests::ApprovalOption| ApprovalChoice {
        decision: o.decision.clone(),
        label: o.label.clone(),
    };
    ApprovalCard {
        request_id: approval.request_id.clone(),
        label: format!("{} requested", approval.label()),
        app: approval.app_name.clone(),
        detail: if hooks.is_empty() {
            approval.detail.as_deref().map_or_else(Vec::new, text_parts)
        } else {
            text_parts(requests::PUSH_HOOKS_QUESTION)
        },
        code: hooks.is_empty() && approval.request_kind != "mcp-elicitation",
        hooks,
        reason: approval.reason.as_deref().map_or_else(Vec::new, text_parts),
        why: approval
            .full_access_explanation()
            .map(|why| undrawn::named(&why)),
        gone: (!approval.resumable).then(|| requests::PROVIDER_GONE.to_owned()),
        warnings: options.iter().filter_map(|o| o.warning.clone()).collect(),
        pair: options
            .iter()
            .filter(|o| o.decision == "decline" || o.decision == "accept")
            .map(choice)
            .collect(),
        rest: options
            .iter()
            .filter(|o| o.decision != "decline" && o.decision != "accept")
            .map(choice)
            .collect(),
    }
}

/// What was picked and typed for `input`, and the texts its other questions
/// start from.
fn answer_drafts(app: &App, input: &PendingUserInput) -> BTreeMap<String, DraftAnswer> {
    let mut drafts = requests::seed_drafts(&input.questions);
    if let Some(kept) = app.answers.get(&input.request_id) {
        drafts.extend(kept.clone());
    }
    drafts
}

/// The answers to send, once every question that needs one has it: none to
/// questions that cannot be read.
fn ready_answers(app: &App, input: &PendingUserInput) -> Option<serde_json::Map<String, Value>> {
    let readable = !input.questions.is_empty() && input.resumable;
    let drafts = answer_drafts(app, input);
    requests::build_answers(&input.questions, &drafts).filter(|_| readable)
}

/// What a question says of its answer: that it may be left out, how many
/// options to check.
fn question_hint(question: &Question) -> Option<String> {
    let optional = (question.required == Some(false)).then(|| "Optional".to_owned());
    let hints: Vec<String> = optional
        .into_iter()
        .chain(question.selection_hint())
        .collect();
    (!hints.is_empty()).then(|| hints.join(" · "))
}

fn question_card(app: &App, input: &PendingUserInput) -> QuestionCard {
    let drafts = answer_drafts(app, input);
    let needed = || input.questions.iter().filter(|q| q.required != Some(false));
    QuestionCard {
        request_id: input.request_id.clone(),
        dismissible: input.dismissible,
        unreadable: input.questions.is_empty().then(|| {
            let way_out = if input.dismissible {
                "dismiss it"
            } else {
                "stop the agent"
            };
            format!("Pluto cannot read this question. Answer it in T3 Code, or {way_out}.")
        }),
        gone: (!input.resumable).then(|| requests::PROVIDER_GONE.to_owned()),
        ready: ready_answers(app, input).is_some(),
        needed: needed().count() as u32,
        answered: needed()
            .filter(|q| requests::resolve_answer(q, drafts.get(&q.id)).is_some())
            .count() as u32,
        questions: input
            .questions
            .iter()
            .map(|q| {
                let draft = drafts.get(&q.id);
                QuestionView {
                    id: q.id.clone(),
                    title: if q.question.is_empty() {
                        q.header.clone()
                    } else {
                        q.question.clone()
                    },
                    multi: q.multi_select,
                    options: q
                        .options
                        .iter()
                        .map(|o| AnswerOption {
                            value: o.value.clone(),
                            label: o.label.clone(),
                            description: o.description.clone(),
                            preview: o.preview.as_deref().map(|p| p.trim_end().to_owned()),
                            checked: draft.is_some_and(|d| d.selected.contains(&o.value)),
                        })
                        .collect(),
                    hint: question_hint(q),
                    literal: q.is_literal(),
                    custom_allowed: q.allow_custom_answer,
                    custom: draft.map(|d| d.custom.clone()).unwrap_or_default(),
                }
            })
            .collect(),
    }
}

/// What `detail` waits for, its questions as this server takes their answers.
fn pending(session: &Session, detail: &Detail) -> requests::Pending {
    let mut pending = requests::derive(detail);
    for input in &mut pending.user_inputs {
        input.for_server(&session.state.config);
    }
    pending
}

/// The open thread's pending user input `request`.
fn pending_input(app: &App, thread: &str, request: &str) -> Option<PendingUserInput> {
    let detail = app
        .session
        .state
        .detail
        .as_ref()
        .filter(|d| d.id() == thread)?;
    pending(&app.session, detail)
        .user_inputs
        .into_iter()
        .find(|i| i.request_id == request)
}

/// Changes the answer to the open thread's `question`, from what it holds or
/// the text it starts from; true when its card must be drawn again.
fn change_answer(
    app: &mut App,
    thread: &str,
    request: &str,
    question: &str,
    change: impl FnOnce(&Question, &mut DraftAnswer),
) -> bool {
    let Some(input) = pending_input(app, thread, request) else {
        return false;
    };
    let Some(question) = input.questions.iter().find(|q| q.id == question) else {
        return false;
    };
    let mut drafts = answer_drafts(app, &input);
    let mut draft = drafts.remove(&question.id).unwrap_or_default();
    // The card must know that its field holds a text: a picked option clears
    // the field only where that changes what the card was drawn with.
    let shown = |draft: &DraftAnswer| {
        let answered = requests::resolve_answer(question, Some(draft)).is_some();
        (answered, draft.custom.is_empty(), draft.selected.clone())
    };
    let before = shown(&draft);
    change(question, &mut draft);
    let changed = shown(&draft) != before;
    let answers = app.answers.entry(request.to_owned()).or_default();
    answers.insert(question.id.clone(), draft);
    changed
}

#[uniffi::export]
impl Core {
    pub fn shell(&self) -> ShellView {
        self.read(|app| {
            let s = &app.session;
            ShellView {
                net: s.net.clone(),
                host: s.host(),
                launch: s.launch,
                chat: s.chat,
                selected: s.selected.clone(),
                toast: s.toast.clone().map(|(text, serial)| Toast { text, serial }),
                no_network: s.no_network(),
                error: s.last_error.clone(),
            }
        })
    }

    pub fn dismiss_toast(&self, serial: u64) {
        self.update(|app, _| {
            if app
                .session
                .toast
                .as_ref()
                .is_some_and(|(_, s)| *s == serial)
            {
                app.session.toast = None;
            }
        });
    }

    pub fn toast(&self, text: String) {
        self.update(|app, _| app.session.show_toast(text));
    }

    /// Connects to `server` with `token` (`remembered`: a launch from the
    /// saved credentials).
    pub fn connect(&self, server: String, token: String, remembered: bool) {
        self.update(|app, hub| {
            app.session
                .connect(hub, server, Zeroizing::new(token), remembered)
        });
    }

    pub fn retry(&self) {
        self.update(|app, hub| app.session.retry(hub));
    }

    /// Leaves the server: its data and the drafts go.
    pub fn disconnect(&self) {
        self.update(|app, _| {
            app.session.disconnect();
            app.drafts = Default::default();
            app.answers.clear();
            app.texts.keep(Default::default());
            crate::usage::reset();
            crate::tasks::reset();
            crate::diff::reset();
            reset_answers();
        });
    }

    pub fn probe(&self) {
        self.update(|app, hub| app.session.probe(hub));
    }

    /// Whether the session is online, and whether the probe was answered.
    pub fn probed(&self) -> bool {
        self.read(|app| app.session.replies.contains_key("probe"))
    }

    pub fn online(&self) -> bool {
        self.read(|app| app.session.net.online())
    }

    pub fn select(&self, id: Option<String>) {
        self.update(|app, _| app.session.select(id));
    }

    /// Back to what was open: `thread`, or the draft in its place.
    pub fn go_back(&self, thread: Option<String>, chat: bool) {
        self.update(|app, _| {
            if thread.is_none() {
                app.session.chat = chat;
            }
            app.session.select(thread);
        });
    }

    /// The draft of the place on screen, which the owner asked for.
    pub fn open_draft(&self) {
        self.update(|app, _| {
            app.session.select(None);
            app.session.keep_place(None);
        });
    }

    pub fn set_chat(&self, chat: bool) {
        self.update(|app, _| {
            app.session.change_place(chat);
            if !chat {
                app.drafts.temporary = false;
            }
        });
    }

    pub fn set_temporary(&self, on: bool) {
        self.update(|app, _| app.drafts.temporary = on);
    }

    /// Research and Image: one at a time.
    pub fn set_research(&self, on: bool) {
        self.update(|app, _| {
            app.drafts.research = on;
            if on {
                app.drafts.image = false;
            }
        });
    }

    pub fn set_image(&self, on: bool) {
        self.update(|app, _| {
            app.drafts.image = on;
            if on {
                app.drafts.research = false;
            }
        });
    }

    pub fn home(&self) -> HomeView {
        self.read(|app| {
            let (s, d) = (&app.session, &app.drafts);
            let chat = s.chat;
            let project = compose::code_project(s, d.project.as_deref()).cloned();
            let latest = s
                .listed(chat)
                .into_iter()
                .find(|t| chat || project.as_ref().is_some_and(|p| p.id == t.project_id))
                .map(|t| Latest {
                    id: t.id.clone(),
                    title: t.title.clone(),
                });
            let worktree = d.worktree.unwrap_or_else(|| {
                project
                    .as_ref()
                    .is_some_and(|p| compose::default_worktree(s, p))
            });
            HomeView {
                chat,
                temporary: d.temporary,
                research: d.research,
                image: d.image,
                project: project.as_ref().map(badge),
                latest,
                worktree,
                base: d.base.clone().unwrap_or_else(|| "main".into()),
            }
        })
    }

    pub fn composer(&self, target: Target) -> ComposerView {
        self.read(|app| {
            let (s, d) = (&app.session, &app.drafts);
            let project = d.project.as_deref();
            let selection = compose::model(s, d, &target, project);
            let (model_label, driver) = catalog::label(s.providers(), &selection);
            let access = compose::access(s, d, &target, project);
            let thread = match &target {
                Target::Thread { id } => s.thread(id),
                _ => None,
            };
            ComposerView {
                model_label,
                mark: catalog::mark(&driver).map(str::to_owned),
                access_icon: catalog::access(&access).2.into(),
                plan: compose::plan(s, d, &target),
                running: thread.as_ref().is_some_and(|t| t.is_running()),
                online: s.net.online(),
                code: match &target {
                    Target::Chat => false,
                    Target::Code => true,
                    Target::Thread { .. } => thread.as_ref().is_some_and(|t| !s.space(t).is_chat()),
                },
            }
        })
    }

    /// Sends `text` from `target`.
    pub fn send(&self, target: Target, text: String) -> SendOutcome {
        self.update(|app, _| match compose::send(app, &target, &text) {
            Ok(created) => {
                if created.is_some() {
                    app.drafts.research = false;
                    app.drafts.image = false;
                }
                SendOutcome {
                    error: None,
                    created,
                }
            }
            Err(error) => SendOutcome {
                error: Some(error),
                created: None,
            },
        })
    }

    /// A message the server refused, back for its composer.
    pub fn take_unsent(&self, composer: String) -> Option<String> {
        // Nothing changes for the other screens: no notification.
        // Every message given back, oldest first, a blank line apart.
        self.hub
            .lock()
            .session
            .unsent
            .remove(&composer)
            .map(|texts| texts.join("\n\n"))
    }

    /// Takes back a message that the server has not confirmed: it is in its
    /// composer again. False when it was confirmed meanwhile.
    pub fn take_back(&self, key: String) -> bool {
        self.update(|app, hub| app.session.take_back(hub, &key))
    }

    /// Stops the thread's run, holding its queue.
    pub fn stop(&self, thread: String) {
        self.update(|app, _| {
            let Some(run) = app
                .session
                .thread(&thread)
                .and_then(|t| t.active_run_id.clone())
            else {
                return;
            };
            let mut command = pluto_core::model::command("run.interrupt", &thread);
            command["runId"] = json!(run);
            command["holdQueue"] = json!(true);
            app.session.dispatch(command);
        });
    }

    pub fn drawer(&self, query: String) -> DrawerView {
        self.read(|app| {
            let s = &app.session;
            let chat = s.chat;
            let now = chrono::Utc::now();
            let q = query.trim().to_lowercase();
            let threads = s.listed(chat);
            let visible: Vec<&Arc<pluto_core::model::Thread>> = threads
                .iter()
                .filter(|t| {
                    q.is_empty()
                        || t.title.to_lowercase().contains(&q)
                        || s.state
                            .project(&t.project_id)
                            .is_some_and(|p| p.title.to_lowercase().contains(&q))
                })
                .collect();
            let row = |t: &pluto_core::model::Thread| thread_row(s, t, chat, now, app.clock_24h);
            let settled =
                |t: &pluto_core::model::Thread| t.settled_override.as_deref() == Some("settled");
            let mut active: Vec<_> = visible
                .iter()
                .filter(|t| !settled(t) && !asks_user(t))
                .collect();
            active.sort_by_key(|t| t.pinned_at.is_none());
            let mut days: Vec<DayGroup> = Vec::new();
            if chat {
                for t in &visible {
                    let day = day_group(last_activity(t), now);
                    let data = row(t);
                    match days.iter_mut().find(|d| d.label == day) {
                        Some(group) => group.rows.push(data),
                        None => days.push(DayGroup {
                            label: day.into(),
                            rows: vec![data],
                        }),
                    }
                }
            }
            let (dot, state) = match s.net {
                Net::Reconnecting { .. } => (Dot::Warn, "Reconnecting…"),
                Net::Offline => (Dot::Bad, "Offline"),
                _ => (Dot::Ok, "Connected"),
            };
            let settled_rows: Vec<ThreadRow> = visible
                .iter()
                .filter(|t| settled(t))
                .map(|t| row(t))
                .collect();
            // A search shows what it found, not where the lists go on.
            let older = s.older_threads(None).filter(|_| q.is_empty());
            let left = older.as_ref().map_or(0, |older| older.left);
            let searching = s.searches_older(&query);
            DrawerView {
                chat,
                host: s.host(),
                state: state.into(),
                dot,
                projects: s.code_projects().len() as u32,
                tasks: s
                    .tasks
                    .as_ref()
                    .and_then(|t| t.as_ref().ok())
                    .map(|t| t.len() as u32),
                listed: s.listed,
                selected: s.selected.clone(),
                attention: visible
                    .iter()
                    .filter(|t| !settled(t) && asks_user(t))
                    .map(|t| row(t))
                    .collect(),
                active: active.into_iter().map(|t| row(t)).collect(),
                settled_count: settled_rows.len() as u32 + left,
                settled: settled_rows,
                days,
                empty: visible.is_empty() && older.is_none() && !searching,
                older,
                searching,
            }
        })
    }

    /// Asks for more of the older threads: those of `project`, else of the
    /// drawer's place.
    pub fn load_older(&self, project: Option<String>) {
        self.update(|app, _| app.session.load_older(project.as_deref()));
    }

    /// Looks for `query` among the older threads that the phone does not
    /// hold, for the drawer.
    pub fn search_older(&self, query: String) {
        self.update(|app, _| app.session.search_older(&query));
    }

    pub fn watch_tasks(&self) {
        self.update(|app, _| app.session.watch_tasks());
    }

    pub fn thread(&self, id: String) -> ThreadView {
        self.read(|app| {
            let s = &app.session;
            let now = chrono::Utc::now();
            let thread = s.thread(&id);
            let detail = s.state.detail.clone().filter(|d| d.id() == id);
            let launching = s.waiting(&format!("launch:{id}"));
            // One that is not made yet cannot be followed, which is no failure.
            let failure = s
                .thread_error
                .as_ref()
                .filter(|(failed, _)| *failed == id && !launching)
                .map(|(_, message)| message.clone());
            let pending = detail.as_ref().map(|d| pending(s, d)).unwrap_or_default();
            ThreadView {
                listed: thread.is_some(),
                title: thread
                    .as_ref()
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| "New thread".into()),
                chat: thread.as_ref().is_some_and(|t| s.space(t).is_chat()),
                day: thread
                    .as_ref()
                    .map(|t| day_group(last_activity(t), now))
                    .unwrap_or("Today")
                    .into(),
                model_label: thread
                    .as_ref()
                    .map(|t| catalog::label(s.providers(), &t.model_selection).0)
                    .unwrap_or_default(),
                project: thread
                    .as_ref()
                    .and_then(|t| s.state.project(&t.project_id))
                    .map(badge),
                branch: thread.as_ref().and_then(|t| t.branch.clone()),
                worktree: thread.as_ref().is_some_and(|t| t.worktree_path.is_some()),
                items: match (&thread, &detail) {
                    (Some(thread), Some(detail)) => {
                        let mut rows = timeline::rows(thread, detail, &s.expansion);
                        if let Some(images) = s.generated.get(&id) {
                            timeline::insert_generated_images(&mut rows, images);
                        }
                        rows.extend(queued_messages(detail));
                        items(rows, &id)
                    }
                    _ => Vec::new(),
                },
                sending: s.sending(&id).map(sending_message).collect(),
                approvals: pending.approvals.iter().map(approval_card).collect(),
                questions: pending
                    .user_inputs
                    .iter()
                    .map(|i| question_card(app, i))
                    .collect(),
                secrets: detail
                    .as_ref()
                    .map_or_else(Vec::new, |detail| asks::secret_cards(s, detail)),
                requests: detail
                    .as_ref()
                    .map_or_else(Vec::new, |detail| asks::request_cards(s, detail)),
                subagent: s.pending_subagent(&id).map(|child| SubagentCard {
                    question: !child.has_pending_approvals,
                    id: child.id.clone(),
                    title: child.title.clone(),
                }),
                waits: thread.as_ref().map_or_else(Vec::new, |t| waits(t)),
                loaded: detail.is_some(),
                gone: s.listed
                    && thread.is_none()
                    && !launching
                    && failure.is_none()
                    && !s.may_be_older(&id),
                failure,
                launching,
                partial: detail.as_ref().is_some_and(|d| d.history.partial()),
                loading_history: detail.as_ref().is_some_and(|d| d.history.loading),
                history_error: detail.as_ref().and_then(|d| d.history.error.clone()),
                online: s.net.online(),
                running: thread.as_ref().is_some_and(|t| t.is_running()),
            }
        })
    }

    /// Unfolds or folds a turn (`turn`) or a tool group.
    pub fn toggle(&self, key: String, turn: bool) {
        self.update(|app, _| {
            let expansion = &mut app.session.expansion;
            let set = if turn {
                &mut expansion.turns
            } else {
                &mut expansion.groups
            };
            if !set.remove(&key) {
                set.insert(key);
            }
        });
    }

    /// Reading a thread clears its unread state: the server takes the
    /// thread's time as the visit (`thread.visit`), once per time and not
    /// while a turn streams.
    pub fn visit(&self, thread: String) {
        let visit = self.read(|app| {
            let s = &app.session;
            let t = s.thread(&thread)?;
            let tracked = t.last_visited_at.is_some();
            let seen =
                t.last_visited_at.clone().flatten().as_deref() == Some(t.updated_at.as_str());
            (tracked && !seen && !t.is_running() && s.net.online()).then(|| t.updated_at.clone())
        });
        if let Some(at) = visit {
            self.update(|app, _| {
                if app.session.visited.as_ref() == Some(&(thread.clone(), at.clone())) {
                    return;
                }
                app.session.visited = Some((thread.clone(), at.clone()));
                let mut command = pluto_core::model::command("thread.visit", &thread);
                command["visitedAt"] = json!(at);
                app.session
                    .send(pluto_core::protocol::Action::Dispatch(command));
            });
        }
    }

    pub fn load_earlier(&self, thread: String) {
        self.update(|app, _| app.session.load_earlier(&thread));
    }

    pub fn follow_again(&self, thread: String) {
        self.update(|app, _| app.session.follow_again(&thread));
    }

    /// A project's favicon, asked for on first use (PNG, JPEG, …).
    pub fn favicon(&self, project: String) -> Option<Vec<u8>> {
        self.hub
            .lock()
            .session
            .favicon(&project)
            .map(|bytes| bytes.to_vec())
    }

    /// An image Codex generated for `thread`, asked for on first use.
    pub fn generated_image(&self, thread: String, path: String) -> Option<Vec<u8>> {
        self.hub
            .lock()
            .session
            .generated_image(&thread, &path)
            .map(|bytes| bytes.to_vec())
    }

    /// Asks the server again for the images Codex generated for `thread`.
    pub fn watch_generated(&self, thread: String) {
        self.update(|app, _| app.session.watch_generated(&thread));
    }

    /// An answer's markdown image (`classifyMarkdownImageSource`): a file
    /// of the open thread's workspace through the server, a URL fetched
    /// here, or a data URL; asked for on first use. A remote image loads by
    /// itself only as ADR-0022 allows for the answer under `answer` (its row
    /// key), through `http::try_get_public`; otherwise only once `tapped`.
    pub fn markdown_image(&self, src: String, answer: String, tapped: bool) -> Option<Vec<u8>> {
        use pluto_core::media::{ImageSource, classify};
        let sources = (!tapped).then(|| {
            let run_id = answers().get(&answer).and_then(|a| a.run_id.clone());
            answer_sources(self, run_id.as_deref())
        });
        let mut app = self.hub.lock();
        let session = &mut app.session;
        let thread = session.selected.clone()?;
        let root = session.thread(&thread).and_then(|t| {
            t.worktree_path.clone().or_else(|| {
                session
                    .state
                    .project(&t.project_id)
                    .map(|p| p.workspace_root.clone())
            })
        });
        match classify(&src, root.as_deref()) {
            ImageSource::File(path) => session.generated_image(&thread, &path).map(|b| b.to_vec()),
            ImageSource::Direct(url) if url.starts_with("data:") => {
                use base64::Engine;
                let (head, data) = url.split_once(',')?;
                if !head.contains(";base64") || data.len() > 14_000_000 {
                    return None;
                }
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data.trim())
                    .ok()?;
                crate::images::raster(&bytes)
            }
            ImageSource::Direct(url) => {
                let parsed = pluto_core::media::remote_image_url(&url)?;
                let key = format!("direct:{parsed}");
                if let Some(bytes) = session.ready_asset(&key) {
                    return Some(bytes.to_vec());
                }
                if let Some(sources) = &sources {
                    // Not loaded by itself: waits for a tap, or, once the
                    // rule refused it while loading, for the same tap.
                    if !pluto_core::media::loads_by_itself(&parsed, sources)
                        || session.refused_asset(&key)
                    {
                        return None;
                    }
                }
                if session.start_asset(&key) {
                    let hub = std::sync::Arc::downgrade(&self.hub);
                    std::thread::spawn(move || {
                        let bytes = match &sources {
                            Some(sources) => pluto_core::http::try_get_public(&parsed, |hop| {
                                pluto_core::media::loads_by_itself(hop, sources)
                            }),
                            None => pluto_core::http::get(&parsed)
                                .ok_or(pluto_core::http::GetError::Failed),
                        };
                        let image = bytes.and_then(|b| {
                            crate::images::raster(&b).ok_or(pluto_core::http::GetError::Failed)
                        });
                        if let Some(hub) = hub.upgrade() {
                            hub.update(|app, _| app.session.finish_asset(key, image));
                        }
                    });
                }
                None
            }
            ImageSource::Blocked => None,
        }
    }

    /// Whether the rule for what loads without a tap refused the answer's
    /// remote image `src` while loading it: it then waits for a tap, like
    /// an image that never qualified.
    pub fn markdown_image_refused(&self, src: String) -> bool {
        use pluto_core::media::{ImageSource, classify, remote_image_url};
        let ImageSource::Direct(url) = classify(&src, None) else {
            return false;
        };
        remote_image_url(&url).is_some_and(|parsed| {
            self.read(|app| app.session.refused_asset(&format!("direct:{parsed}")))
        })
    }

    /// A message's image, asked for on first use.
    pub fn attachment(&self, id: String) -> Option<Vec<u8>> {
        self.hub
            .lock()
            .session
            .attachment(&id)
            .map(|bytes| bytes.to_vec())
    }

    /// Answers an approval; returns the key to follow (`reply_state`).
    pub fn respond(&self, thread: String, request: String, decision: String) -> String {
        self.update(|app, _| {
            let mut command = pluto_core::model::command("runtime-request.respond", &thread);
            command["requestId"] = json!(request);
            command["decision"] = json!(decision);
            app.session.dispatch_tracked(command)
        })
    }

    /// Picks (or unpicks) a question's option; a typed answer clears.
    pub fn pick_answer(&self, thread: String, request: String, question: String, value: String) {
        self.update(|app, _| {
            change_answer(app, &thread, &request, &question, |question, draft| {
                requests::toggle_option(question, draft, &value);
            });
        });
    }

    /// A typed answer replaces the picked options.
    pub fn type_answer(&self, thread: String, request: String, question: String, text: String) {
        // The field keeps its own text: the card is built again only when
        // the question starts or stops being answered (Submit depends on it),
        // or the field starts or stops being empty.
        let changed = {
            let mut app = self.hub.lock();
            change_answer(&mut app, &thread, &request, &question, |question, draft| {
                requests::type_answer(question, draft, text)
            })
        };
        if changed {
            self.update(|_, _| {});
        }
    }

    /// An answer's markdown blocks (`Item::Answer`).
    pub fn answer_blocks(&self, key: String) -> Vec<Block> {
        let run_id = match answers().get(&key) {
            Some(answer) if answer.blocks.is_none() => answer.run_id.clone(),
            Some(answer) => return answer.blocks.as_deref().cloned().unwrap_or_default(),
            None => return Vec::new(),
        };
        let sources = answer_sources(self, run_id.as_deref());
        let mut answers = answers();
        let Some(answer) = answers.get_mut(&key) else {
            return Vec::new();
        };
        let mut blocks = markdown::blocks(&answer.text);
        for block in &mut blocks {
            if let BlockKind::Image {
                src,
                loads_by_itself,
                ..
            } = &mut block.kind
            {
                *loads_by_itself = image_loads_by_itself(src, &sources);
            }
        }
        answer
            .blocks
            .get_or_insert_with(|| Arc::new(blocks))
            .as_ref()
            .clone()
    }

    /// Submits a question card's answers; the key to follow, once ready.
    pub fn submit_answers(&self, thread: String, request: String) -> Option<String> {
        self.update(|app, _| {
            let input = pending_input(app, &thread, &request)?;
            let built = ready_answers(app, &input)?;
            let mut command = pluto_core::model::command("runtime-request.respond", &thread);
            command["requestId"] = json!(request);
            command["answers"] = serde_json::Value::Object(built);
            Some(app.session.dispatch_tracked(command))
        })
    }

    pub fn dismiss_question(&self, thread: String, request: String) -> String {
        self.update(|app, _| {
            let mut command = pluto_core::model::command("thread.user-input.dismiss", &thread);
            command["requestId"] = json!(request);
            app.session.dispatch_tracked(command)
        })
    }

    pub fn reply_state(&self, key: String) -> ReplyState {
        self.read(|app| {
            let reply = app.session.replies.get(&key);
            ReplyState {
                waiting: app.session.waiting(&key),
                done: reply.is_some(),
                error: reply.and_then(|r| r.as_ref().err().cloned()),
            }
        })
    }

    /// Loads a session without a server, for looking at the screens in a
    /// debug build: `{"config", "shell", "thread", "detail"}` as the server
    /// streams them, `thread` opened with `detail`.
    pub fn load_demo(&self, json: String) -> Option<String> {
        let demo: serde_json::Value = match serde_json::from_str(&json) {
            Ok(value) => value,
            Err(error) => return Some(error.to_string()),
        };
        self.update(|app, _| {
            let s = &mut app.session;
            // Over a connected session, its images still come from the server.
            if !s.net.in_session() {
                if s.link.address().is_empty() {
                    s.link.aim("http://demo.invalid:3773".into(), None);
                }
                s.net = Net::Connected;
                s.state.config_event(&demo["config"]);
            }
            if let Err(error) = s.state.shell(&demo["shell"]) {
                return Some(error);
            }
            s.listed = true;
            if let Some(id) = demo["thread"].as_str() {
                s.selected = Some(id.to_owned());
                // The demo's thread is on no server: nothing to subscribe to.
                let _ = s.state.select(Some(id));
                if let Err(error) = s.state.thread(id, &demo["detail"]) {
                    return Some(error);
                }
            }
            None
        })
    }

    /// Drops the replies under `prefix`.
    pub fn forget(&self, prefix: String) {
        self.update(|app, _| app.session.forget(&prefix));
    }

    /// A one-shot request (`payload` as JSON); its reply arrives under
    /// `key` (`reply_json`).
    pub fn request(&self, key: String, method: String, payload: String) {
        let payload = serde_json::from_str(&payload).unwrap_or_else(|_| json!({}));
        self.update(|app, _| app.session.request(key, intern(&method), payload));
    }

    /// A request whose reply is only checked for failure (a toast).
    pub fn mutate(&self, method: String, payload: String) {
        let payload = serde_json::from_str(&payload).unwrap_or_else(|_| json!({}));
        self.update(|app, _| app.session.mutate(intern(&method), payload));
    }

    /// The reply to `key`: its JSON, or its failure; `None` while none came.
    pub fn reply_json(&self, key: String) -> Option<JsonReply> {
        self.read(|app| {
            app.session.replies.get(&key).map(|reply| match reply {
                Ok(value) => JsonReply {
                    ok: Some(value.to_string()),
                    error: None,
                },
                Err(error) => JsonReply {
                    ok: None,
                    error: Some(error.clone()),
                },
            })
        })
    }

    /// A command for `thread` with its id and time (`pluto_core::model::command`),
    /// as JSON to complete before `dispatch`.
    pub fn command_json(&self, kind: String, thread: String) -> String {
        pluto_core::model::command(&kind, &thread).to_string()
    }

    /// Sends a command (JSON); its failure shows as a toast.
    pub fn dispatch(&self, command: String) -> bool {
        let Ok(command) = serde_json::from_str(&command) else {
            return false;
        };
        self.update(|app, _| app.session.dispatch(command))
    }

    /// Sends a command (JSON) whose reply `reply_state` follows; the key.
    pub fn dispatch_tracked(&self, command: String) -> String {
        let command = serde_json::from_str(&command).unwrap_or_else(|_| json!({}));
        self.update(|app, _| app.session.dispatch_tracked(command))
    }

    /// The server's settings (`config.settings`) as JSON.
    pub fn settings_json(&self) -> String {
        self.read(|app| app.session.settings().to_string())
    }

    /// The server's config (`providers`, `environment`, …) as JSON.
    pub fn config_json(&self) -> String {
        self.read(|app| app.session.state.config.to_string())
    }

    /// A `server.updateSettings` patch (`value` as JSON), applied locally at
    /// once.
    pub fn update_setting(&self, key: String, value: String) {
        let value = serde_json::from_str(&value).unwrap_or(serde_json::Value::Null);
        self.update(|app, _| app.session.update_setting(&key, value));
    }

    /// The phone's own settings (`prefs`) as JSON.
    pub fn pref_json(&self, key: String) -> String {
        self.read(|app| app.session.prefs.get(&key).to_string())
    }

    pub fn set_pref(&self, key: String, value: String) {
        let value = serde_json::from_str(&value).unwrap_or(serde_json::Value::Null);
        self.update(|app, _| app.session.prefs.set(&key, value));
    }

    /// The scheduled tasks once listed, as a JSON array, or their failure.
    pub fn tasks_json(&self) -> Option<JsonReply> {
        self.read(|app| {
            app.session.tasks.as_ref().map(|tasks| match tasks {
                Ok(list) => JsonReply {
                    ok: Some(serde_json::Value::Array(list.clone()).to_string()),
                    error: None,
                },
                Err(error) => JsonReply {
                    ok: None,
                    error: Some(error.clone()),
                },
            })
        })
    }
}

/// A reply as JSON, or its failure.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct JsonReply {
    pub ok: Option<String>,
    pub error: Option<String>,
}

/// A method name the protocol keeps for the connection's life (it wants a
/// `&'static str`): leaked once per distinct name Kotlin asks for, a fixed
/// handful in practice.
pub fn intern(name: &str) -> &'static str {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(found) = names.iter().find(|n| **n == name) {
        return found;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(leaked);
    leaked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::fake_server::{Server, online_with};

    #[test]
    fn remote_images_load_by_themselves_only_from_the_sources() {
        let sources = std::collections::HashSet::from(["docs.rs".to_owned()]);
        assert!(image_loads_by_itself("https://docs.rs/logo.png", &sources));
        assert!(image_loads_by_itself("//docs.rs/logo.png", &sources));
        assert!(!image_loads_by_itself(
            "https://docs.rs/logo.png?t=1",
            &sources
        ));
        assert!(!image_loads_by_itself(
            "https://cdn.example.net/a.png",
            &sources
        ));
        assert!(!image_loads_by_itself(
            "https://docs.rs/logo.png",
            &Default::default()
        ));
        // Nothing leaves the phone for these.
        assert!(image_loads_by_itself(
            "data:image/png;base64,AAAA",
            &sources
        ));
        assert!(image_loads_by_itself("/workspace/chart.png", &sources));
    }

    struct Silent;
    impl crate::Listener for Silent {
        fn changed(&self) {}
    }

    /// A server that answers one request with PNG bytes.
    fn serve_png() -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/chart.png", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request);
            let body = b"\x89PNG fake";
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        (url, server)
    }

    #[test]
    fn an_image_the_rule_refused_waits_for_a_tap_then_loads() {
        use pluto_core::http::GetError;
        let core = Core::new(String::new(), true, Arc::new(Silent));
        core.hub.lock().session.selected = Some("thread".to_owned());
        let (src, server) = serve_png();
        let key = format!("direct:{src}");

        // The rule refused the automatic load: stored as waiting, not as a failure.
        core.hub
            .lock()
            .session
            .finish_asset(key.clone(), Err(GetError::Refused));
        assert!(core.markdown_image_refused(src.clone()));
        assert_eq!(
            core.markdown_image(src.clone(), "answer".into(), false),
            None
        );
        assert!(core.markdown_image_refused(src.clone()));
        assert!(matches!(
            core.hub.lock().session.assets.get(&key),
            Some(crate::session::Asset::Refused)
        ));

        // A tap fetches it, with the plain GET.
        assert_eq!(
            core.markdown_image(src.clone(), "answer".into(), true),
            None
        );
        let started = std::time::Instant::now();
        let bytes = loop {
            if let Some(bytes) = core.markdown_image(src.clone(), "answer".into(), true) {
                break bytes;
            }
            assert!(started.elapsed().as_secs() < 5, "the tap never loaded it");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(bytes.starts_with(b"\x89PNG"));
        assert!(!core.markdown_image_refused(src));
        server.join().unwrap();
    }

    #[test]
    fn a_failed_load_is_not_a_refusal() {
        use pluto_core::http::GetError;
        let core = Core::new(String::new(), true, Arc::new(Silent));
        let src = "https://docs.rs/a.png".to_owned();
        core.hub.lock().session.finish_asset(
            "direct:https://docs.rs/a.png".to_owned(),
            Err(GetError::Failed),
        );
        assert!(!core.markdown_image_refused(src));
    }

    const AT: &str = "2026-01-01T00:00:00.000Z";

    /// A phone with thread `t` open on `projection`'s runs, messages, turn
    /// items and rows.
    fn open_thread(projection: serde_json::Value) -> Arc<Core> {
        let core = Core::new(String::new(), true, Arc::new(Silent));
        core.update(|app, _| {
            let state = &mut app.session.state;
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
                "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
                "threads": [{"id": "t", "projectId": "p", "title": "T", "createdAt": AT,
                    "updatedAt": AT, "status": "running", "latestRunId": "r1",
                    "activeRunId": "r1"}]}});
            state.shell(&shell).unwrap();
            let mut projection = projection;
            projection["thread"] = json!({"id": "t", "projectId": "p", "title": "T"});
            projection["updatedAt"] = json!(AT);
            let detail =
                json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection});
            state.thread("t", &detail).unwrap();
        });
        core
    }

    fn thread_event(core: &Core, sequence: u64, kind: &str, payload: serde_json::Value) {
        core.update(|app, _| {
            let event = json!({"kind": "event", "sequence": sequence, "event": {
                "id": format!("e{sequence}"), "threadId": "t", "type": kind, "occurredAt": AT,
                "payload": payload}});
            app.session.state.thread("t", &event).unwrap();
        });
    }

    fn a_run(id: &str, ordinal: u64, status: &str) -> serde_json::Value {
        json!({"id": id, "threadId": "t", "ordinal": ordinal, "status": status,
            "userMessageId": format!("m-{id}"), "requestedAt": AT})
    }

    fn user_message(run: &str, ordinal: u64, intent: &str) -> serde_json::Value {
        json!({"id": format!("i-{run}"), "threadId": "t", "runId": run, "ordinal": ordinal,
            "status": "completed", "updatedAt": AT, "type": "user_message",
            "messageId": format!("m-{run}"), "text": format!("ask {run}"),
            "inputIntent": intent})
    }

    fn shown_row(item: &serde_json::Value) -> serde_json::Value {
        json!({"position": 0, "visibility": "local", "sourceThreadId": "t",
            "sourceItemId": item["id"], "item": item})
    }

    /// The user's messages on the open thread's screen: their keys and texts.
    fn asked(core: &Core) -> Vec<(String, String)> {
        core.thread("t".into())
            .items
            .into_iter()
            .filter_map(|item| match item {
                Item::User { key, text, .. } => Some((key, text)),
                _ => None,
            })
            .collect()
    }

    fn pair(key: &str, text: &str) -> (String, String) {
        (key.into(), text.into())
    }

    /// The open thread's screen once its only turn did `item`, before a last answer.
    fn after(kind: &str, fields: serde_json::Value) -> Vec<Item> {
        let mut did = json!({"id": "i", "threadId": "t", "runId": "r1", "ordinal": 2,
            "status": "completed", "updatedAt": AT, "type": kind});
        for (key, value) in fields.as_object().unwrap() {
            did[key] = value.clone();
        }
        let asked = user_message("r1", 1, "turn_start");
        let answer = json!({"id": "a", "threadId": "t", "runId": "r1", "ordinal": 3,
            "status": "completed", "updatedAt": AT, "type": "assistant_message",
            "messageId": "a", "text": "Done."});
        let core = open_thread(json!({"runs": [a_run("r1", 1, "running")],
            "turnItems": [asked, did, answer],
            "visibleTurnItems": [shown_row(&asked), shown_row(&did), shown_row(&answer)]}));
        core.thread("t".into()).items
    }

    /// What the phone writes of `item`, a line each: its words, the text beside them, and whether it
    /// failed.
    fn lines(kind: &str, fields: serde_json::Value) -> Vec<(String, Option<String>, bool)> {
        let line = |work: Work| (work.label, work.code, work.failed);
        let items = after(kind, fields).into_iter();
        let works = items.filter_map(|item| match item {
            Item::Works { entries, .. } => Some(entries),
            _ => None,
        });
        works.flatten().map(line).collect()
    }

    /// The same, of a call, which has one line.
    fn written(kind: &str, fields: serde_json::Value) -> (String, Option<String>, bool) {
        let mut lines = lines(kind, fields);
        assert_eq!(lines.len(), 1, "{lines:?}");
        lines.remove(0)
    }

    #[test]
    fn what_an_agent_sent_is_an_answer() {
        let sent = |output: serde_json::Value| {
            after(
                "dynamic_tool",
                json!({"toolName": "mcp__t3-code__send_to_user", "output": output,
                    "input": {"message": "The build is **green**."}}),
            )
        };
        let shown = sent(json!({"sentMessage": "The build is **green**."}));
        let answers = shown.iter().filter_map(|item| match item {
            Item::Answer { key, .. } => Some(key.as_str()),
            _ => None,
        });
        assert_eq!(answers.collect::<Vec<_>>(), ["a:i", "a:a"]);
        assert!(!shown.iter().any(|item| matches!(item, Item::Works { .. })));
        // It was not shown to the user: the call says so.
        let refused = json!({"toolName": "mcp__t3-code__send_to_user",
            "output": {"isError": true}});
        assert_eq!(
            written("dynamic_tool", refused),
            ("Failed to send a message".into(), None, true)
        );
    }

    #[test]
    fn a_call_reads_as_on_the_desktop() {
        let command = |fields: serde_json::Value| {
            let mut all = json!({"input": "rm -rf target"});
            for (key, value) in fields.as_object().unwrap() {
                all[key] = value.clone();
            }
            written("command_execution", all)
        };
        let code = Some("rm -rf target".to_owned());
        assert_eq!(command(json!({})), ("Ran rm".into(), code.clone(), false));
        let refused = json!({"status": "cancelled", "toolNonExecutionKind": "declined"});
        assert_eq!(command(refused), ("Declined rm".into(), code.clone(), true));
        let told = json!({"description": "Clean the build", "exitCode": 1});
        assert_eq!(
            command(told),
            ("Failed · Clean the build".into(), code, true)
        );
        let tool = json!({"toolName": "mcp__t3-code__ci_logs", "input": {}});
        assert_eq!(
            written("dynamic_tool", tool),
            ("Read CI logs".into(), None, false)
        );
        // A file, with what was done to it when the server says.
        let file = |operation: serde_json::Value| {
            let fields = json!({"fileName": "src/app.rs", "operation": operation});
            written("file_change", fields)
        };
        assert_eq!(
            file(json!("create")),
            ("Created src/app.rs".into(), None, false)
        );
        assert_eq!(
            file(serde_json::Value::Null),
            ("Changed src/app.rs".into(), None, false)
        );
        // What says no more than its title keeps it.
        let search = json!({"patterns": ["egui", "wgpu"]});
        assert_eq!(
            written("web_search", search),
            ("Searched the web".into(), Some("egui, wgpu".into()), false)
        );
    }

    /// The server keeps the answers by their questions' ids, whatever the order they were asked in.
    #[test]
    fn an_answer_stands_under_its_own_question() {
        let asks = |id: &str, more: serde_json::Value| {
            let mut asked = json!({"id": id, "question": format!("{id}?"), "options": [
                {"label": "Light blue", "value": "sky"}, {"label": "Green", "value": "leaf"}]});
            for (key, value) in more.as_object().unwrap() {
                asked[key] = value.clone();
            }
            asked
        };
        let one = || json!({});
        let asked = json!({
            "questions": [asks("Which", one()), asks("Any note", one()), asks("Colors", one()),
                asks("Files", one()), asks("Extras", json!({"multiSelect": true})),
                asks("How many", one())],
            "questionAnswer": {"requestId": "x", "answers": {
                "How many": "Three", "Colors": ["sky", "leaf", "Mauve"], "Any note": "",
                "Extras": [], "Which": {"answers": ["leaf"]}},
                "attachmentsByQuestionId": {"Files": [{"name": "a.png"}, {"name": "b.pdf"}]}}});
        let said: Vec<String> = lines("user_input_request", asked)
            .into_iter()
            .map(|(label, ..)| label)
            .collect();
        assert_eq!(
            said,
            [
                "Which?",
                "Green",
                "Any note?",
                "Colors?",
                "Light blue, Green, Mauve",
                "Files?",
                "a.png, b.pdf",
                "Extras?",
                "None selected",
                "How many?",
                "Three"
            ]
        );
    }

    /// Both can be long, and nothing opens a line.
    #[test]
    fn a_question_and_its_answer_are_shown_whole() {
        let whole = |kind: &str, fields: serde_json::Value| {
            let mut whole = Vec::new();
            for item in after(kind, fields) {
                if let Item::Works { entries, .. } = item {
                    whole.extend(entries.iter().map(|work| work.whole));
                }
            }
            whole
        };
        let asked = json!({"questions": [{"id": "q", "question": "Which color?"}],
            "questionAnswer": {"requestId": "x", "answers": {"q": "Blue"}}});
        assert_eq!(whole("user_input_request", asked), [true, true]);
        assert_eq!(whole("command_execution", json!({"input": "ls"})), [false]);
    }

    #[test]
    fn work_that_speaks_of_an_error_is_not_marked_as_failed() {
        let marked = |kind: &str, status: &str| {
            let error = "It came from this: no such file or directory.";
            let fields = json!({"status": status, "pattern": error, "patterns": [error],
                "title": "Read the log", "prompt": "Read it", "result": error,
                "subagentId": "s", "childThreadId": null, "origin": "app",
                "driver": "claudeAgent", "providerInstanceId": "claudeAgent"});
            written(kind, fields).2
        };
        for kind in ["subagent", "file_search", "web_search"] {
            assert!(!marked(kind, "completed"), "{kind}");
            assert!(marked(kind, "failed"), "{kind}");
        }
    }

    #[test]
    fn an_answered_question_shows_its_answer() {
        let question = |id: &str, text: &str| json!({"id": id, "question": text, "options": [{"label": "Blue", "value": "b"}]});
        let asked = json!({
            "questions": [question("q", "Which color?"), question("r", "How many?")],
            "questionAnswer": {"requestId": "x", "answers": {"q": "b", "r": "Three"}}});
        let line = |text: &str| (text.to_owned(), None, false);
        assert_eq!(
            lines("user_input_request", asked),
            ["Which color?", "Blue", "How many?", "Three"].map(line)
        );
        // An answer whose question is lost.
        let lost = json!({"questionAnswer": {"requestId": "x", "answers": {}}});
        assert_eq!(
            lines("user_input_request", lost),
            [line("Answered questions")]
        );
    }

    #[test]
    fn a_queued_message_shows_after_the_conversation_and_once_when_its_run_starts() {
        let first = user_message("r1", 1, "turn_start");
        let core = open_thread(json!({
            "runs": [a_run("r1", 1, "running")], "messages": [], "turnItems": [first],
            "visibleTurnItems": [shown_row(&first)]}));
        let text = json!({"id": "m-r2", "threadId": "t", "runId": "r2", "role": "user",
            "text": "ask r2", "attachments": [{"type": "file", "id": "f", "name": "notes.pdf"}]});
        thread_event(&core, 2, "run.created", a_run("r2", 2, "queued"));
        thread_event(&core, 3, "message.updated", text);
        thread_event(
            &core,
            4,
            "turn-item.updated",
            user_message("r2", 2, "queued_turn"),
        );
        let both = [pair("u:m-r1", "ask r1"), pair("u:m-r2", "ask r2")];
        assert_eq!(asked(&core), both);
        // After everything else, with its file.
        let last = core.thread("t".into()).items.pop();
        let Some(Item::User { chips, .. }) = last else {
            panic!("the queued message is not last: {last:?}");
        };
        assert_eq!(chips[0].label, "notes.pdf");
        // Its run starts: the conversation holds it, under the same key.
        thread_event(&core, 5, "run.updated", a_run("r2", 2, "running"));
        assert_eq!(asked(&core), both);
        // One cancelled in the queue never reached the agent.
        thread_event(&core, 6, "run.created", a_run("r3", 3, "queued"));
        thread_event(
            &core,
            7,
            "turn-item.updated",
            user_message("r3", 3, "queued_turn"),
        );
        assert_eq!(asked(&core).len(), 3, "known by its turn item alone");
        thread_event(&core, 8, "run.updated", a_run("r3", 3, "cancelled"));
        assert_eq!(asked(&core), both);
    }

    #[test]
    fn queued_messages_of_a_snapshot_follow_the_queue() {
        let message = |run: &str| {
            json!({"id": format!("m-{run}"), "threadId": "t", "runId": run, "role": "user",
                "text": format!("ask {run}")})
        };
        let mut last = a_run("r2", 2, "queued");
        last["queuePosition"] = json!(9);
        let mut next = a_run("r3", 3, "queued");
        next["queuePosition"] = json!(1);
        // An automatic run's message is not the user's.
        let mut wake = message("r4");
        wake["notification"] = json!({});
        // An older server's rows hold the queued messages too; one that
        // starts a turn is in the conversation before its run leaves the
        // queue.
        let queued = user_message("r5", 5, "queued_turn");
        let starting = user_message("r6", 6, "turn_start");
        let core = open_thread(json!({
            "runs": [a_run("r1", 1, "running"), last, next, a_run("r4", 4, "queued"),
                a_run("r5", 5, "queued"), a_run("r6", 6, "queued")],
            "messages": [message("r2"), message("r3"), wake, message("r5"), message("r6")],
            "turnItems": [queued, starting],
            "visibleTurnItems": [shown_row(&queued), shown_row(&starting)]}));
        assert_eq!(
            asked(&core),
            [
                pair("u:m-r6", "ask r6"),
                pair("u:m-r3", "ask r3"),
                pair("u:m-r5", "ask r5"),
                pair("u:m-r2", "ask r2")
            ]
        );
    }

    /// Thread `t` open on the pending `requests` (`q0`, `q1`, …: their kind and
    /// their item's fields), from a server of `version`.
    fn asking(version: &str, requests: &[(&str, serde_json::Value)]) -> (Arc<Core>, Server) {
        let mut waiting = Vec::new();
        let mut items = Vec::new();
        for (index, (kind, fields)) in requests.iter().enumerate() {
            let id = format!("q{index}");
            let mut capability = fields["capability"].clone();
            if capability.is_null() {
                capability = json!({"type": "live", "providerSessionId": "s"});
            }
            waiting.push(
                json!({"id": id, "nodeId": "n", "kind": kind, "status": "pending",
                "responseCapability": capability, "createdAt": AT}),
            );
            let shown = match *kind {
                "user_input" => "user_input_request",
                _ => "approval_request",
            };
            let mut item = json!({"id": format!("i{index}"), "threadId": "t", "type": shown,
                "requestId": id, "ordinal": 1, "status": "waiting", "updatedAt": AT});
            for (key, value) in fields.as_object().unwrap() {
                item[key] = value.clone();
            }
            items.push(item);
        }
        let core = open_thread(json!({"runs": [a_run("r1", 1, "running")], "messages": [],
            "turnItems": items, "visibleTurnItems": [], "runtimeRequests": waiting}));
        let config = json!({"settings": {}, "environment": {"serverVersion": version}});
        let server = online_with(&core, config);
        (core, server)
    }

    /// Inventory 1.8: a thread in a task folder, whose two repositories hold a file of the same
    /// path. The card names each as the turn's diff does, so that a tap opens the right one.
    #[test]
    fn a_tap_on_a_repositorys_file_finds_it_in_the_turns_diff() {
        let scope = |id: &str, cwd: &str| {
            json!({"id": id, "parentScopeId": "root", "cwd": cwd, "label": id,
                "repositoryPath": cwd})
        };
        let checkpoint = |scope: &str, turn: Option<u64>, files: serde_json::Value| {
            json!({"id": format!("c-{scope}"), "scopeId": scope, "runId": "r1", "status": "ready",
                "ordinalWithinScope": 1, "appRunOrdinal": turn, "files": files})
        };
        let changed = |path: &str| json!([{"path": path, "additions": 2, "deletions": 1}]);
        let shown = |own: serde_json::Value| {
            let prompt = user_message("r1", 1, "turn_start");
            let answer = json!({"id": "i-a", "threadId": "t", "runId": "r1", "ordinal": 2,
                "status": "completed", "updatedAt": AT, "type": "assistant_message",
                "messageId": "a", "text": "Done"});
            let core = open_thread(json!({
                "runs": [a_run("r1", 1, "completed")],
                "messages": [{"id": "a", "threadId": "t", "runId": "r1", "role": "assistant",
                    "text": "Done"}],
                "turnItems": [prompt, answer],
                "visibleTurnItems": [shown_row(&prompt), shown_row(&answer)],
                "checkpointScopes": [{"id": "root", "cwd": "/task"}, scope("api", "/task/api"),
                    scope("web", "/task/web")],
                // The server writes the repositories' checkpoints first here: they have no turn.
                "checkpoints": [checkpoint("api", None, changed("src/main.rs")),
                    checkpoint("web", None, changed("src/main.rs")),
                    checkpoint("root", Some(1), own)]}));
            let mut cards = core.thread("t".into()).items.into_iter();
            let changes = cards.find_map(|item| match item {
                Item::Answer { changes, .. } => changes,
                _ => None,
            });
            (core, changes.expect("the answer has its card"))
        };
        let (core, card) = shown(json!([]));
        let names: Vec<&str> = card.files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(names, ["api/src/main.rs", "web/src/main.rs"]);
        assert_eq!((card.additions, card.deletions), (4, 2));

        let view = core.diff("t".into(), Some("r1".into()));
        let key = view.key.expect("the turn has a range");
        let patch = "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n\
            +++ b/src/main.rs\n@@ -1 +1 @@\n-a\n+b\n";
        core.update(|app, _| {
            app.session.replies.insert(
                key.clone(),
                Ok(json!({"diff": "", "repositories": [
                    {"name": "api", "relativePath": "api", "diff": patch},
                    {"name": "web", "relativePath": "web", "diff": patch}]})),
            );
        });
        let files = core.diff_files(key);
        let found: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(found, names);
        let state = core.diff("t".into(), Some("r1".into())).state;
        assert!(matches!(
            state,
            crate::diff::DiffState::Files { count: 2, .. }
        ));

        // The thread's own files come first.
        let (_, card) = shown(changed("notes.md"));
        assert_eq!(card.files[0].path, "notes.md");
        assert_eq!(card.files.len(), 3);
    }

    fn approvals(requests: &[(&str, serde_json::Value)]) -> Vec<ApprovalCard> {
        let (core, _server) = asking("0.1.17", requests);
        let cards = core.thread("t".into()).approvals;
        assert_eq!(cards.len(), requests.len());
        cards
    }

    /// The text of the parts, the names of what would not show in brackets.
    fn read(parts: &[TextPart]) -> String {
        let shown = parts.iter().map(|part| match part.named {
            true => format!("[{}]", part.text),
            false => part.text.clone(),
        });
        shown.collect()
    }

    #[test]
    fn an_approval_shows_what_would_not_show_and_why_it_is_asked() {
        let cards = approvals(&[
            (
                "command",
                json!({"prompt": "rm \u{202E}fdp.txt", "reason": "Not\u{200B} needed any more",
                    "fullAccessOverride": "ask_rule"}),
            ),
            // The present server sends none of it.
            ("command", json!({"prompt": "ls"})),
            (
                "mcp-elicitation",
                json!({"prompt": "Read your mail?", "appName": "Mail"}),
            ),
            (
                "command",
                json!({"capability": {"type": "not_resumable", "reason": "exited"},
                    "reason": 3, "fullAccessOverride": "later"}),
            ),
        ]);
        let first = &cards[0];
        assert_eq!(read(&first.detail), "rm [U+202E]fdp.txt");
        assert_eq!(read(&first.reason), "Not[U+200B] needed any more");
        assert!(first.why.as_deref().unwrap().contains("ask rule"));
        assert!(first.code && first.gone.is_none() && first.hooks.is_empty());
        let plain = &cards[1];
        assert_eq!(read(&plain.detail), "ls");
        assert_eq!((plain.reason.len(), plain.why.as_ref()), (0, None));
        // A sentence is not set as code.
        assert!(!cards[2].code);
        let gone = &cards[3];
        assert!(
            gone.gone
                .as_deref()
                .unwrap()
                .contains("Provider process is gone")
        );
        assert_eq!((gone.detail.len(), gone.reason.len()), (0, 0));
        assert!(gone.why.as_deref().unwrap().ends_with("later"));
    }

    #[test]
    fn nothing_beside_an_approvals_text_goes_unseen() {
        let options = json!([
            {"decision": "accept", "label": "All\u{202E}ow", "warning": "Sen\u{AD}ds"},
            {"decision": "acceptAlways", "label": "Al\u{200B}ways"}]);
        let fields = json!({"prompt": "Read your mail?", "appName": "Ma\u{200B}il",
            "fullAccessOverride": "la\u{200B}ter", "options": options});
        let card = &approvals(&[("mcp-elicitation", fields)])[0];
        assert_eq!(card.app.as_deref(), Some("MaU+200Bil"));
        assert_eq!(card.pair[0].label, "AllU+202Eow");
        assert_eq!(card.rest[0].label, "AlU+200Bways");
        assert_eq!(card.warnings, ["SenU+00ADds"]);
        assert!(card.why.as_deref().unwrap().ends_with("laU+200Bter"));
    }

    #[test]
    fn an_approval_lists_the_hooks_a_push_would_run() {
        let hooks = json!({"branch": "main", "files": [".git/hooks/pre-push"],
            "commands": [{"name": "lint", "command": "make\u{200B} lint"}], "later": 1});
        let cards = approvals(&[
            ("command", json!({"prompt": "git push", "pushHooks": hooks})),
            (
                "command",
                json!({"prompt": "git push", "pushHooks": "all of them"}),
            ),
        ]);
        let card = &cards[0];
        assert_eq!(card.label, "Push hooks approval requested");
        assert_eq!(read(&card.detail), "Run this repository's push hooks?");
        assert!(!card.code);
        let rows: Vec<_> = card
            .hooks
            .iter()
            .map(|row| (row.label.as_str(), read(&row.text), row.code))
            .collect();
        let row = |label, text: &str, code| (label, text.to_owned(), code);
        assert_eq!(
            rows,
            [
                row("Branch", "main", true),
                row("Hook file", ".git/hooks/pre-push", true),
                row("Configured hook", "lint", false),
                row("", "make[U+200B] lint", true),
                row("later", "1", true),
            ]
        );
        // What cannot be read is listed as sent.
        assert_eq!(read(&cards[1].hooks[0].text), "all of them");
    }

    fn question(id: &str, fields: serde_json::Value) -> serde_json::Value {
        let mut question = json!({"id": id, "header": id, "question": format!("{id}?"),
            "options": [{"label": "A"}, {"label": "B"}, {"label": "C"}]});
        for (key, value) in fields.as_object().unwrap() {
            question[key] = value.clone();
        }
        question
    }

    fn asked_questions(core: &Core) -> QuestionCard {
        let mut cards = core.thread("t".into()).questions;
        assert_eq!(cards.len(), 1);
        cards.remove(0)
    }

    fn pick(core: &Core, question: &str, value: &str) {
        core.pick_answer("t".into(), "q0".into(), question.into(), value.into());
    }

    fn type_in(core: &Core, question: &str, text: &str) {
        core.type_answer("t".into(), "q0".into(), question.into(), text.into());
    }

    /// The answers sent, once the card can be submitted.
    fn submitted(core: &Core, server: &Server) -> Option<serde_json::Value> {
        core.submit_answers("t".into(), "q0".into())?;
        let mut commands = server.commands();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0]["requestId"], "q0");
        Some(commands.remove(0)["answers"].clone())
    }

    #[test]
    fn an_answer_starts_from_the_text_it_came_with() {
        let questions = json!([question(
            "name",
            json!({"options": [],
            "initialAnswer": "feat: \n\nbody "})
        )]);
        let ask = || asking("0.1.17", &[("user_input", json!({"questions": questions}))]);
        let (core, server) = ask();
        let card = asked_questions(&core);
        assert_eq!(card.questions[0].custom, "feat: \n\nbody ");
        assert!(card.questions[0].literal && card.ready);
        // Submitted as it came, spaces and lines included.
        assert_eq!(
            submitted(&core, &server),
            Some(json!({"name": "feat: \n\nbody "}))
        );
        // Typed over, or emptied: what the field holds is the answer.
        for text in [" fix: x ", ""] {
            let (core, server) = ask();
            type_in(&core, "name", text);
            assert_eq!(asked_questions(&core).questions[0].custom, text);
            assert_eq!(submitted(&core, &server), Some(json!({"name": text})));
        }
    }

    #[test]
    fn an_optional_question_may_be_left() {
        let questions = json!([
            question("must", json!({})),
            question("may", json!({"required": false}))
        ]);
        let (core, server) = asking("0.1.17", &[("user_input", json!({"questions": questions}))]);
        let card = asked_questions(&core);
        assert_eq!(card.questions[0].hint, None);
        assert_eq!(card.questions[1].hint.as_deref(), Some("Optional"));
        assert_eq!((card.answered, card.needed, card.ready), (0, 1, false));
        pick(&core, "must", "A");
        let card = asked_questions(&core);
        assert_eq!((card.answered, card.needed, card.ready), (1, 1, true));
        assert_eq!(submitted(&core, &server), Some(json!({"must": "A"})));
    }

    #[test]
    fn a_minimum_of_options_is_said_and_kept() {
        let several = json!({"multiSelect": true, "minSelections": 2, "required": true});
        let questions = json!([question("which", several)]);
        let (core, server) = asking("0.1.17", &[("user_input", json!({"questions": questions}))]);
        let hint = asked_questions(&core).questions[0].hint.clone();
        assert_eq!(hint.as_deref(), Some("Select at least 2 options."));
        assert_eq!(submitted(&core, &server), None);
        pick(&core, "which", "A");
        // Text does not stand in for the options asked.
        type_in(&core, "which", "all of them");
        assert!(!asked_questions(&core).ready);
        pick(&core, "which", "A");
        assert!(!asked_questions(&core).ready);
        pick(&core, "which", "C");
        assert!(asked_questions(&core).ready);
        assert_eq!(
            submitted(&core, &server),
            Some(json!({"which": ["A", "C"]}))
        );
    }

    #[test]
    fn checking_nothing_is_an_answer_where_the_server_takes_it() {
        let questions = json!([question("which", json!({"multiSelect": true}))]);
        let ask = |version| asking(version, &[("user_input", json!({"questions": questions}))]);
        let (core, server) = ask("0.1.17");
        assert_eq!(
            asked_questions(&core).questions[0].hint.as_deref(),
            Some("Select one or more options.")
        );
        assert_eq!(submitted(&core, &server), Some(json!({"which": []})));
        // The present server refuses it, or tells the agent nothing.
        for version in ["0.1.0", ""] {
            let (core, server) = ask(version);
            assert!(!asked_questions(&core).ready);
            assert_eq!(submitted(&core, &server), None);
        }
    }

    #[test]
    fn a_picked_option_clears_the_text_on_screen() {
        // Whether the question is answered before anything is typed, after,
        // or neither: a server that takes nothing checked, one that does not,
        // and a minimum that text does not stand in for.
        let any = json!({"multiSelect": true});
        let strict = json!({"multiSelect": true, "minSelections": 2, "required": true});
        for (version, fields) in [("0.1.17", &any), ("0.1.0", &any), ("0.1.17", &strict)] {
            let questions = json!([question("which", fields.clone())]);
            let (core, _server) =
                asking(version, &[("user_input", json!({"questions": questions}))]);
            let drawn = || asked_questions(&core).questions[0].custom.clone();
            // The field of `Thread.kt`: its own text, until its card is drawn
            // again with another text than the last time.
            let mut card = drawn();
            let mut field = String::new();
            for text in ["n", "ne", "neither"] {
                field = text.to_owned();
                let typed = |question: &Question, draft: &mut DraftAnswer| {
                    requests::type_answer(question, draft, text.to_owned());
                };
                if change_answer(&mut core.hub.lock(), "t", "q0", "which", typed) {
                    card = drawn();
                }
            }
            pick(&core, "which", "A");
            if drawn() != card {
                field = drawn();
            }
            assert_eq!(field, "", "{version} {fields}");
        }
    }

    #[test]
    fn a_question_shows_what_it_cannot_do() {
        // Options with what they would give, and an agent that is gone.
        let options = json!([{"label": "Grid", "preview": "+--+\n|  |"}, {"label": "List"}]);
        let fields = json!({"questions": [question("layout", json!({"options": options}))],
            "capability": {"type": "not_resumable", "reason": "exited"}});
        let (core, server) = asking("0.1.17", &[("user_input", fields)]);
        pick(&core, "layout", "List");
        assert_eq!(submitted(&core, &server), None, "nobody takes the answer");
        let card = asked_questions(&core);
        assert!(!card.ready);
        assert!(card.gone.unwrap().contains("Provider process is gone"));
        let options = &card.questions[0].options;
        assert_eq!(options[0].preview.as_deref(), Some("+--+\n|  |"));
        assert_eq!(options[1].preview, None);
        // Questions in a shape this client does not know are never sent
        // without an answer to them.
        for questions in [
            json!("later"),
            json!([]),
            json!(null),
            json!([{"text": "?"}]),
        ] {
            for (mode, way) in [("message", "dismiss it"), ("later", "stop the agent")] {
                let fields = json!({"questions": questions, "responseMode": mode});
                let (core, server) = asking("0.1.17", &[("user_input", fields)]);
                let card = asked_questions(&core);
                assert!(card.unreadable.unwrap().contains(way), "{questions}");
                assert!(!card.ready);
                assert_eq!(submitted(&core, &server), None);
            }
        }
    }

    #[test]
    fn an_answer_whose_connection_drops_goes_again_by_itself() {
        let questions = json!([question("which", json!({}))]);
        let ask = [("user_input", json!({"questions": questions}))];
        let (core, server) = asking("0.1.17", &ask);
        pick(&core, "which", "B");
        let key = core.submit_answers("t".into(), "q0".into()).unwrap();
        let sent = server.commands();
        assert_eq!(sent[0]["answers"], json!({"which": "B"}));
        server.hangs_up(&core);
        assert!(core.reply_state(key.clone()).waiting);
        assert!(asked_questions(&core).questions[0].options[1].checked);
        // The list says that the request still waits.
        let server = online_with(&core, json!({"settings": {}}));
        let request = json!({"id": "q0", "kind": "user_input", "createdAt": AT});
        server.lists(
            &core,
            json!([{"id": "t", "projectId": "p", "title": "T", "createdAt": AT,
                "updatedAt": AT, "status": "running", "pendingRuntimeRequest": request}]),
        );
        assert_eq!(server.commands(), sent);
        // Refused, it can be sent again, with what was picked.
        use pluto_core::protocol::{Event, Route};
        let route = Route::Command(sent[0]["commandId"].as_str().unwrap().into());
        server.says(&core, Event::Failed(route, "Busy".into()));
        let state = core.reply_state(key);
        assert!(!state.waiting && state.error.is_some());
        assert_eq!(submitted(&core, &server), Some(json!({"which": "B"})));
    }

    /// A phone whose server lists a thread at rest for each of `rows`, changed so.
    fn listing(rows: &[(&str, serde_json::Value)]) -> Arc<Core> {
        let threads: Vec<_> = rows
            .iter()
            .map(|(id, changes)| {
                // T3 v0.1.17 says of every thread whether its last run was begun by such work.
                let mut row = json!({"id": id, "projectId": "p", "title": id, "createdAt": AT,
                    "updatedAt": AT, "status": "completed", "latestRunId": "r1",
                    "latestRunCompletedAt": AT, "latestRunBackgroundWake": false,
                    "lineage": {"rootThreadId": id}});
                for (key, value) in changes.as_object().unwrap() {
                    row[key] = value.clone();
                }
                row
            })
            .collect();
        let core = Core::new(String::new(), true, Arc::new(Silent));
        core.update(|app, _| {
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
                "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
                "threads": threads}});
            app.session.state.shell(&shell).unwrap();
            app.session.chat = false;
        });
        core
    }

    fn below(parent: &str) -> serde_json::Value {
        json!({"rootThreadId": parent, "parentThreadId": parent,
            "relationshipToParent": "subagent"})
    }

    fn left_in_background(task: serde_json::Value) -> serde_json::Value {
        json!({"pendingBackgroundTasks": [task]})
    }

    fn sign_in() -> serde_json::Value {
        json!({"kind": "command", "taskId": "login", "awaited": true, "needsUserAction": true,
            "needsUserActionAt": AT, "description": "Open the sign-in link"})
    }

    #[test]
    fn a_row_says_what_its_thread_does_or_waits_for() {
        let at_work = |waits: bool| {
            json!({"status": "running", "activityRunStatus": "running",
                "latestRunCompletedAt": null, "blockedOnThreadWait": waits})
        };
        let core = listing(&[
            ("works", at_work(false)),
            ("waits for another thread", at_work(true)),
            (
                "waits for a build",
                left_in_background(json!({"kind": "command", "taskId": "b", "awaited": true})),
            ),
            (
                "leaves a server running",
                left_in_background(json!({"kind": "command", "taskId": "s"})),
            ),
            ("waits for the user", left_in_background(sign_in())),
            ("is done", json!({})),
        ]);
        let view = core.drawer(String::new());
        let of = |id: &str| {
            let place = |rows: &[ThreadRow]| rows.iter().find(|row| row.id == id).cloned();
            let asks = place(&view.attention);
            (asks.is_some(), asks.or(place(&view.active)).unwrap().status)
        };
        for (id, asks, status) in [
            ("works", false, Some("working")),
            ("waits for another thread", false, Some("waiting")),
            ("waits for a build", false, Some("waiting")),
            ("leaves a server running", false, None),
            ("waits for the user", true, Some("input")),
            ("is done", false, None),
        ] {
            assert_eq!(of(id), (asks, status.map(str::to_owned)), "{id}");
        }
    }

    #[test]
    fn a_thread_that_left_nothing_to_read_is_not_marked() {
        let unread = |changes: serde_json::Value| {
            let mut row = json!({"latestRunCompletedAt": "2026-01-01T00:05:00.000Z",
                "lastVisitedAt": AT});
            for (key, value) in changes.as_object().unwrap() {
                row[key] = value.clone();
            }
            listing(&[("t", row)]).drawer(String::new()).active[0].unread
        };
        assert!(unread(json!({})), "a run that ended since");
        assert!(unread(json!({"status": "failed"})), "one that failed");
        for (nothing, why) in [
            (json!({"status": "interrupted"}), "stopped"),
            (json!({"status": "cancelled"}), "cancelled"),
            (json!({"latestRunQuiet": true}), "a check that said nothing"),
            (
                json!({"lastVisitedAt": "2026-01-01T00:06:00.000Z"}),
                "read since",
            ),
            (json!({"lastVisitedAt": null}), "never opened"),
        ] {
            assert!(!unread(nothing), "{why}");
        }
    }

    /// It has no card, so the thread says what to do; so does each thread above a subagent's.
    #[test]
    fn a_wait_on_the_user_is_said_in_its_thread_and_above_it() {
        let mut child = left_in_background(sign_in());
        child["lineage"] = below("main");
        let core = listing(&[("main", json!({})), ("child", child)]);
        let above = core.thread("main".into());
        let card = above.subagent.map(|card| (card.id, card.question));
        assert_eq!(card, Some(("child".to_owned(), true)));
        assert_eq!(above.waits, [""; 0], "it waits for nothing of its own");
        assert_eq!(core.thread("child".into()).waits, ["Open the sign-in link"]);
    }

    /// Row 1.9: the server lists 200 files of a run at most, and counts the others.
    #[test]
    fn a_card_counts_the_files_the_server_did_not_list() {
        let prompt = user_message("r1", 1, "turn_start");
        let answer = json!({"id": "i-a", "threadId": "t", "runId": "r1", "ordinal": 2,
            "status": "completed", "updatedAt": AT, "type": "assistant_message",
            "messageId": "a", "text": "Done"});
        let files: Vec<_> = (0..200)
            .map(|n| json!({"path": format!("f{n}.rs"), "additions": 1, "deletions": 1}))
            .collect();
        let card = |total: Option<serde_json::Value>| {
            let mut checkpoint = json!({"id": "c", "scopeId": "root", "runId": "r1",
                "status": "ready", "ordinalWithinScope": 1, "appRunOrdinal": 1, "files": files});
            if let Some(total) = total {
                checkpoint["filesTotal"] = total;
            }
            let core = open_thread(json!({
                "runs": [a_run("r1", 1, "completed")],
                "messages": [{"id": "a", "threadId": "t", "runId": "r1", "role": "assistant",
                    "text": "Done"}],
                "turnItems": [prompt, answer],
                "visibleTurnItems": [shown_row(&prompt), shown_row(&answer)],
                "checkpointScopes": [{"id": "root", "cwd": "/task"}],
                "checkpoints": [checkpoint]}));
            let mut items = core.thread("t".into()).items.into_iter();
            let card = items.find_map(|item| match item {
                Item::Answer { changes, .. } => changes,
                _ => None,
            });
            let card = card.expect("the answer has its card");
            assert_eq!(card.files.len(), 200);
            (card.count, card.unlisted, card.additions, card.deletions)
        };
        let cut = json!({"count": 900, "additions": 5000, "deletions": 40});
        assert_eq!(card(Some(cut)), (900, 700, 5000, 40));
        assert_eq!(card(None), (200, 0, 200, 200));
    }
}
