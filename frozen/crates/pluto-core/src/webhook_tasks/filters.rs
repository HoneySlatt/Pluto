//! Which requests run a webhook task (`ScheduledTaskWebhookFilter`, `WebhookFilterDraft`).

use serde_json::{Map, Value, json};

use super::of_request;

/// `MAX_WEBHOOK_FILTERS`.
pub const MAX_FILTERS: usize = 16;

/// How a filter compares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Equals,
    NotEquals,
    In,
    StartsWith,
    Exists,
}

/// `WEBHOOK_FILTER_OPS`, in its order.
pub const OPS: [Op; 5] = [
    Op::Equals,
    Op::NotEquals,
    Op::In,
    Op::StartsWith,
    Op::Exists,
];

impl Op {
    fn wire(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::NotEquals => "notEquals",
            Self::In => "in",
            Self::StartsWith => "startsWith",
            Self::Exists => "exists",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::NotEquals => "does not equal",
            Self::In => "is one of",
            Self::StartsWith => "starts with",
            Self::Exists => "exists",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Test {
    Known(Op),
    /// One that this client cannot read: it can only be kept or removed.
    Unread,
}

/// One filter, as its row shows it.
#[derive(Clone, Debug)]
pub struct Filter {
    pub path: String,
    pub test: Test,
    /// What the path is compared with; the values of `Op::In` are separated by commas, which none
    /// of them can hold.
    pub value: String,
    /// The filter as the server stored it; null for a new one.
    stored: Value,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            path: String::new(),
            test: Test::Known(Op::Equals),
            value: String::new(),
            stored: Value::Null,
        }
    }
}

impl Filter {
    pub(super) fn read(stored: &Value) -> Self {
        let op = OPS.into_iter().find(|op| stored["op"] == op.wire());
        let value = match (op, &stored["value"]) {
            (Some(Op::Exists), _) => Some(String::new()),
            (Some(Op::In), Value::Array(values)) => {
                let values: Option<Vec<_>> = values.iter().map(Value::as_str).collect();
                values.map(|values| values.join(", "))
            }
            (Some(Op::Equals | Op::NotEquals | Op::StartsWith), Value::String(value)) => {
                Some(value.clone())
            }
            _ => None,
        };
        let path = stored["path"].as_str();
        let test = match (op, &value, path) {
            (Some(op), Some(_), Some(_)) => Test::Known(op),
            _ => Test::Unread,
        };
        Self {
            path: path.unwrap_or_default().to_owned(),
            test,
            value: value.unwrap_or_default(),
            stored: stored.clone(),
        }
    }

    /// The test of a filter that this client cannot read, as the server names it.
    pub fn unread_name(&self) -> String {
        self.stored["op"].as_str().unwrap_or("no test").to_owned()
    }

    /// Whether both would be saved alike (`webhookFilterDraftsChanged`).
    pub(super) fn same(&self, other: &Self) -> bool {
        self.test == other.test
            && self.path == other.path
            && match self.test {
                Test::Known(Op::Exists) => true,
                Test::Known(_) => self.value == other.value,
                Test::Unread => self.stored == other.stored,
            }
    }

    /// What the server stores, or what the filter lacks.
    fn written(&self) -> Result<Value, &'static str> {
        let op = match self.test {
            Test::Known(op) => op,
            Test::Unread => return Ok(self.stored.clone()),
        };
        // One that was not touched goes back as it was, whatever this client thinks of it.
        if !self.stored.is_null() && self.same(&Self::read(&self.stored)) {
            return Ok(self.stored.clone());
        }
        let path = self.path.trim();
        let lacks = match op {
            Op::Exists => "",
            Op::In => ", and at least one value",
            Op::Equals | Op::NotEquals | Op::StartsWith => ", and a value",
        };
        let value = match op {
            Op::Exists => None,
            Op::In => {
                let values = self.value.split(',').map(str::trim);
                let values: Vec<_> = values.filter(|value| !value.is_empty()).collect();
                if values.is_empty() {
                    return Err(lacks);
                }
                Some(json!(values))
            }
            Op::Equals | Op::NotEquals | Op::StartsWith => Some(json!(self.value)),
        };
        if !of_request(path) {
            return Err(lacks);
        }
        let mut written = match &self.stored {
            Value::Object(stored) => stored.clone(),
            _ => Map::new(),
        };
        written.insert("path".into(), json!(path));
        written.insert("op".into(), json!(op.wire()));
        match value {
            Some(value) => written.insert("value".into(), value),
            None => written.remove("value"),
        };
        Ok(Value::Object(written))
    }
}

/// `parseWebhookFilterDrafts`; the error names the first row that would not be saved.
pub(super) fn written(filters: &[Filter]) -> Result<Value, String> {
    if filters.len() > MAX_FILTERS {
        return Err(format!("Use at most {MAX_FILTERS} filters."));
    }
    let written = filters.iter().enumerate().map(|(index, filter)| {
        filter.written().map_err(|lacks| {
            let number = index + 1;
            format!("Filter {number} needs a path under body, headers or query{lacks}.")
        })
    });
    Ok(Value::Array(written.collect::<Result<_, _>>()?))
}
