//! How a client asks for the server's list of threads (`orchestration.subscribeShell`), as T3's own
//! clients do (`client-runtime`, `shell.ts`): without the threads that are over and the subagents
//! that rest when it can do without them, and from where it was when it held the list already.
//!
//! A server says which of these it knows; it is asked for nothing else.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

/// A list held for longer is asked for whole again, as T3's clients do: what the changes since would
/// not tell of is caught up.
const KEEPS: Duration = Duration::from_secs(12 * 60 * 60);

/// What a whole list was read from: a place in a server's history means something there alone.
#[derive(Debug, PartialEq)]
pub(crate) struct Origin {
    environment: String,
    version: Value,
    migration: Value,
    /// By the wall's clock, which goes on while the machine sleeps.
    at: SystemTime,
}

impl Origin {
    /// None for a server too old to tell its id.
    pub fn of(config: &Value) -> Option<Self> {
        let environment = &config["environment"];
        let id = environment["environmentId"].as_str();
        Some(Self {
            environment: id.filter(|id| !id.trim().is_empty())?.to_owned(),
            version: environment["serverVersion"].clone(),
            migration: environment["databaseMigration"].clone(),
            at: SystemTime::now(),
        })
    }

    pub fn earlier(&self, earlier: Duration) -> Self {
        Self {
            environment: self.environment.clone(),
            version: self.version.clone(),
            migration: self.migration.clone(),
            at: self.at - earlier,
        }
    }

    /// Whether the server that says `config` can go on from this list.
    pub fn holds(&self, config: &Value) -> bool {
        // A clock set back says nothing of the list's age.
        let recent = self.at.elapsed().is_ok_and(|age| age < KEEPS);
        let same = Self::of(config).is_some_and(|other| {
            (&self.environment, &self.version, &self.migration)
                == (&other.environment, &other.version, &other.migration)
        });
        recent && same
    }
}

/// The list that a client holds, for its next connection.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub origin: Arc<Origin>,
    /// Where it stands in the server's history.
    pub sequence: u64,
}

/// What a client asks of the list. By default, all of it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Listing {
    /// It does without the threads that are over and the subagents that rest.
    pub trimmed: bool,
    pub held: Option<Held>,
}

impl Listing {
    /// The input of `subscribeShell` for the server that says `config`.
    pub fn input(&self, config: &Value) -> Value {
        let mut input = json!({});
        if self.trimmed && config["shellThreadFamilies"] == true {
            input["omitIdleSubagents"] = json!(true);
            if config["shellOlderSettled"] == true {
                input["omitOlderSettled"] = json!(true);
            }
        }
        if let Some(held) = self.held.as_ref().filter(|held| held.origin.holds(config)) {
            input["afterSequence"] = json!(held.sequence);
            // The changes come one by one: it says when they were all told.
            input["requestCompletionMarker"] = json!(true);
        }
        input
    }
}
