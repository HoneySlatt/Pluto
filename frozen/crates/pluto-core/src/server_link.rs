//! A client's link to one server: its address, its key, the connection, and when a server that was
//! lost is tried again. The desktop and the phone each hold one.
//!
//! The link never waits by itself. It says when the next try is due ([`ServerLink::next_try`],
//! [`ServerLink::take_wait`]), and the client waits its own way, then calls [`ServerLink::open`]:
//! egui asks for a frame, Android sets a timer whose clock goes on while the phone sleeps.

use std::fmt;
use std::time::{Duration, Instant};

use serde_json::Value;
use zeroize::Zeroizing;

use crate::Repaint;
use crate::protocol::{Action, Connection, Event};
use retries::Retries;

mod retries;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct ServerLink {
    address: String,
    /// In memory only, and in no text: see the `Debug` below. None while the client asks the server
    /// for one: no connection starts without.
    key: Option<Zeroizing<String>>,
    /// The server's own id (`environmentId`), once told by the server at this address.
    environment: Option<String>,
    connection: Option<Connection>,
    /// The connection's first snapshot came. True only while there is a connection.
    synced: bool,
    /// Counts the connections, those closed included: what belongs to an older one is ignored.
    generation: u64,
    lost: Option<Lost>,
    retries: Retries,
}

/// The server is out of reach.
pub struct Lost {
    /// Since the first failure in a row, not the last.
    pub since: Instant,
    /// Why the last connection ended, or could not start.
    pub error: String,
    /// The server refused the key. Another try would likely hear the same, so none goes by itself:
    /// each waits for the client's return to the front, a network's, or the owner.
    pub refused: bool,
}

/// A connection synchronized.
#[derive(Debug, PartialEq, Eq)]
pub struct Synced {
    /// The server had been lost.
    pub back: bool,
    /// The address now answers for another server than the last time.
    pub another_server: bool,
}

impl ServerLink {
    /// A link to no server yet. `network` is what [`Self::set_network`] says of a client that
    /// never calls it.
    pub fn new(network: Option<i64>) -> Self {
        let mut link = Self::default();
        link.set_network(network);
        link
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn environment(&self) -> Option<&str> {
        self.environment.as_deref()
    }

    /// Changes the server or its key. The connection there was and the try that waited end.
    pub fn aim(&mut self, address: String, key: Option<Zeroizing<String>>) {
        self.close();
        if address.trim() != self.address.trim() {
            self.environment = None;
        }
        self.address = address;
        self.key = key;
    }

    /// Ends the connection and the tries. The link still knows its server, for `open`.
    pub fn close(&mut self) {
        self.replace(None);
        self.lost = None;
        self.retries.start_over();
    }

    /// Opens a connection in place of the one there was. When it cannot even start, the caller
    /// passes the error to [`Self::ended`].
    pub fn open(&mut self, repaint: Repaint) -> Result<(), String> {
        // What was open ends first, whatever comes of the new one.
        self.replace(None);
        let key = self.key.clone().ok_or("Enter an access token.")?;
        let connection = Connection::open(&self.address, key, repaint)?;
        self.connection = Some(connection);
        Ok(())
    }

    /// Holds a connection that a test made ([`Connection::fake`]), as `open` holds its own.
    #[doc(hidden)]
    pub fn hold(&mut self, connection: Connection) {
        self.replace(Some(connection));
    }

    /// Lost for `longer` than it was, for a test of what a client says later.
    #[doc(hidden)]
    pub fn lose_earlier(&mut self, longer: Duration) {
        if let Some(lost) = &mut self.lost {
            lost.since = lost.since.checked_sub(longer).expect("a recent loss");
        }
    }

    /// As if the machine had slept for `long` since the next try was planned, for a test.
    #[doc(hidden)]
    pub fn sleep_through(&mut self, long: Duration) {
        self.retries.sleep_through(long);
    }

    fn replace(&mut self, connection: Option<Connection>) {
        self.generation += 1;
        self.connection = connection;
        self.synced = false;
        self.retries.replaced();
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn connection(&self) -> Option<&Connection> {
        self.connection.as_ref()
    }

    /// Whether commands may go. Sent earlier, they would end the connection.
    pub fn synced(&self) -> bool {
        self.synced
    }

    /// Sends `action` once the connection synchronized; false when it did not leave.
    pub fn send(&self, action: Action) -> bool {
        match &self.connection {
            Some(connection) if self.synced => {
                connection.send(action);
                true
            }
            _ => false,
        }
    }

    /// Asks an open connection for an answer within seconds: it may have died without a word.
    pub fn ping(&self) {
        if let Some(connection) = &self.connection {
            connection.send(Action::Ping);
        }
    }

    /// What the connection said since the last call. An older one is no longer heard. The caller
    /// passes on to the link what concerns it: [`Self::config`] and [`Self::ended`].
    pub fn events(&self) -> Vec<Event> {
        match &self.connection {
            Some(connection) => connection.events.try_iter().collect(),
            None => Vec::new(),
        }
    }

    /// Reads an item of the server's configuration. The connection's first snapshot synchronizes
    /// it, which is told once.
    pub fn config(&mut self, item: &Value) -> Option<Synced> {
        if self.synced || self.connection.is_none() || item["type"] != "snapshot" {
            return None;
        }
        self.synced = true;
        self.retries.reached();
        let told = item["config"]["environment"]["environmentId"].as_str();
        let told = told.filter(|id| !id.trim().is_empty());
        let both = told.zip(self.environment());
        let another_server = both.is_some_and(|(told, before)| told != before);
        // A server too old to tell its id leaves the last one told.
        if let Some(id) = told {
            self.environment = Some(id.to_owned());
        }
        Some(Synced {
            back: self.lost.take().is_some(),
            another_server,
        })
    }

    /// The connection ended, or could not start. Plans the next try, unless the server refused the
    /// key or there is no network to try on.
    pub fn ended(&mut self, error: String) {
        self.connection = None;
        self.synced = false;
        // The core's own words for the server's answer (`protocol::connect`).
        let refused = error.contains("(HTTP 401)");
        if refused {
            self.retries.start_over();
        } else {
            self.retries.failed();
        }
        let since = self.lost.as_ref().map_or_else(Instant::now, |l| l.since);
        self.lost = Some(Lost {
            since,
            error,
            refused,
        });
    }

    /// Why and since when the server is out of reach: until a connection synchronizes, or the link
    /// is closed.
    pub fn lost(&self) -> Option<&Lost> {
        self.lost.as_ref()
    }

    /// Whether the server is out of reach, or refused the key, and no try is on its way.
    pub fn waits(&self) -> bool {
        self.connection.is_none() && self.lost.is_some()
    }

    /// When the next try is due. None while one is on its way, without a network, and once the
    /// server refused the key.
    pub fn next_try(&self) -> Option<Instant> {
        self.retries.planned.as_ref().map(|planned| planned.at)
    }

    /// Whether the machine slept since the next try was planned. That time does not count in
    /// [`Self::next_try`], which is later by as much: a client that finds it so tries at once
    /// ([`Self::hurry`]).
    pub fn slept(&self) -> bool {
        self.retries.slept()
    }

    /// How long to wait before the next try, told once: for a client that has a clock of its own.
    pub fn take_wait(&mut self) -> Option<Duration> {
        self.retries.take_wait()
    }

    /// The owner asks for a try, or the client or the machine comes back: a server out of reach, or
    /// that refused the key, is tried once, now, and the delays start over.
    pub fn hurry(&mut self) {
        self.retries.start_over();
        if self.waits() {
            self.retries.plan(Duration::ZERO);
        }
    }

    pub fn has_network(&self) -> bool {
        self.retries.network.is_some()
    }

    /// The machine's network, by a number that changes when it does; none when it has none, which
    /// stops the tries. A network that comes back tries at once, a refused key too. Returns whether
    /// this is news.
    pub fn set_network(&mut self, network: Option<i64>) -> bool {
        if std::mem::replace(&mut self.retries.network, network) == network {
            return false;
        }
        if network.is_none() {
            self.retries.planned = None;
        } else if self.waits() {
            self.hurry();
        }
        true
    }
}

/// Written by hand, so that the key is never a part of it.
impl fmt::Debug for ServerLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerLink")
            .field("address", &self.address)
            .field("environment", &self.environment)
            .field("synced", &self.synced)
            .finish_non_exhaustive()
    }
}
