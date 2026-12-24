//! The requests that a webhook task received (`ScheduledTaskWebhookDelivery`). The server keeps the
//! last ones, cuts their bodies and redacts the credentials in their headers and query: they are
//! shown as it sends them.

use serde_json::{Value, json};

use crate::timeline::parse_time;

const UNREADABLE: &str = "The server's answer could not be read.";

/// `WEBHOOK_DELIVERY_LOG_PROMPT_LIMIT`, in UTF-16 units: what the server keeps of a prompt.
const PROMPT_KEPT: usize = 64 * 1024;

/// `scheduledTasks.listWebhookDeliveries`. Without `acceptAnyOutcome`, the server leaves out the
/// requests that ended in a way older clients do not know.
pub fn deliveries_input(task: &str) -> Value {
    json!({"id": task, "acceptAnyOutcome": true})
}

/// `scheduledTasks.getWebhookDelivery`.
pub fn delivery_input(task: &str, delivery: &str) -> Value {
    json!({"id": task, "deliveryId": delivery, "acceptAnyOutcome": true})
}

/// What became of a request, for its color (`deliveryOutcomeVariant`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Good,
    /// It ran nothing, as asked.
    Held,
    Bad,
    Plain,
}

/// One request, as the list shows it.
#[derive(Debug, PartialEq)]
pub struct Summary {
    pub id: String,
    pub received_at: String,
    pub method: String,
    pub content_type: Option<String>,
    /// Of the body as it came, before the server cut it.
    pub body_bytes: Option<u64>,
    outcome: String,
    pub signature_verified: bool,
    /// It opened a window that has not closed yet: its run is to come.
    pub pending_window: bool,
    /// The prompt's placeholders that the request left empty.
    pub missing_fields: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Deliveries {
    /// The latest first.
    pub list: Vec<Summary>,
    /// How many more came that this client cannot read.
    pub unread: usize,
}

/// One request, whole but for what the server cut. Not `Debug`: its body may hold anything.
pub struct Delivery {
    pub summary: Summary,
    pub headers: Vec<(String, String)>,
    pub query: String,
    pub body: String,
    pub body_truncated: bool,
    /// None when no run was started.
    pub prompt: Option<String>,
    /// The prompt is as long as the server keeps them: it may have been longer, which it does not
    /// say.
    pub prompt_full: bool,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

impl Summary {
    /// None without what tells one from another and what became of it.
    fn read(delivery: &Value) -> Option<Self> {
        let missing = delivery["missingFields"].as_array().into_iter().flatten();
        Some(Self {
            id: text(&delivery["id"])?,
            received_at: text(&delivery["receivedAt"]).unwrap_or_default(),
            method: text(&delivery["method"]).unwrap_or_default(),
            content_type: text(&delivery["contentType"]),
            body_bytes: delivery["bodyBytes"].as_u64(),
            outcome: text(&delivery["outcome"])?,
            signature_verified: delivery["signatureVerified"] == true,
            pending_window: delivery["pendingWindow"] == true,
            missing_fields: missing.filter_map(text).collect(),
            error: text(&delivery["error"]).filter(|error| !error.is_empty()),
        })
    }

    /// `webhookDeliveryLabel`, but for "Ran": the server accepts a request before its run starts,
    /// which may fail. An outcome that this client does not know shows the server's own word.
    pub fn label(&self) -> String {
        match self.outcome.as_str() {
            "accepted" if self.pending_window => "Opened window",
            "accepted" => "Accepted",
            "dispatch_failed" => "Run failed",
            "duplicate" => "Duplicate",
            "coalesced" => "Coalesced",
            "filtered" => "Filtered",
            "rejected_signature" => "Bad signature",
            "disabled" => "Task paused",
            "rate_limited" => "Rate limited",
            "expired" => "Too old",
            other => return other.replace('_', " "),
        }
        .to_owned()
    }

    pub fn tone(&self) -> Tone {
        if self.pending_window {
            return Tone::Held;
        }
        match self.outcome.as_str() {
            "accepted" => Tone::Good,
            "duplicate" | "coalesced" | "disabled" | "rate_limited" | "expired" => Tone::Held,
            "dispatch_failed" | "rejected_signature" => Tone::Bad,
            _ => Tone::Plain,
        }
    }

    /// `error` says which filter did not match, rather than what went wrong.
    pub fn filtered(&self) -> bool {
        self.outcome == "filtered"
    }
}

impl Deliveries {
    pub fn read(answer: &Value) -> Result<Self, String> {
        let deliveries = answer["deliveries"].as_array().ok_or(UNREADABLE)?;
        let list: Vec<_> = deliveries.iter().filter_map(Summary::read).collect();
        let unread = deliveries.len() - list.len();
        Ok(Self { list, unread })
    }

    /// When the last run of `task` failed: the request that it most likely came from, by its id,
    /// and what it failed on.
    ///
    /// The server keeps which request it was (`last_run_webhook_delivery_id`) but does not say it.
    /// It runs them one after the other, and a webhook task has no other runs: the request is the
    /// last one accepted before the run began, unless another came while it waited for its turn.
    pub fn failed_run<'a>(&self, task: &'a Value) -> Option<(&str, Option<&'a str>)> {
        if task["lastRunStatus"] != "failed" {
            return None;
        }
        let began = parse_time(task["lastRunAt"].as_str()?)?;
        let ran = self.list.iter().find(|delivery| {
            let started = matches!(delivery.outcome.as_str(), "accepted" | "dispatch_failed");
            let came = parse_time(&delivery.received_at);
            started && !delivery.pending_window && came.is_some_and(|came| came <= began)
        })?;
        let error = task["lastRunError"].as_str();
        Some((&ran.id, error.filter(|error| !error.trim().is_empty())))
    }
}

impl Delivery {
    pub fn read(answer: &Value) -> Result<Self, String> {
        let delivery = &answer["delivery"];
        let headers = delivery["headers"].as_object().into_iter().flatten();
        let headers = headers.map(|(name, value)| {
            let value = text(value).unwrap_or_else(|| value.to_string());
            (name.clone(), value)
        });
        let prompt = text(&delivery["renderedPrompt"]);
        let kept = prompt
            .as_ref()
            .map_or(0, |text| text.encode_utf16().count());
        Ok(Self {
            summary: Summary::read(delivery).ok_or(UNREADABLE)?,
            headers: headers.collect(),
            query: text(&delivery["query"]).unwrap_or_default(),
            body: text(&delivery["body"]).ok_or(UNREADABLE)?,
            body_truncated: delivery["bodyTruncated"] == true,
            prompt,
            // It cuts one unit earlier rather than a character in two.
            prompt_full: kept >= PROMPT_KEPT - 1,
        })
    }
}
