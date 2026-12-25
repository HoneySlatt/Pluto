//! What a secret request (`secret_request`) asks to type and the answer it
//! takes, ported from upstream `client-runtime/secretRequest.ts`. The values
//! themselves stay with the interface, which drops them once answered.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::model::{Detail, Thread, TurnItem};

/// One field to type.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// Its key among the values: the field's name, or "" for a request that
    /// asks for one value without naming it.
    pub key: String,
    pub label: String,
    pub placeholder: String,
    /// Masked unless the request says the value is no secret, as an email.
    pub masked: bool,
    pub optional: bool,
}

/// What has been typed, by `Input::key`, zeroed when dropped.
pub type Values = HashMap<String, Zeroizing<String>>;

/// The page a request sends the user to, for creating a key.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub href: String,
    /// What the link reads: where it leads, port included.
    pub host: String,
}

/// Whether the item still waits for an answer.
pub fn is_pending(item: &TurnItem) -> bool {
    item.str("secretStatus").unwrap_or("pending") == "pending"
}

/// The row of a request answered, ended, or asked in another thread: its
/// icon and what became of it.
pub fn outcome(item: &TurnItem) -> (&'static str, &'static str) {
    match item.str("secretStatus").unwrap_or("pending") {
        "pending" => ("lock", "Waiting for an answer in the original thread"),
        "saved" => ("check", "Saved securely and kept private"),
        "declined" => ("minus", "Declined"),
        _ => ("minus", "Request ended"),
    }
}

/// The same, where an end that this client does not know is said to be unknown. The phone's rows
/// still say that such a request ended.
pub fn outcome_or_unknown(item: &TurnItem) -> (&'static str, &'static str) {
    let known = ["pending", "saved", "declined", "cancelled"];
    match item.str("secretStatus") {
        Some(status) if !known.contains(&status) => ("minus", crate::agent_requests::UNKNOWN_END),
        _ => outcome(item),
    }
}

/// Whether the request `id` of `thread_id` may still wait for the values
/// typed for it: what the server last said of it, in the `open` thread or in
/// the list of `threads`.
pub fn may_wait(open: Option<&Detail>, threads: &[Arc<Thread>], thread_id: &str, id: &str) -> bool {
    let detail = open.filter(|detail| detail.id() == thread_id);
    let item = detail.and_then(|d| d.turn_items.iter().rev().find(|item| item.id == *id));
    if let Some(item) = item {
        return is_pending(item);
    }
    // Of a thread that is not open, its row tells only the request in front:
    // another one there may hide this one, none means it ended.
    let thread = threads.iter().find(|thread| thread.id == thread_id);
    thread.is_some_and(|thread| thread.pending_runtime_request.is_some())
}

/// Why an answer failed, to show: never a failure that repeats what was
/// typed.
pub fn failure(error: &str, values: Option<&Values>) -> String {
    let repeats = values.is_some_and(|values| {
        let mut typed = values.values().map(|value| value.trim());
        typed.any(|value| !value.is_empty() && error.contains(value))
    });
    if repeats {
        "Could not answer the request. Try again.".to_owned()
    } else {
        error.to_owned()
    }
}

/// The fields to fill. `None` when the request names fields that this client
/// cannot read: guessing would send a secret under the wrong name.
pub fn inputs(item: &TurnItem) -> Option<Vec<Input>> {
    let fields = item.get("fields");
    if fields.is_null() {
        return Some(vec![Input {
            key: String::new(),
            label: item.str("label").unwrap_or("Secret").to_owned(),
            placeholder: item
                .str("placeholder")
                .unwrap_or("Paste the secret")
                .to_owned(),
            masked: true,
            optional: false,
        }]);
    }
    let inputs = fields
        .as_array()?
        .iter()
        .map(input)
        .collect::<Option<Vec<_>>>()?;
    (!inputs.is_empty()).then_some(inputs)
}

fn input(field: &Value) -> Option<Input> {
    let filled = |key: &str| field[key].as_str().filter(|text| !text.trim().is_empty());
    let name = filled("name")?;
    let label = filled("label").unwrap_or(name);
    let optional = field["optional"] == true;
    Some(Input {
        key: name.to_owned(),
        label: if optional {
            format!("{label} (optional)")
        } else {
            label.to_owned()
        },
        placeholder: field["placeholder"].as_str().unwrap_or_default().to_owned(),
        masked: field["secret"] != false,
        optional,
    })
}

fn typed<'a>(values: &'a Values, input: &Input) -> Option<&'a str> {
    values
        .get(&input.key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

/// Whether every required field has a value, and at least one field does.
/// Copies none of them, so that a card may ask at every frame.
pub fn is_ready(inputs: &[Input], values: &Values) -> bool {
    let filled = |input: &Input| typed(values, input).is_some();
    inputs.iter().any(filled) && inputs.iter().all(|input| input.optional || filled(input))
}

/// The answer that saves `values`, trimmed, once they are ready.
pub fn answer(item: &TurnItem, values: &Values) -> Option<Value> {
    let inputs = inputs(item).filter(|inputs| is_ready(inputs, values))?;
    let mut filled: Map<String, Value> = inputs
        .into_iter()
        .filter_map(|input| {
            let value = json!(typed(values, &input)?);
            Some((input.key, value))
        })
        .collect();
    Some(if item.get("fields").is_null() {
        json!({"type": "save", "secret": filled.remove("")})
    } else {
        json!({"type": "save", "values": filled})
    })
}

/// `secretRequestPageUrl`: the request's page, when it is one of the web.
pub fn page(item: &TurnItem) -> Option<Page> {
    let page = url::Url::parse(item.str("url")?).ok()?;
    let host = page.host_str().filter(|host| !host.is_empty())?;
    if !matches!(page.scheme(), "http" | "https") {
        return None;
    }
    Some(Page {
        host: match page.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        },
        href: page.to_string(),
    })
}

/// `secretRequestPrivacyNote`: who can read the value. The card must not
/// promise more than the request's delivery keeps.
pub fn privacy_note(item: &TurnItem) -> &'static str {
    match item.get("delivery") {
        Value::Null => "Stored securely, never shown to the agent",
        delivery if delivery != "file" => {
            "This request delivers the value in a way Pluto does not know: the agent may read it"
        }
        _ if item.get("fields").is_null() => {
            "Kept out of chat, in a private file this agent's commands can read for 24 hours"
        }
        _ => "Kept out of chat, in private files this agent's commands can read for 24 hours",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(fields: Value) -> TurnItem {
        let mut item = json!({"id": "i", "threadId": "t", "type": "secret_request",
            "label": "OpenAI key", "secretStatus": "pending"});
        for (key, value) in fields.as_object().unwrap() {
            item[key] = value.clone();
        }
        serde_json::from_value(item).unwrap()
    }

    fn values(entries: &[(&str, &str)]) -> Values {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), Zeroizing::new((*value).to_owned())))
            .collect()
    }

    #[test]
    fn a_request_without_fields_asks_for_one_value() {
        let item = request(json!({}));
        let asked = inputs(&item).unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].label, "OpenAI key");
        assert_eq!(asked[0].placeholder, "Paste the secret");
        assert!(asked[0].masked && !asked[0].optional);
        assert_eq!(answer(&item, &Values::new()), None);
        assert_eq!(answer(&item, &values(&[("", "  ")])), None);
        assert_eq!(
            answer(&item, &values(&[("", " sk-1 ")])),
            Some(json!({"type": "save", "secret": "sk-1"}))
        );
    }

    #[test]
    fn each_field_is_asked_and_sent_under_its_name() {
        let item = request(json!({"fields": [
            {"name": "EMAIL", "label": "Email", "secret": false, "placeholder": "you@example.com"},
            {"name": "PASSWORD", "label": "Password"},
            {"name": "OTP", "label": "One-time code", "optional": true},
        ]}));
        let asked = inputs(&item).unwrap();
        let shown: Vec<_> = asked
            .iter()
            .map(|input| (input.label.as_str(), input.masked))
            .collect();
        assert_eq!(
            shown,
            [
                ("Email", false),
                ("Password", true),
                ("One-time code (optional)", true)
            ]
        );
        // Every required field first.
        assert_eq!(answer(&item, &values(&[("EMAIL", "a@b.c")])), None);
        assert_eq!(
            answer(
                &item,
                &values(&[("EMAIL", "a@b.c"), ("PASSWORD", " p "), ("OTP", " ")])
            ),
            Some(json!({"type": "save", "values": {"EMAIL": "a@b.c", "PASSWORD": "p"}}))
        );
    }

    #[test]
    fn only_optional_fields_still_need_one_value() {
        let item = request(json!({"fields": [
            {"name": "A", "label": "A", "optional": true},
            {"name": "B", "optional": true, "secret": "maybe"},
        ]}));
        // A field without a label goes by its name, and what is no clear "no"
        // stays masked.
        let asked = inputs(&item).unwrap();
        assert_eq!(asked[1].label, "B (optional)");
        assert!(asked[1].masked);
        assert_eq!(answer(&item, &Values::new()), None);
        assert_eq!(
            answer(&item, &values(&[("B", "b")])),
            Some(json!({"type": "save", "values": {"B": "b"}}))
        );
    }

    /// Nothing is typed, nor sent, under a name the client made up.
    #[test]
    fn unreadable_fields_are_not_guessed() {
        for fields in [
            json!([]),
            json!("KEY"),
            json!({"name": "KEY"}),
            json!([{"name": "KEY", "label": "Key"}, {"label": "No name"}]),
            json!([{"name": " ", "label": "Blank"}]),
        ] {
            let item = request(json!({"fields": fields}));
            assert_eq!(inputs(&item), None, "{fields}");
            assert_eq!(answer(&item, &values(&[("", "s"), ("KEY", "s")])), None);
        }
    }

    #[test]
    fn a_failure_never_repeats_what_was_typed() {
        let typed = values(&[("", " "), ("KEY", " sk-1 ")]);
        let words = "Could not answer the request. Try again.";
        assert_eq!(failure("invalid sk-1!", Some(&typed)), words);
        // An empty field is in every text.
        assert_eq!(failure("No vault", Some(&typed)), "No vault");
        assert_eq!(failure("No vault", None), "No vault");
    }

    #[test]
    fn a_page_opens_only_on_the_web() {
        let page_of = |url: Value| page(&request(json!({"url": url})));
        assert_eq!(
            page_of(json!("https://trusted.example@keys.example:8443/new?a=1")),
            Some(Page {
                href: "https://trusted.example@keys.example:8443/new?a=1".into(),
                host: "keys.example:8443".into(),
            })
        );
        for refused in [
            json!("javascript:alert(1)"),
            json!("file:///etc/passwd"),
            json!("pluto://prompt"),
            json!("keys.example"),
            json!(""),
            json!(null),
            json!(3),
        ] {
            assert_eq!(page_of(refused.clone()), None, "{refused}");
        }
        assert_eq!(page(&request(json!({}))), None);
    }

    #[test]
    fn the_privacy_note_follows_the_delivery() {
        assert!(privacy_note(&request(json!({}))).contains("never shown to the agent"));
        let file = privacy_note(&request(json!({"delivery": "file"})));
        assert!(file.contains("a private file this agent's commands can read"));
        let files = privacy_note(&request(json!({"delivery": "file", "fields": []})));
        assert!(files.contains("private files"));
        let unknown = privacy_note(&request(json!({"delivery": "later"})));
        assert!(unknown.contains("may read it"));
    }
}
