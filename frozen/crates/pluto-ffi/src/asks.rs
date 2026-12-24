//! What an agent asks beside its approvals and questions: a secret to type
//! (`secret_request`), or to link a machine, move the thread or send a report
//! (`pluto_core::agent_requests`). The open thread's cards, and what was typed
//! or chosen in them.
//!
//! A secret's values stay in memory, zeroed when dropped: they reach neither
//! the thread's view, nor the phone's settings, a toast or a log, and go once
//! the request ends, here or in another client. The copies this crate cannot
//! zero are the field's own text and the answer on its way to the server.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pluto_core::agent_requests::{self, Reply};
use pluto_core::model::{Detail, Thread, TurnItem};
use pluto_core::requests::ANSWER_LOST;
use pluto_core::secret_requests::{self, Values};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::session::Session;
use crate::{App, Core};

/// The answers' request keys, before the item's id.
const SECRET: &str = "secret-answer:";
const REQUEST: &str = "agent-request:";

const UNREADABLE: &str = "Pluto cannot read what this request asks for. Answer it in T3 Code.";

/// One value to type.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SecretField {
    pub key: String,
    /// None when the request asks for one value without naming it.
    pub label: Option<String>,
    pub placeholder: String,
    pub masked: bool,
}

/// The page a request sends to, for creating a key.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SecretPage {
    pub href: String,
    pub host: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SecretCard {
    pub id: String,
    pub label: String,
    pub reason: Option<String>,
    pub page: Option<SecretPage>,
    pub fields: Vec<SecretField>,
    /// Said in place of the fields when they cannot be read: the request can
    /// then only be declined.
    pub unreadable: Option<String>,
    /// Who can read the value.
    pub privacy: String,
    /// What is typed can be saved.
    pub ready: bool,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RequestRow {
    pub label: String,
    pub text: String,
}

/// An entry of a conversation's outline, and the message text it carries.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct OutlineEntry {
    pub line: String,
    pub text: Option<String>,
}

/// A request to link a machine, move the thread or send a report.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RequestCard {
    pub id: String,
    pub asks: String,
    pub title: String,
    pub text: String,
    pub rows: Vec<RequestRow>,
    /// A report that may take the conversation along: what that sends.
    pub conversation: Option<String>,
    pub with_conversation: bool,
    /// What the conversation's part of the report holds, in one line; its
    /// entries come from `request_outline`.
    pub outline: Option<String>,
    /// Why it cannot be accepted here, when it cannot.
    pub limit: Option<String>,
    pub can_send: bool,
    pub decline: String,
    pub busy: bool,
    pub error: Option<String>,
}

/// What was typed for a request, and the thread that asks for it.
struct Typed {
    thread_id: String,
    values: Values,
}

/// What was typed and chosen in the cards, by item id.
#[derive(Default)]
pub struct Asks {
    typed: HashMap<String, Typed>,
    /// Reports that take the conversation's text along.
    with_conversation: HashSet<String>,
}

impl Asks {
    /// The server's receipt of the answer under `key`, as it may be kept:
    /// what was typed is forgotten once saved, and no failure repeats it.
    pub fn answered(&mut self, key: &str, result: Result<Value, String>) -> Result<Value, String> {
        if let Some(id) = key.strip_prefix(SECRET) {
            if result.is_ok() {
                self.typed.remove(id);
            }
            let values = self.typed.get(id).map(|typed| &typed.values);
            return result.map_err(|error| secret_requests::failure(&error, values));
        }
        if let Some(id) = key.strip_prefix(REQUEST)
            && result.is_ok()
        {
            self.with_conversation.remove(id);
        }
        result
    }

    /// Drops what was typed for the requests that ended, here or in another
    /// client, or whose thread is gone.
    pub fn forget_ended(&mut self, open: Option<&Detail>, threads: &[Arc<Thread>]) {
        self.typed
            .retain(|id, typed| secret_requests::may_wait(open, threads, &typed.thread_id, id));
    }
}

/// Why the request `key` failed when the connection dropped before its
/// answer.
pub fn dropped(key: &str) -> &'static str {
    if key.starts_with(SECRET) || key.starts_with(REQUEST) {
        ANSWER_LOST
    } else {
        "The connection dropped before the server answered."
    }
}

fn failure(session: &Session, key: &str) -> Option<String> {
    let reply = session.replies.get(key)?;
    reply.as_ref().err().cloned()
}

/// The secret `request` that still waits in `thread`, open.
fn pending_secret(session: &Session, thread: &str, request: &str) -> Option<Arc<TurnItem>> {
    let detail = session.state.detail.as_ref().filter(|d| d.id() == thread)?;
    secrets(detail).find(|item| item.id == request).cloned()
}

/// The secrets waiting for an answer in this thread. One a fork inherited is
/// answered in the thread that asked.
fn secrets(detail: &Detail) -> impl Iterator<Item = &Arc<TurnItem>> {
    detail.turn_items.iter().filter(|item| {
        item.kind == "secret_request"
            && item.thread_id == detail.id()
            && secret_requests::is_pending(item)
    })
}

pub fn secret_cards(session: &Session, detail: &Detail) -> Vec<SecretCard> {
    secrets(detail)
        .map(|item| secret_card(session, item))
        .collect()
}

fn secret_card(session: &Session, item: &TurnItem) -> SecretCard {
    let inputs = secret_requests::inputs(item);
    let typed = session.asks.typed.get(&item.id);
    let key = format!("{SECRET}{}", item.id);
    let busy = session.waiting(&key);
    let named = !item.get("fields").is_null();
    let reason = item.str("reason").map(str::trim);
    SecretCard {
        id: item.id.clone(),
        label: item.str("label").unwrap_or("Secret").to_owned(),
        reason: reason.filter(|r| !r.is_empty()).map(str::to_owned),
        page: secret_requests::page(item).map(|page| SecretPage {
            href: page.href,
            host: page.host,
        }),
        unreadable: inputs.is_none().then(|| UNREADABLE.to_owned()),
        privacy: secret_requests::privacy_note(item).to_owned(),
        ready: !busy
            && inputs
                .as_ref()
                .zip(typed)
                .is_some_and(|(inputs, typed)| secret_requests::is_ready(inputs, &typed.values)),
        fields: inputs
            .into_iter()
            .flatten()
            .map(|input| SecretField {
                key: input.key,
                label: named.then_some(input.label),
                placeholder: input.placeholder,
                masked: input.masked,
            })
            .collect(),
        busy,
        error: failure(session, &key),
    }
}

/// A secret request's row in the timeline of `thread`: its icon and words.
/// One that waits here has its card.
pub fn secret_row(item: &TurnItem, thread: &str) -> (&'static str, String) {
    let label = item.str("label").unwrap_or("Secret");
    let (icon, outcome) = secret_requests::outcome(item);
    if secret_requests::is_pending(item) && item.thread_id == thread {
        (icon, label.to_owned())
    } else {
        (icon, format!("{label} · {outcome}"))
    }
}

pub fn request_cards(session: &Session, detail: &Detail) -> Vec<RequestCard> {
    let thread = session.thread(detail.id());
    let instance = thread
        .as_ref()
        .map_or("", |thread| &thread.model_selection.instance_id);
    let asks = format!(
        "{} asks",
        agent_requests::asker(session.providers(), instance)
    );
    agent_requests::pending(detail)
        .iter()
        .map(|item| request_card(session, item, asks.clone()))
        .collect()
}

fn request_card(session: &Session, item: &TurnItem, asks: String) -> RequestCard {
    let words = agent_requests::card(item);
    let with_conversation = session.asks.with_conversation.contains(&item.id);
    let key = format!("{REQUEST}{}", item.id);
    RequestCard {
        id: item.id.clone(),
        asks,
        title: words.title,
        text: words.text,
        rows: words
            .rows
            .into_iter()
            .map(|row| RequestRow {
                label: row.label,
                text: row.text,
            })
            .collect(),
        conversation: agent_requests::conversation(item).map(agent_requests::conversation_hint),
        with_conversation,
        outline: agent_requests::outline(item, with_conversation)
            .map(agent_requests::outline_summary),
        limit: words.limit.map(str::to_owned),
        can_send: agent_requests::can_send(item),
        decline: words.decline.to_owned(),
        busy: session.waiting(&key),
        error: failure(session, &key),
    }
}

/// The `request` for a machine, a move or a report that still waits in
/// `thread`, open.
fn pending_request(app: &App, thread: &str, request: &str) -> Option<Arc<TurnItem>> {
    let detail = app.session.state.detail.as_ref();
    let detail = detail.filter(|detail| detail.id() == thread)?;
    agent_requests::pending(detail)
        .into_iter()
        .find(|item| item.id == request)
}

#[uniffi::export]
impl Core {
    /// Keeps what is typed in a secret's field. The field has its own text:
    /// the card is built again only when Save starts or stops being possible.
    pub fn type_secret(&self, thread: String, request: String, field: String, text: String) {
        let text = Zeroizing::new(text);
        let changed = {
            let mut app = self.hub.lock();
            let session = &mut app.session;
            let Some(item) = pending_secret(session, &thread, &request) else {
                return;
            };
            let inputs = secret_requests::inputs(&item).unwrap_or_default();
            if !inputs.iter().any(|input| input.key == field) {
                return;
            }
            let typed = session.asks.typed.entry(request).or_insert_with(|| Typed {
                thread_id: thread,
                values: Values::new(),
            });
            let ready = secret_requests::is_ready(&inputs, &typed.values);
            typed.values.insert(field, text);
            ready != secret_requests::is_ready(&inputs, &typed.values)
        };
        if changed {
            self.update(|_, _| {});
        }
    }

    /// What a secret's field holds, for a card drawn again.
    pub fn typed_secret(&self, request: String, field: String) -> String {
        self.read(|app| {
            let typed = app.session.asks.typed.get(&request);
            let value = typed.and_then(|typed| typed.values.get(&field));
            value.map_or_else(String::new, |value| value.to_string())
        })
    }

    /// Saves what was typed for a secret, or declines it.
    pub fn answer_secret(&self, thread: String, request: String, save: bool) {
        self.update(|app, _| {
            let session = &mut app.session;
            let key = format!("{SECRET}{request}");
            let Some(item) = pending_secret(session, &thread, &request) else {
                return;
            };
            if session.waiting(&key) {
                return;
            }
            let answer = if save {
                let typed = session.asks.typed.get(&request);
                typed.and_then(|typed| secret_requests::answer(&item, &typed.values))
            } else {
                Some(json!({"type": "decline"}))
            };
            if let Some(answer) = answer {
                session.request(
                    key,
                    "secrets.answerRequest",
                    json!({"threadId": thread, "turnItemId": request, "answer": answer}),
                );
            }
        });
    }

    /// Whether a report takes the conversation's text along.
    pub fn include_conversation(&self, request: String, on: bool) {
        self.update(|app, _| {
            let chosen = &mut app.session.asks.with_conversation;
            if on {
                chosen.insert(request);
            } else {
                chosen.remove(&request);
            }
        });
    }

    /// What a report says of the conversation, entry by entry, as it would
    /// go now.
    pub fn request_outline(&self, thread: String, request: String) -> Vec<OutlineEntry> {
        self.read(|app| {
            let Some(item) = pending_request(app, &thread, &request) else {
                return Vec::new();
            };
            let with_conversation = app.session.asks.with_conversation.contains(&request);
            agent_requests::outline(&item, with_conversation)
                .map(agent_requests::outline_lines)
                .unwrap_or_default()
                .into_iter()
                .map(|entry| OutlineEntry {
                    line: entry.line,
                    text: entry.text,
                })
                .collect()
        })
    }

    /// Sends a report (`send`), or declines what is asked.
    pub fn answer_request(&self, thread: String, request: String, send: bool) {
        self.update(|app, _| {
            let key = format!("{REQUEST}{request}");
            let Some(item) = pending_request(app, &thread, &request) else {
                return;
            };
            let session = &mut app.session;
            if session.waiting(&key) || send && !agent_requests::can_send(&item) {
                return;
            }
            let reply = if send {
                Reply::Send {
                    include_conversation: session.asks.with_conversation.contains(&request),
                }
            } else {
                Reply::Decline
            };
            let (method, payload) = agent_requests::answer(&item, reply);
            session.request(key, method, payload);
        });
    }
}

#[cfg(test)]
mod tests {
    use pluto_core::protocol::{Event, Route};

    use super::*;
    use crate::session::fake_server::{Server, core, online_with, silent};
    use crate::views::Item;

    const AT: &str = "2026-01-01T00:00:00.000Z";

    fn online(core: &Core) -> Server {
        let providers = json!([{"instanceId": "claude", "driver": "claudeAgent",
            "displayName": "Claude"}]);
        online_with(core, json!({"settings": {}, "providers": providers}))
    }

    /// The list of threads: `t`, waiting on `request` or on nothing, and `o`.
    fn list(server: &Server, core: &Core, request: Option<&str>) {
        let thread = |id: &str, request: Option<&str>| {
            json!({"id": id, "projectId": "p", "title": id, "createdAt": AT, "updatedAt": AT,
                "status": "running", "lineage": {}, "latestRunId": "r", "activeRunId": "r",
                "modelSelection": {"instanceId": "claude", "model": "opus"},
                "pendingRuntimeRequest": request.map(|id| json!({"id": id, "kind": "user_input",
                    "createdAt": AT}))})
        };
        server.lists(core, json!([thread("t", request), thread("o", None)]));
    }

    fn item(id: &str, kind: &str, fields: Value) -> Value {
        let mut item = json!({"id": id, "threadId": "t", "runId": "r", "ordinal": 1,
            "type": kind, "status": "waiting", "updatedAt": AT});
        for (key, value) in fields.as_object().unwrap() {
            item[key] = value.clone();
        }
        item
    }

    fn secret(id: &str, fields: Value) -> Value {
        let mut item = item(id, "secret_request", fields);
        for (key, value) in [("label", "OpenAI key"), ("secretStatus", "pending")] {
            if item[key].is_null() {
                item[key] = json!(value);
            }
        }
        item
    }

    /// Opens `thread` on `items`.
    fn open(server: &Server, core: &Core, thread: &str, items: &[Value]) {
        core.select(Some(thread.into()));
        let rows: Vec<Value> = items
            .iter()
            .map(|item| {
                json!({"position": 0, "visibility": "local", "sourceThreadId": item["threadId"],
                    "sourceItemId": item["id"], "item": item})
            })
            .collect();
        let run = json!({"id": "r", "threadId": thread, "ordinal": 1, "status": "running",
            "userMessageId": "m", "requestedAt": AT});
        let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
            "thread": {"id": thread, "projectId": "p", "title": thread}, "updatedAt": AT,
            "runs": [run], "messages": [], "turnItems": items, "visibleTurnItems": rows}});
        server.says(core, Event::Data(Route::Thread(thread.into()), snapshot));
    }

    /// The server says `item` changed.
    fn update(server: &Server, core: &Core, sequence: u64, item: &Value) {
        let event = json!({"kind": "event", "sequence": sequence, "event": {
            "id": format!("e{sequence}"), "threadId": "t", "type": "turn-item.updated",
            "occurredAt": AT, "payload": item}});
        server.says(core, Event::Data(Route::Thread("t".into()), event));
    }

    fn cards(core: &Core) -> Vec<SecretCard> {
        core.thread("t".into()).secrets
    }

    fn card(core: &Core) -> SecretCard {
        let mut cards = cards(core);
        assert_eq!(cards.len(), 1, "{cards:?}");
        cards.remove(0)
    }

    fn asked(core: &Core) -> Vec<RequestCard> {
        core.thread("t".into()).requests
    }

    fn type_in(core: &Core, field: &str, text: &str) {
        core.type_secret("t".into(), "s".into(), field.into(), text.into());
    }

    fn typed(core: &Core, field: &str) -> String {
        core.typed_secret("s".into(), field.into())
    }

    #[test]
    fn a_secret_is_typed_sent_once_and_forgotten() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        let request = secret(
            "s",
            json!({"reason": "To read the logs", "url": "https://keys.example:8443/new?a=1"}),
        );
        open(&server, &core, "t", std::slice::from_ref(&request));
        let shown = card(&core);
        assert_eq!(shown.label, "OpenAI key");
        assert_eq!(shown.reason.as_deref(), Some("To read the logs"));
        let page = shown.page.clone().unwrap();
        assert_eq!(page.host, "keys.example:8443");
        assert_eq!(page.href, "https://keys.example:8443/new?a=1");
        assert_eq!(shown.fields.len(), 1);
        let field = &shown.fields[0];
        assert_eq!((field.label.as_deref(), field.masked), (None, true));
        assert_eq!(field.placeholder, "Paste the secret");
        assert!(shown.privacy.contains("never shown to the agent"));
        assert!(!shown.ready && !shown.busy);

        // Nothing typed, nothing sent.
        core.answer_secret("t".into(), "s".into(), true);
        type_in(&core, "", " \n");
        assert!(!card(&core).ready);
        core.answer_secret("t".into(), "s".into(), true);
        assert_eq!(server.requests(), []);

        type_in(&core, "", " sk-1 ");
        assert!(card(&core).ready);
        assert_eq!(typed(&core, ""), " sk-1 ");
        core.answer_secret("t".into(), "s".into(), true);
        // A second tap, before the answer's receipt.
        core.answer_secret("t".into(), "s".into(), true);
        core.answer_secret("t".into(), "s".into(), false);
        let answer = json!({"threadId": "t", "turnItemId": "s",
            "answer": {"type": "save", "secret": "sk-1"}});
        let key = "secret-answer:s";
        assert_eq!(
            server.requests(),
            [(key.to_owned(), "secrets.answerRequest", answer)]
        );
        let shown = card(&core);
        assert!(shown.busy && !shown.ready);
        // The view the screen keeps never holds the value.
        assert!(!format!("{:?}", core.thread("t".into())).contains("sk-1"));

        server.replies(&core, key, Ok(json!({})));
        assert_eq!(typed(&core, ""), "");
        assert!(!card(&core).ready);
        let mut saved = request;
        saved["secretStatus"] = json!("saved");
        update(&server, &core, 2, &saved);
        assert_eq!(cards(&core), []);
    }

    #[test]
    fn several_values_go_under_their_names() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        let fields = json!([
            {"name": "EMAIL", "label": "Email", "secret": false, "placeholder": "you@example.com"},
            {"name": "PASSWORD", "label": "Password"},
            {"name": "OTP", "label": "Code", "optional": true},
        ]);
        let request = secret("s", json!({"fields": fields, "delivery": "file"}));
        open(&server, &core, "t", &[request]);
        let shown = card(&core);
        let fields: Vec<_> = shown
            .fields
            .iter()
            .map(|f| (f.key.as_str(), f.label.as_deref().unwrap(), f.masked))
            .collect();
        assert_eq!(
            fields,
            [
                ("EMAIL", "Email", false),
                ("PASSWORD", "Password", true),
                ("OTP", "Code (optional)", true)
            ]
        );
        assert!(shown.privacy.contains("private files"));
        type_in(&core, "EMAIL", "a@b.c");
        assert!(!card(&core).ready);
        type_in(&core, "PASSWORD", "p");
        assert!(card(&core).ready);
        // A name the request does not ask for is not kept.
        type_in(&core, "OTHER", "x");
        assert_eq!(typed(&core, "OTHER"), "");
        core.answer_secret("t".into(), "s".into(), true);
        let sent = server.requests();
        assert_eq!(
            sent[0].2["answer"],
            json!({"type": "save", "values": {"EMAIL": "a@b.c", "PASSWORD": "p"}})
        );
    }

    #[test]
    fn a_request_that_cannot_be_read_is_shown_and_declined() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        let request = secret(
            "s",
            json!({"label": 3, "url": "javascript:alert(1)", "fields": [{"label": "No name"}],
                "delivery": "somewhere"}),
        );
        open(&server, &core, "t", &[request]);
        let shown = card(&core);
        assert_eq!(shown.label, "Secret");
        assert_eq!((shown.page, shown.fields), (None, vec![]));
        assert!(shown.unreadable.unwrap().contains("cannot read"));
        assert!(shown.privacy.contains("the agent may read it"));
        type_in(&core, "", "sk-1");
        core.answer_secret("t".into(), "s".into(), true);
        assert_eq!(server.requests(), []);
        core.answer_secret("t".into(), "s".into(), false);
        assert_eq!(server.requests()[0].2["answer"], json!({"type": "decline"}));
    }

    #[test]
    fn a_refused_secret_stays_to_be_sent_again_and_its_failure_never_repeats_it() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        open(&server, &core, "t", &[secret("s", json!({}))]);
        type_in(&core, "", "sk-1");
        core.answer_secret("t".into(), "s".into(), true);
        server.replies(&core, "secret-answer:s", Err("sk-1 is not a key"));
        let shown = card(&core);
        assert!(shown.ready && !shown.busy);
        assert_eq!(
            shown.error.as_deref(),
            Some("Could not answer the request. Try again.")
        );
        assert_eq!(core.shell().toast, None);
        let kept = format!("{:?}", core.hub.lock().session.replies);
        assert!(!kept.contains("sk-1"), "{kept}");
        // The failure goes with the next answer.
        core.answer_secret("t".into(), "s".into(), true);
        assert_eq!(card(&core).error, None);
        assert_eq!(server.requests().len(), 2);
    }

    #[test]
    fn a_drop_while_sending_keeps_the_answer_to_send_again() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        let report = item(
            "f",
            "feedback_request",
            json!({"feedbackStatus": "pending"}),
        );
        let items = [secret("s", json!({})), report];
        open(&server, &core, "t", &items);
        type_in(&core, "", "sk-1");
        core.answer_secret("t".into(), "s".into(), true);
        core.answer_request("t".into(), "f".into(), false);
        server.hangs_up(&core);
        let shown = card(&core);
        assert_eq!(shown.error.as_deref(), Some(ANSWER_LOST));
        assert!(shown.ready && !shown.busy);
        assert_eq!(asked(&core)[0].error.as_deref(), Some(ANSWER_LOST));
        // Offline, an answer says so and the value stays.
        core.answer_secret("t".into(), "s".into(), true);
        assert_eq!(
            card(&core).error.as_deref(),
            Some(crate::session::NOT_CONNECTED)
        );
        // The answer had not arrived: the request is still there.
        let server = online(&core);
        list(&server, &core, Some("s"));
        open(&server, &core, "t", &items);
        assert_eq!(typed(&core, ""), "sk-1");
        core.answer_secret("t".into(), "s".into(), true);
        let sent = server.requests();
        assert_eq!(sent.last().unwrap().2["answer"]["secret"], "sk-1");
        // This one did, though its receipt did not come back.
        server.hangs_up(&core);
        let server = online(&core);
        list(&server, &core, None);
        open(
            &server,
            &core,
            "t",
            &[secret("s", json!({"secretStatus": "saved"}))],
        );
        assert_eq!(typed(&core, ""), "");
    }

    #[test]
    fn a_connection_replaced_while_sending_frees_the_cards() {
        // The app opened again while its service kept the process.
        let (_server, address) = silent();
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        let report = item(
            "f",
            "feedback_request",
            json!({"feedbackStatus": "pending"}),
        );
        open(&server, &core, "t", &[secret("s", json!({})), report]);
        type_in(&core, "", "sk-1");
        core.answer_secret("t".into(), "s".into(), true);
        core.answer_request("t".into(), "f".into(), false);
        assert!(card(&core).busy && asked(&core)[0].busy);
        core.connect(address, "token".into(), true);
        let shown = card(&core);
        assert!(shown.ready && !shown.busy);
        assert_eq!(shown.error.as_deref(), Some(ANSWER_LOST));
        let report = &asked(&core)[0];
        assert!(!report.busy);
        assert_eq!(report.error.as_deref(), Some(ANSWER_LOST));
        assert_eq!(typed(&core, ""), "sk-1");
    }

    #[test]
    fn what_was_typed_goes_with_its_request() {
        let core = core();
        let server = online(&core);
        let start = |server: &Server| {
            list(server, &core, Some("s"));
            open(server, &core, "t", &[secret("s", json!({}))]);
            type_in(&core, "", "sk-1");
            assert_eq!(typed(&core, ""), "sk-1");
        };
        // Ended on the computer while the thread is open.
        start(&server);
        update(
            &server,
            &core,
            2,
            &secret("s", json!({"secretStatus": "declined"})),
        );
        assert_eq!(typed(&core, ""), "");
        // While another thread is: the list tells.
        start(&server);
        open(&server, &core, "o", &[]);
        list(&server, &core, Some("s"));
        assert_eq!(typed(&core, ""), "sk-1");
        list(&server, &core, None);
        assert_eq!(typed(&core, ""), "");
        // With the thread itself.
        start(&server);
        core.select(None);
        server.lists(&core, json!([]));
        assert_eq!(typed(&core, ""), "");
        // Leaving the server.
        start(&server);
        core.disconnect();
        assert_eq!(typed(&core, ""), "");
    }

    #[test]
    fn a_secrets_row_says_what_became_of_it() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        let mut inherited = secret("i", json!({"reason": "Why"}));
        inherited["threadId"] = json!("elsewhere");
        let saved = secret("d", json!({"secretStatus": "saved", "reason": "Why"}));
        let pending = secret("s", json!({"reason": "Why"}));
        let odd = secret("x", json!({"secretStatus": "vanished"}));
        open(&server, &core, "t", &[inherited, saved, pending, odd]);
        // One a fork inherited is answered in the thread that asked.
        assert_eq!(card(&core).id, "s");
        let mut rows: Vec<(String, String, Option<String>)> = core
            .thread("t".into())
            .items
            .into_iter()
            .filter_map(|item| match item {
                Item::Works { entries, .. } => Some(entries),
                _ => None,
            })
            .flatten()
            .map(|entry| (entry.label, entry.icon, entry.code))
            .collect();
        rows.sort();
        let row = |label: &str, icon: &str| (label.to_owned(), icon.to_owned(), None);
        assert_eq!(
            rows,
            [
                row("OpenAI key", "lock"),
                row("OpenAI key · Request ended", "minus"),
                row("OpenAI key · Saved securely and kept private", "check"),
                row(
                    "OpenAI key · Waiting for an answer in the original thread",
                    "lock"
                ),
            ]
        );
    }

    #[test]
    fn a_machine_and_a_move_are_shown_and_declined() {
        let core = core();
        let server = online(&core);
        list(&server, &core, None);
        let link = item(
            "l",
            "link_request",
            json!({"linkStatus": "pending", "url": "https://box.example:3773/pair",
                "requestedAccess": "full", "reason": "To test there"}),
        );
        let handoff = item("h", "handoff_request", json!({"handoffStatus": "pending"}));
        let answered = item("a", "link_request", json!({"linkStatus": "declined"}));
        let mut inherited = link.clone();
        inherited["threadId"] = json!("elsewhere");
        inherited["id"] = json!("i");
        open(&server, &core, "t", &[link, handoff, answered, inherited]);
        let shown = asked(&core);
        let ids: Vec<&str> = shown.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(ids, ["l", "h"]);
        assert_eq!(shown[0].asks, "Claude asks");
        assert!(shown[0].title.contains("https://box.example:3773"));
        assert_eq!(shown[0].text, "To test there");
        assert_eq!(shown[0].rows[0].label, "Address");
        for card in &shown {
            // Shown with the reason it cannot be accepted here.
            assert!(!card.can_send && card.limit.is_some(), "{card:?}");
            assert_eq!(
                (card.conversation.as_ref(), card.outline.as_ref()),
                (None, None)
            );
        }
        assert_eq!(shown[1].decline, "Not now");
        // Never accepted, whatever the screen says.
        core.answer_request("t".into(), "l".into(), true);
        core.answer_request("t".into(), "h".into(), true);
        assert_eq!(server.requests(), []);
        core.answer_request("t".into(), "l".into(), false);
        core.answer_request("t".into(), "h".into(), false);
        core.answer_request("t".into(), "a".into(), false);
        assert_eq!(
            server.requests(),
            [
                (
                    "agent-request:l".to_owned(),
                    "peerLinks.answerRequest",
                    json!({"threadId": "t", "turnItemId": "l", "answer": {"type": "decline"}})
                ),
                (
                    "agent-request:h".to_owned(),
                    "threadHandoff.cancel",
                    json!({"threadId": "t", "turnItemId": "h"})
                ),
            ]
        );
        assert!(asked(&core).iter().all(|card| card.busy));
        server.replies(&core, "agent-request:l", Err("No such request"));
        assert_eq!(asked(&core)[0].error.as_deref(), Some("No such request"));
    }

    #[test]
    fn a_report_is_sent_with_the_conversation_or_without() {
        let core = core();
        let server = online(&core);
        list(&server, &core, None);
        let entry = json!({"turn": 1, "type": "user", "length": 5});
        let mut with_text = entry.clone();
        with_text["text"] = json!("Hello");
        let report = item(
            "f",
            "feedback_request",
            json!({"feedbackStatus": "pending",
                "preview": {"kind": "bug", "subject": "Search",
                    "trace": {"turns": 1, "entries": [entry]}},
                "conversationTrace": {"turns": 1, "entries": [with_text]}}),
        );
        open(&server, &core, "t", std::slice::from_ref(&report));
        let shown = asked(&core).remove(0);
        assert_eq!(shown.title, "Send this report to the T3 team?");
        assert!(shown.can_send && shown.limit.is_none());
        assert_eq!(shown.decline, "Don't send");
        let rows: Vec<_> = shown.rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(rows, ["Bug", "Search"]);
        assert!(shown.conversation.unwrap().contains("the last turn"));
        // What is shown is what would go: with the text once it is included.
        assert!(!shown.with_conversation);
        assert!(shown.outline.unwrap().contains("no message text"));
        let outline = || core.request_outline("t".into(), "f".into());
        assert_eq!(outline()[0].text, None);
        core.include_conversation("f".into(), true);
        let shown = asked(&core).remove(0);
        assert!(shown.with_conversation);
        assert!(
            shown
                .outline
                .unwrap()
                .contains("message text of the last turn")
        );
        assert_eq!(outline()[0].line, "Turn 1 · You · 5 characters");
        assert_eq!(outline()[0].text.as_deref(), Some("Hello"));
        core.answer_request("t".into(), "f".into(), true);
        core.answer_request("t".into(), "f".into(), true);
        let payload = json!({"threadId": "t", "turnItemId": "f", "answer": "send",
            "includeConversation": true});
        let key = "agent-request:f".to_owned();
        assert_eq!(
            server.requests(),
            [(key.clone(), "agentFeedback.answerRequest", payload)]
        );
        // What was chosen for a report that went is not kept.
        server.replies(&core, &key, Ok(json!({})));
        assert!(!asked(&core)[0].with_conversation);
        core.answer_request("t".into(), "f".into(), false);
        assert_eq!(server.requests()[0].2["answer"], "decline");
    }

    #[test]
    fn an_empty_or_foreign_thread_asks_nothing() {
        let core = core();
        let server = online(&core);
        list(&server, &core, Some("s"));
        // Not open yet: only its row is known.
        assert_eq!((cards(&core), asked(&core)), (vec![], vec![]));
        open(&server, &core, "t", &[]);
        assert_eq!((cards(&core), asked(&core)), (vec![], vec![]));
        for thread in ["t", "o", ""] {
            core.answer_secret(thread.into(), "s".into(), false);
            core.answer_request(thread.into(), "s".into(), false);
            core.type_secret(thread.into(), "s".into(), "".into(), "sk".into());
        }
        assert_eq!(server.requests(), []);
        assert_eq!(typed(&core, ""), "");
        assert_eq!(core.request_outline("t".into(), "s".into()), []);
    }
}
