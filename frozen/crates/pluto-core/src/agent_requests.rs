//! What an agent asks the user beside its questions and approvals: to link
//! another machine (`link_request`), to move the thread to one
//! (`handoff_request`) or to send a report to the T3 team
//! (`feedback_request`). The words each card shows and the call that answers
//! it, ported from upstream `client-runtime/linkRequest.ts`,
//! `handoffRequest.ts` and `feedbackRequest.ts`.
//!
//! Linking takes a pairing code and moving takes a choice of machine and
//! project. A client that asks for them accepts through `peer_links` and
//! `thread_handoff`; one that does not says why (`Card::limit`), and declines.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::forge::one_line;
use crate::model::{Detail, TurnItem};
use crate::peer_links::{access_label, origin};

/// The words of a card.
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Card {
    pub title: String,
    /// The agent's reason, or what accepting does.
    pub text: String,
    /// What is asked, field by field.
    pub rows: Vec<Row>,
    /// Why the card cannot accept, in a client that has no way to.
    pub limit: Option<&'static str>,
    /// The button that refuses.
    pub decline: &'static str,
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Row {
    pub label: String,
    pub text: String,
}

/// The user's answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Decline,
    /// Sends a report (`can_send`), with the conversation's text or not.
    Send {
        include_conversation: bool,
    },
}

/// An entry of the conversation's outline, and the message text it carries.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineLine {
    pub line: String,
    pub text: Option<String>,
}

/// Who asks, by the name the server gives the thread's agent.
pub fn asker(providers: &[Value], instance: &str) -> String {
    providers
        .iter()
        .find(|provider| provider["instanceId"] == instance)
        .and_then(|provider| provider["displayName"].as_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("The agent")
        .to_owned()
}

/// The requests waiting for an answer in this thread, oldest first. One a
/// fork inherited is answered in the thread that asked.
pub fn pending(detail: &Detail) -> Vec<Arc<TurnItem>> {
    detail
        .turn_items
        .iter()
        .filter(|item| waits_in(item, detail.id()))
        .cloned()
        .collect()
}

/// Whether `item` is a request that `thread` answers with a card.
pub fn waits_in(item: &TurnItem, thread: &str) -> bool {
    status(item) == Some("pending") && item.thread_id == thread
}

/// Where a request stands, as the server names it. `None` for anything else, and for one that does
/// not say.
fn status(item: &TurnItem) -> Option<&str> {
    let field = match item.kind.as_str() {
        "link_request" => "linkStatus",
        "handoff_request" => "handoffStatus",
        "feedback_request" => "feedbackStatus",
        _ => return None,
    };
    // The item's own status, which every item has.
    let waits = || (item.status == "waiting").then_some("pending");
    item.str(field).or_else(waits)
}

/// Said of a request whose end this client does not know.
pub(crate) const UNKNOWN_END: &str = "Unknown status";

/// The row of a request answered, ended, or asked in another thread: its icon, what was asked and
/// what became of it (`linkRequestDisplay`, `handoffRequestDisplay`, `feedbackRequestDisplay`).
/// A machine names itself, and a failure repeats what it said: their words are held to one line.
pub fn outcome(item: &TurnItem) -> (&'static str, String) {
    let status = status(item).unwrap_or_default();
    match item.kind.as_str() {
        "link_request" => link_outcome(item, status),
        "handoff_request" => handoff_outcome(item, status),
        _ => {
            let (icon, end) = match status {
                "pending" => ("lock", "Waiting in the original thread"),
                "sent" => ("check", "Sent"),
                "declined" => ("minus", "Not sent"),
                "cancelled" => ("minus", "Closed without sending"),
                _ => ("minus", UNKNOWN_END),
            };
            (icon, format!("Feedback for the T3 team · {end}"))
        }
    }
}

fn link_outcome(item: &TurnItem, status: &str) -> (&'static str, String) {
    let asked = filled(item, "url");
    let asked = asked.map(|url| one_line(&origin(url).unwrap_or_else(|| url.to_owned())));
    let end = match status {
        "linked" => {
            let linked = filled(item, "linkedLabel").map(one_line).or(asked);
            let target = linked.unwrap_or_else(|| "a machine".into());
            let access = filled(item, "linkedAccess").map(|key| one_line(access_label(key)));
            let access = access.map(|label| format!(" · {label}"));
            return (
                "check",
                format!("Linked {target}{}", access.unwrap_or_default()),
            );
        }
        "failed" => {
            let failure = filled(item, "failure").map(one_line);
            let why = failure.unwrap_or_else(|| "the other environment refused".into());
            return ("x", format!("Could not link: {why}"));
        }
        "pending" => "Waiting for an answer in the original thread",
        "declined" => "Declined",
        "cancelled" => "Request ended",
        _ => UNKNOWN_END,
    };
    let icon = if status == "pending" { "link" } else { "minus" };
    let target = asked.unwrap_or_else(|| "a machine".into());
    (icon, format!("Link {target} · {end}"))
}

fn handoff_outcome(item: &TurnItem, status: &str) -> (&'static str, String) {
    let (icon, end) = match status {
        "pending" => ("lock", "Waiting in the original thread".to_owned()),
        "accepted" => {
            let mut end = match filled(item, "acceptedLabel") {
                Some(machine) => format!("Accepted for {}", one_line(machine)),
                None => "Accepted".into(),
            };
            // The status stays the user's answer when the move failed after it.
            let failure = filled(item, "failure");
            if let Some(failure) = failure {
                end.push_str(&format!(" · Could not move: {}", one_line(failure)));
            }
            (if failure.is_some() { "x" } else { "check" }, end)
        }
        "declined" => ("minus", "Declined".into()),
        "cancelled" => ("minus", "Closed".into()),
        _ => ("minus", UNKNOWN_END.into()),
    };
    (icon, format!("Move this thread · {end}"))
}

pub fn card(item: &TurnItem) -> Card {
    match item.kind.as_str() {
        "link_request" => link_card(item),
        "handoff_request" => handoff_card(item),
        _ => feedback_card(item),
    }
}

fn link_card(item: &TurnItem) -> Card {
    let address = filled(item, "url");
    let mut rows = Vec::new();
    match address {
        // Whatever answers at the address chose its name: beside an address,
        // `label` and `environmentId` prove nothing and are not shown.
        Some(address) => push(&mut rows, "Address", Some(address)),
        None => {
            let machine = filled(item, "label")
                .or(filled(item, "environmentId"))
                .or(filled(item, "hint"));
            push(&mut rows, "Machine", machine);
        }
    }
    push(
        &mut rows,
        "Access",
        filled(item, "requestedAccess").map(access_label),
    );
    Card {
        title: match address {
            Some(address) => {
                let leads_to = origin(address).unwrap_or_else(|| address.to_owned());
                format!("Link {leads_to} to this environment")
            }
            None => "Link a machine to this environment".into(),
        },
        text: filled(item, "reason").unwrap_or_default().to_owned(),
        rows,
        limit: Some(
            "Linking takes a pairing code from the other machine. To accept, open this thread in \
             Pluto on a computer.",
        ),
        decline: "Decline",
    }
}

fn handoff_card(item: &TurnItem) -> Card {
    let mut rows = Vec::new();
    push(
        &mut rows,
        "Machine",
        filled(item, "label").or(filled(item, "environmentId")),
    );
    push(&mut rows, "Project", filled(item, "projectId"));
    push(
        &mut rows,
        "Continues with",
        filled(item, "continuationPrompt"),
    );
    Card {
        title: "Move this thread to another machine?".into(),
        text: "It moves with its conversation and its code, uncommitted changes included. This \
               copy becomes read-only."
            .into(),
        rows,
        limit: Some(
            "To choose the machine and move this thread there, open it in Pluto on a computer.",
        ),
        decline: "Not now",
    }
}

fn feedback_card(item: &TurnItem) -> Card {
    Card {
        title: "Send this report to the T3 team?".into(),
        text: "This is everything that leaves your machine. Nothing is sent unless you press Send."
            .into(),
        rows: feedback_rows(item.get("preview")),
        limit: (!can_send(item))
            .then_some("This version of Pluto cannot read the report, so it cannot send it."),
        decline: "Don't send",
    }
}

/// `feedbackPreviewFields`: the report's fields in reading order, the empty
/// ones left out. Fields this client does not know are listed as sent: the
/// card says it shows everything that leaves the machine.
fn feedback_rows(preview: &Value) -> Vec<Row> {
    let Some(fields) = preview.as_object() else {
        return Vec::new();
    };
    const KNOWN: [(&str, &str); 5] = [
        ("kind", "Kind"),
        ("subject", "About"),
        ("expected", "Expected"),
        ("actual", "Happened"),
        ("workaround", "Did instead"),
    ];
    let as_sent = |value: &Value| match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let known = KNOWN.iter().map(|(key, label)| {
        let text = as_sent(&preview[*key]);
        let text = if *key == "kind" {
            kind_label(&text).to_owned()
        } else {
            text
        };
        ((*label).to_owned(), text)
    });
    // One this client does not know leaves the machine even when empty.
    let others = fields
        .iter()
        .filter(|(key, _)| *key != "trace" && !KNOWN.iter().any(|(known, _)| known == key))
        .map(|(key, value)| match as_sent(value) {
            text if text.is_empty() => (key.clone(), value.to_string()),
            text => (key.clone(), text),
        });
    known
        .filter(|(_, text)| !text.is_empty())
        .chain(others)
        .map(|(label, text)| Row { label, text })
        .collect()
}

fn kind_label(kind: &str) -> &str {
    match kind {
        "bug" => "Bug",
        "confusing" => "Confusing",
        "missing_capability" => "Missing capability",
        "wrong_docs" => "Wrong docs",
        "other" => "Other",
        unknown => unknown,
    }
}

/// A text field that says something, trimmed.
pub fn filled<'a>(item: &'a TurnItem, key: &str) -> Option<&'a str> {
    item.str(key).map(str::trim).filter(|text| !text.is_empty())
}

fn push(rows: &mut Vec<Row>, label: &str, text: Option<&str>) {
    if let Some(text) = text {
        rows.push(Row {
            label: label.to_owned(),
            text: text.to_owned(),
        });
    }
}

/// Whether the card can say yes: only a report, and only one it can show.
pub fn can_send(item: &TurnItem) -> bool {
    item.kind == "feedback_request" && item.get("preview").is_object()
}

/// The conversation with its messages' text, which the user may add.
pub fn conversation(item: &TurnItem) -> Option<&Value> {
    Some(item.get("conversationTrace")).filter(|trace| trace.is_object())
}

/// The outline Send sends: with the messages' text once it is included.
pub fn outline(item: &TurnItem, include_conversation: bool) -> Option<&Value> {
    conversation(item)
        .filter(|_| include_conversation)
        .or_else(|| Some(&item.get("preview")["trace"]).filter(|trace| !trace.is_null()))
}

fn entries(trace: &Value) -> impl Iterator<Item = &Value> {
    trace["entries"].as_array().into_iter().flatten()
}

/// Turns the text goes back to, counted to the oldest turn that has some, so
/// that a newer turn without any is still inside.
fn text_turns(trace: &Value) -> i64 {
    entries(trace)
        .filter(|entry| entry["text"].is_string())
        .filter_map(|entry| entry["turn"].as_i64())
        .min()
        .map_or(0, |oldest| {
            trace["turns"]
                .as_i64()
                .unwrap_or(oldest)
                .saturating_sub(oldest)
                .saturating_add(1)
        })
}

/// `feedbackTraceSummary`: what the outline holds, in one line. With parts in
/// a shape this client does not know, which may hold text, it only says so.
pub fn outline_summary(trace: &Value) -> String {
    let read = trace["entries"].is_array()
        && unread_fields(trace).next().is_none()
        && entries(trace).all(|entry| outline_line(entry).is_some());
    let unknown = if read {
        ""
    } else {
        ", with parts this version of Pluto does not know"
    };
    let Some(turns) = trace["turns"].as_i64() else {
        return format!("Outline of the conversation{unknown}");
    };
    let plural = if turns == 1 { "" } else { "s" };
    if !read {
        return format!("Outline of {turns} recent turn{plural}{unknown}");
    }
    let text = match text_turns(trace) {
        0 => "no message text".into(),
        1 => "message text of the last turn".into(),
        turns => format!("message text of the last {turns} turns"),
    };
    let cut = if trace["truncated"] == true {
        ", shortened to fit"
    } else {
        ""
    };
    format!("Outline of {turns} recent turn{plural}, {text}{cut}")
}

/// `feedbackConversationHint`: what including the conversation adds.
pub fn conversation_hint(trace: &Value) -> String {
    let span = match text_turns(trace) {
        1 => "turn".into(),
        turns => format!("{turns} turns"),
    };
    format!("Adds the text of your messages and the agent's replies in the last {span}.")
}

/// `feedbackTraceLines`: one line per entry, with the text that goes with it.
/// What this client cannot read whole is shown as sent, the outline's own
/// fields first.
pub fn outline_lines(trace: &Value) -> Vec<OutlineLine> {
    let as_sent = |line: String| OutlineLine { line, text: None };
    let Some(list) = trace["entries"].as_array() else {
        return vec![as_sent(trace.to_string())];
    };
    unread_fields(trace)
        .map(|(key, value)| as_sent(format!("{key}: {value}")))
        .chain(
            list.iter()
                .map(|entry| outline_line(entry).unwrap_or_else(|| as_sent(entry.to_string()))),
        )
        .collect()
}

/// The outline's fields that the summary and the entries' lines leave out:
/// those this client does not know, or not in this shape.
fn unread_fields(trace: &Value) -> impl Iterator<Item = (&String, &Value)> {
    trace
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, value)| !match key.as_str() {
            "turns" | "textTurns" => value.is_i64() || value.is_null(),
            "truncated" => value.is_boolean() || value.is_null(),
            "entries" => true,
            _ => false,
        })
}

/// The entry's line, when the line and the text say all it holds.
fn outline_line(entry: &Value) -> Option<OutlineLine> {
    let tool = entry["type"] == "tool";
    let read = entry.as_object()?.iter().all(|(key, value)| {
        let shape = match key.as_str() {
            "turn" | "type" => true,
            "tool" | "outcome" if tool => value.is_string(),
            "durationMs" if tool => value.is_number(),
            "length" if !tool => value.is_u64(),
            "text" => value.is_string(),
            "tool" | "outcome" | "durationMs" | "length" => false,
            _ => return false,
        };
        shape || value.is_null()
    });
    if !read {
        return None;
    }
    let turn = entry["turn"].as_i64()?;
    let speaker = match entry["type"].as_str()? {
        "user" => Some("You"),
        "assistant" => Some("Agent"),
        "tool" => None,
        _ => return None,
    };
    let what = match speaker {
        Some(speaker) => {
            let count = entry["length"].as_u64().unwrap_or(0);
            let plural = if count == 1 { "" } else { "s" };
            format!("{speaker} · {count} character{plural}")
        }
        None => {
            let tool = entry["tool"].as_str().unwrap_or("tool").to_owned();
            let outcome = entry["outcome"].as_str().map(str::to_owned);
            let took = entry["durationMs"].as_f64().map(|ms| {
                let decimals = if ms < 10_000.0 { 1 } else { 0 };
                format!("{:.decimals$} s", ms / 1_000.0)
            });
            [Some(tool), outcome, took]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        }
    };
    Some(OutlineLine {
        line: format!("Turn {turn} · {what}"),
        text: entry["text"].as_str().map(str::to_owned),
    })
}

/// The call that sends `reply`: its method and its payload.
pub fn answer(item: &TurnItem, reply: Reply) -> (&'static str, Value) {
    let mut payload = json!({"threadId": item.thread_id, "turnItemId": item.id});
    let method = match item.kind.as_str() {
        "link_request" => {
            payload["answer"] = json!({"type": "decline"});
            "peerLinks.answerRequest"
        }
        "handoff_request" => "threadHandoff.cancel",
        _ => {
            match reply {
                Reply::Decline => payload["answer"] = json!("decline"),
                Reply::Send {
                    include_conversation,
                } => {
                    payload["answer"] = json!("send");
                    payload["includeConversation"] = json!(include_conversation);
                }
            }
            "agentFeedback.answerRequest"
        }
    };
    (method, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, fields: Value) -> TurnItem {
        let mut item = json!({"id": "i", "threadId": "t", "type": kind, "status": "waiting"});
        for (key, value) in fields.as_object().unwrap() {
            item[key] = value.clone();
        }
        serde_json::from_value(item).unwrap()
    }

    fn rows(card: &Card) -> Vec<(&str, &str)> {
        card.rows
            .iter()
            .map(|row| (row.label.as_str(), row.text.as_str()))
            .collect()
    }

    fn decoded(items: Value) -> Detail {
        let mut state = crate::model::State::default();
        state
            .thread(
                "t",
                &json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
                    "thread": {"id": "t"}, "turnItems": items}}),
            )
            .unwrap();
        (**state.detail.as_ref().unwrap()).clone()
    }

    /// The row of a request.
    fn row(kind: &str, fields: Value) -> (&'static str, String) {
        outcome(&item(kind, fields))
    }

    #[test]
    fn a_link_says_how_it_ended() {
        let ended = |fields: Value| row("link_request", fields);
        let url = "https://studio.example:3773/pair?code=1234";
        for (fields, icon, text) in [
            (
                json!({"linkStatus": "linked", "url": url, "linkedLabel": "Studio",
                    "linkedAccess": "approval-required"}),
                "check",
                "Linked Studio · Supervised",
            ),
            (
                json!({"linkStatus": "linked", "url": url}),
                "check",
                "Linked https://studio.example:3773",
            ),
            (
                json!({"linkStatus": "linked", "linkedAccess": "later"}),
                "check",
                "Linked a machine · later",
            ),
            (
                json!({"linkStatus": "failed", "failure": "wrong\ncode"}),
                "x",
                "Could not link: wrong code",
            ),
            (
                json!({"linkStatus": "failed"}),
                "x",
                "Could not link: the other environment refused",
            ),
            (
                json!({"linkStatus": "declined", "url": url}),
                "minus",
                "Link https://studio.example:3773 · Declined",
            ),
            (
                json!({"linkStatus": "cancelled"}),
                "minus",
                "Link a machine · Request ended",
            ),
            (
                json!({"linkStatus": "pending"}),
                "link",
                "Link a machine · Waiting for an answer in the original thread",
            ),
            (
                json!({"linkStatus": "postponed"}),
                "minus",
                "Link a machine · Unknown status",
            ),
            (
                json!({"linkStatus": ["linked"], "status": "completed"}),
                "minus",
                "Link a machine · Unknown status",
            ),
        ] {
            assert_eq!(ended(fields), (icon, text.to_owned()));
        }
    }

    #[test]
    fn a_move_and_a_report_say_how_they_ended() {
        for (fields, icon, text) in [
            (json!({"handoffStatus": "accepted"}), "check", "Accepted"),
            (
                json!({"handoffStatus": "accepted", "acceptedLabel": "Studio"}),
                "check",
                "Accepted for Studio",
            ),
            (
                json!({"handoffStatus": "accepted", "acceptedLabel": "Studio",
                    "failure": "No room."}),
                "x",
                "Accepted for Studio · Could not move: No room.",
            ),
            (json!({"handoffStatus": "declined"}), "minus", "Declined"),
            (json!({"handoffStatus": "cancelled"}), "minus", "Closed"),
            (
                json!({"handoffStatus": "pending"}),
                "lock",
                "Waiting in the original thread",
            ),
            (json!({"handoffStatus": "x"}), "minus", "Unknown status"),
        ] {
            let text = format!("Move this thread · {text}");
            assert_eq!(row("handoff_request", fields), (icon, text));
        }
        for (status, icon, text) in [
            ("sent", "check", "Sent"),
            ("declined", "minus", "Not sent"),
            ("cancelled", "minus", "Closed without sending"),
            ("pending", "lock", "Waiting in the original thread"),
            ("x", "minus", "Unknown status"),
        ] {
            let text = format!("Feedback for the T3 team · {text}");
            let fields = json!({"feedbackStatus": status});
            assert_eq!(row("feedback_request", fields), (icon, text));
        }
    }

    /// The other machine chooses its name and its failure: neither draws more than a line, nor
    /// hides anything in it.
    #[test]
    fn a_machine_s_words_are_held_to_one_line() {
        let name = format!("Studio\n\u{202e}{}", "x".repeat(100_000));
        for (kind, fields) in [
            (
                "link_request",
                json!({"linkStatus": "linked", "linkedLabel": name}),
            ),
            (
                "link_request",
                json!({"linkStatus": "failed", "failure": name}),
            ),
            (
                "handoff_request",
                json!({"handoffStatus": "accepted", "acceptedLabel": name, "failure": name}),
            ),
        ] {
            let (_, text) = row(kind, fields);
            assert!(text.contains("Studio U+202Exxx"), "{}", &text[..80]);
            assert!(!text.contains('\n') && text.chars().count() < 1100);
        }
    }

    #[test]
    fn requests_waiting_in_this_thread_are_kept() {
        let request = |id: &str, thread: &str, kind: &str, key: &str, status: Value| {
            let mut item = json!({"id": id, "threadId": thread, "type": kind,
                "ordinal": 1, "status": "waiting", "updatedAt": "1"});
            item[key] = status;
            item
        };
        let detail = decoded(json!([
            request("link", "t", "link_request", "linkStatus", json!("pending")),
            request(
                "move",
                "t",
                "handoff_request",
                "handoffStatus",
                json!("pending")
            ),
            request(
                "report",
                "t",
                "feedback_request",
                "feedbackStatus",
                json!("pending")
            ),
            // Absent: the item's own status tells.
            request("old", "t", "link_request", "unused", json!(null)),
            request("done", "t", "link_request", "linkStatus", json!("declined")),
            request("other", "t", "link_request", "linkStatus", json!("later")),
            request(
                "forked",
                "source",
                "link_request",
                "linkStatus",
                json!("pending")
            ),
            request(
                "secret",
                "t",
                "secret_request",
                "secretStatus",
                json!("pending")
            ),
        ]));
        let waiting = pending(&detail);
        let ids: Vec<&str> = waiting.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["link", "move", "report", "old"]);
    }

    #[test]
    fn a_link_card_names_where_the_address_leads() {
        let request = item(
            "link_request",
            json!({"url": "https://trusted.example@evil.example:8443/pair", "label": "My server",
                "environmentId": "env", "reason": " Deploy from there ",
                "requestedAccess": "full-access", "linkStatus": "pending"}),
        );
        let card = card(&request);
        assert_eq!(
            card.title,
            "Link https://evil.example:8443 to this environment"
        );
        assert_eq!(card.text, "Deploy from there");
        // The name an address answers with is not shown.
        assert_eq!(
            rows(&card),
            [
                ("Address", "https://trusted.example@evil.example:8443/pair"),
                ("Access", "Full access")
            ]
        );
        assert!(
            card.limit
                .is_some_and(|limit| limit.contains("pairing code"))
        );
        assert!(!can_send(&request));
        assert_eq!(
            answer(&request, Reply::Decline),
            (
                "peerLinks.answerRequest",
                json!({"threadId": "t", "turnItemId": "i", "answer": {"type": "decline"}})
            )
        );
    }

    #[test]
    fn a_link_card_without_an_address_names_the_machine() {
        let named = card(&item(
            "link_request",
            json!({"label": "Studio", "environmentId": "env", "hint": "vps", "reason": ""}),
        ));
        assert_eq!(named.title, "Link a machine to this environment");
        assert_eq!(rows(&named), [("Machine", "Studio")]);
        let hinted = card(&item("link_request", json!({"hint": "vps", "label": "  "})));
        assert_eq!(rows(&hinted), [("Machine", "vps")]);
        // Absent and malformed fields leave the card standing.
        let bare = card(&item(
            "link_request",
            json!({"url": 4, "reason": null, "requestedAccess": ["x"]}),
        ));
        assert_eq!(bare.title, "Link a machine to this environment");
        assert_eq!((bare.text.as_str(), bare.rows.len()), ("", 0));
        let odd = card(&item(
            "link_request",
            json!({"url": "not an address", "requestedAccess": "later-mode"}),
        ));
        assert_eq!(odd.title, "Link not an address to this environment");
        assert_eq!(rows(&odd)[1], ("Access", "later-mode"));
    }

    #[test]
    fn a_move_card_can_be_put_off() {
        let request = item(
            "handoff_request",
            json!({"label": "Studio", "projectId": "p", "continuationPrompt": "Run the tests"}),
        );
        let shown = card(&request);
        assert_eq!(shown.title, "Move this thread to another machine?");
        assert_eq!(shown.decline, "Not now");
        assert_eq!(
            rows(&shown),
            [
                ("Machine", "Studio"),
                ("Project", "p"),
                ("Continues with", "Run the tests")
            ]
        );
        assert_eq!(
            answer(&request, Reply::Decline),
            (
                "threadHandoff.cancel",
                json!({"threadId": "t", "turnItemId": "i"})
            )
        );
        assert!(card(&item("handoff_request", json!({}))).rows.is_empty());
    }

    #[test]
    fn a_report_card_shows_everything_it_sends() {
        let request = item(
            "feedback_request",
            json!({"preview": {"kind": "missing_capability", "subject": "Search",
                "expected": "Results", "actual": "Nothing", "workaround": "",
                "trace": {"turns": 1, "textTurns": 0, "truncated": false, "entries": []},
                "machine": {"os": "linux"}, "later": "", "older": null}}),
        );
        let shown = card(&request);
        let mut shown = rows(&shown);
        // The keys' order depends on how serde_json is built.
        shown[4..].sort();
        assert_eq!(
            shown,
            [
                ("Kind", "Missing capability"),
                ("About", "Search"),
                ("Expected", "Results"),
                ("Happened", "Nothing"),
                ("later", r#""""#),
                ("machine", r#"{"os":"linux"}"#),
                ("older", "null"),
            ]
        );
        assert!(can_send(&request));
        assert!(conversation(&request).is_none());
        assert_eq!(
            answer(
                &request,
                Reply::Send {
                    include_conversation: true
                }
            ),
            (
                "agentFeedback.answerRequest",
                json!({"threadId": "t", "turnItemId": "i", "answer": "send",
                    "includeConversation": true})
            )
        );
        assert_eq!(
            answer(&request, Reply::Decline).1["answer"],
            json!("decline")
        );
    }

    /// The phone accepts neither. The client on a computer does.
    #[test]
    fn a_client_that_cannot_accept_says_which_one_can() {
        for kind in ["link_request", "handoff_request"] {
            let limit = card(&item(kind, json!({}))).limit.expect("a reason");
            assert!(limit.contains("in Pluto on a computer"), "{limit}");
            assert!(!limit.contains("T3 Code"), "{limit}");
        }
    }

    /// A report that cannot be shown cannot be sent, only refused.
    #[test]
    fn an_unreadable_report_is_not_sent() {
        for preview in [json!(null), json!("later"), json!([1])] {
            let request = item("feedback_request", json!({"preview": preview}));
            assert!(!can_send(&request));
            let shown = card(&request);
            assert!(shown.limit.is_some());
            assert_eq!(shown.decline, "Don't send");
        }
        let absent = item("feedback_request", json!({}));
        assert!(!can_send(&absent));
        assert!(outline(&absent, true).is_none());
    }

    #[test]
    fn the_outline_says_what_it_holds() {
        let trace = json!({"turns": 5, "textTurns": 2, "truncated": true, "entries": [
            {"turn": 3, "type": "user", "length": 1, "text": "?"},
            {"turn": 3, "type": "tool", "tool": "Bash", "outcome": "error", "durationMs": 1240},
            {"turn": 4, "type": "tool", "durationMs": 12_600},
            {"turn": 5, "type": "assistant", "length": 40},
        ]});
        assert_eq!(
            outline_summary(&trace),
            "Outline of 5 recent turns, message text of the last 3 turns, shortened to fit"
        );
        assert_eq!(
            conversation_hint(&trace),
            "Adds the text of your messages and the agent's replies in the last 3 turns."
        );
        let shown = outline_lines(&trace);
        let lines: Vec<&str> = shown.iter().map(|line| line.line.as_str()).collect();
        assert_eq!(
            lines,
            [
                "Turn 3 · You · 1 character",
                "Turn 3 · Bash · error · 1.2 s",
                "Turn 4 · tool · 13 s",
                "Turn 5 · Agent · 40 characters",
            ]
        );
        assert_eq!(shown[0].text.as_deref(), Some("?"));
        let request = item(
            "feedback_request",
            json!({"preview": {"trace": {"turns": 1, "entries": []}}, "conversationTrace": trace}),
        );
        assert_eq!(
            outline(&request, true).map(outline_summary),
            Some(outline_summary(&trace))
        );
        assert_eq!(
            outline(&request, false).map(outline_summary).as_deref(),
            Some("Outline of 1 recent turn, no message text")
        );
        assert_eq!(
            outline_summary(&json!({"entries": []})),
            "Outline of the conversation"
        );
    }

    /// The card says it shows everything that leaves the machine: what this
    /// client does not know, or not in this shape, is shown as sent.
    #[test]
    fn nothing_leaves_without_being_shown() {
        let odd = json!({"turns": "3", "textTurns": 1, "truncated": null, "machine": {"os": "x"},
        "entries": [
            {"turn": 5, "type": "assistant", "attachment": "x"},
            "later",
            {"turn": 1, "type": "user", "length": 4, "text": ["typed"]},
            {"turn": 1, "type": "assistant", "length": "many"},
            {"turn": 1, "type": "tool", "tool": {"name": "Bash"}},
            {"turn": 1, "type": "tool", "outcome": 5},
            {"turn": 1, "type": "tool", "durationMs": "3"},
            {"turn": 1, "type": "tool", "tool": "Bash", "length": 7},
            {"turn": 1, "type": "user", "length": 4, "tool": null},
        ]});
        let shown = outline_lines(&odd);
        let lines: Vec<&str> = shown.iter().map(|line| line.line.as_str()).collect();
        assert_eq!(lines.len(), 11, "{lines:?}");
        for line in [r#"machine: {"os":"x"}"#, r#"turns: "3""#] {
            assert!(lines[..2].contains(&line), "{lines:?}");
        }
        // Compared as values: the keys' order depends on how serde_json is built.
        let as_sent: Vec<Value> = lines[2..10]
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(as_sent, odd["entries"].as_array().unwrap()[..8]);
        assert_eq!(lines[10], "Turn 1 · You · 4 characters");
        // No claim about the text it holds.
        let unknown = "with parts this version of Pluto does not know";
        assert_eq!(
            outline_summary(&odd),
            format!("Outline of the conversation, {unknown}")
        );
        assert_eq!(
            outline_summary(&json!({"turns": 2, "entries": ["later"]})),
            format!("Outline of 2 recent turns, {unknown}")
        );
        // An outline of another shape is shown whole.
        for (trace, line) in [
            (json!({"later": 1}), r#"{"later":1}"#),
            (json!("later"), r#""later""#),
        ] {
            assert_eq!(outline_lines(&trace)[0].line, line);
            assert!(outline_summary(&trace).ends_with(unknown));
        }
    }
}
