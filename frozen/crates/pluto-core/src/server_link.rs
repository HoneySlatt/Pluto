//! A client's link to one server: its address, its key, the connection, and when a server that was
//! lost is tried again. The desktop and the phone each hold one.
//!
//! The link never waits by itself. It says when the next try is due ([`ServerLink::next_try`],
//! [`ServerLink::take_wait`]), and the client waits its own way, then calls [`ServerLink::open`]:
//! egui asks for a frame, Android sets a timer whose clock goes on while the phone sleeps.
//!
//! What starts or feeds a turn is kept until its receipt, and goes again by itself after a cut
//! (`deliveries.rs`). The client passes what it sends to [`ServerLink::send`], and calls
//! [`ServerLink::deliver`] once its state holds what the connection said.

use std::fmt;
use std::time::{Duration, Instant};

use serde_json::Value;
use zeroize::Zeroizing;

use crate::Repaint;
use crate::listing::Listing;
use crate::model::State;
use crate::protocol::{Action, Connection, Event, Route};
use deliveries::{Deliveries, feeds_a_turn};
use retries::Retries;

pub(crate) use deliveries::may_be_kept;
pub use deliveries::{ANOTHER_SERVER, REQUEST_ENDED, Sending, TOO_MANY};

mod deliveries;
#[cfg(test)]
mod list_server;
#[cfg(test)]
mod listing_tests;
mod retries;
#[cfg(test)]
mod sent_once_tests;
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
    deliveries: Deliveries,
    /// How the next connection asks for the list of threads.
    listing: Listing,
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

    /// Changes the server or its key. The connection there was and the try that waited end. What
    /// waited for a server is not kept for another: see [`Self::sending`].
    pub fn aim(&mut self, address: String, key: Option<Zeroizing<String>>) {
        self.close();
        if address.trim() != self.address.trim() {
            self.environment = None;
            self.forget_server();
        }
        self.address = address;
        self.key = key;
    }

    /// The client leaves its server for another, and forgets what it told: nothing that waited is
    /// sent any more.
    pub fn forget_server(&mut self) {
        self.deliveries = Deliveries::default();
        self.listing.held = None;
    }

    /// The client does without the threads that are over and the subagents that rest: servers that
    /// can leave them out of the list do.
    pub fn trim_list(&mut self) {
        self.listing.trimmed = true;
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
        let listing = self.listing.clone();
        let connection = Connection::open_listing(&self.address, key, repaint, listing)?;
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
        self.deliveries.cut();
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

    /// Sends `action` once the connection synchronized; false when it did not leave. What starts or
    /// feeds a turn is kept until its receipt: a cut does not lose it.
    pub fn send(&mut self, action: Action) -> bool {
        let Some(connection) = self.connection.as_ref().filter(|_| self.synced) else {
            return false;
        };
        if feeds_a_turn(&action) {
            return self.keep(action, false);
        }
        connection.send(action);
        true
    }

    /// The same for a step of a message, which goes on once its client has the answer: it is kept
    /// until its receipt too, be it no turn by itself (`thread.fork`). What the client sends to
    /// the same thread between that answer and the next [`Self::deliver`] is the rest of the
    /// message, and takes its place.
    pub fn send_kept(&mut self, action: Action) -> bool {
        self.keep(action, true)
    }

    fn keep(&mut self, action: Action, step: bool) -> bool {
        let Some(connection) = self.connection.as_ref().filter(|_| self.synced) else {
            return false;
        };
        let kept = self.deliveries.keep(action, step);
        self.deliveries.give(connection);
        kept
    }

    /// Sends again what has no receipt yet and may go now. Called each time `state` holds what
    /// [`Self::events`] brought. What will never go comes back as the failure of its route, for the
    /// client to handle like any other.
    ///
    /// The list that `state` holds then is the one that the next connection goes on from.
    pub fn deliver(&mut self, state: &State) -> Vec<Event> {
        self.listing.held = state.held_list();
        match self.connection.as_ref().filter(|_| self.synced) {
            Some(connection) => self.deliveries.give_by(connection, state),
            None => Vec::new(),
        }
    }

    /// How far what answers to `route` is; None once it has its receipt, or when the link does not
    /// keep it. It is asked after each cut and each [`Self::aim`], of what the client holds until
    /// then: what the link lost comes back to its owner.
    pub fn sending(&self, route: &Route) -> Option<Sending> {
        self.deliveries.sending(route)
    }

    /// What waits, oldest first: the routes where [`Self::sending`] says [`Sending::Waits`].
    pub fn waiting(&self) -> impl Iterator<Item = &Route> {
        self.deliveries.waiting()
    }

    /// The owner takes back what answers to `route`: it goes no more, and no answer to it is told.
    /// The server may have it all the same, when a try of it left. False when nothing waits there.
    /// What stayed behind it goes at the next [`Self::deliver`].
    pub fn take_back(&mut self, route: &Route) -> bool {
        self.deliveries.take_back(route)
    }

    /// Asks an open connection for an answer within seconds: it may have died without a word.
    pub fn ping(&self) {
        if let Some(connection) = &self.connection {
            connection.send(Action::Ping);
        }
    }

    /// What the connection said since the last call. An older one is no longer heard. The caller
    /// passes on to the link what concerns it: [`Self::config`] and [`Self::ended`], then
    /// [`Self::deliver`]. A receipt that is late is not told: what it is of waits, or goes again.
    pub fn events(&mut self) -> Vec<Event> {
        let Some(connection) = &self.connection else {
            return Vec::new();
        };
        let events = connection.events.try_iter();
        events
            .filter_map(|event| self.deliveries.heard(event))
            .collect()
    }

    /// Reads an item of the server's configuration. The connection's first snapshot synchronizes
    /// it, which is told once.
    pub fn config(&mut self, item: &Value) -> Option<Synced> {
        if self.synced || self.connection.is_none() || item["type"] != "snapshot" {
            return None;
        }
        self.synced = true;
        self.retries.reached();
        // What the client holds is out of date, until it says otherwise.
        let held = self.listing.held.take();
        self.listing.held = held.filter(|held| held.origin.holds(&item["config"]));
        let told = item["config"]["environment"]["environmentId"].as_str();
        let told = told.filter(|id| !id.trim().is_empty());
        let both = told.zip(self.environment());
        let another_server = both.is_some_and(|(told, before)| told != before);
        // A server too old to tell its id leaves the last one told.
        if let Some(id) = told {
            self.environment = Some(id.to_owned());
        }
        if another_server {
            self.deliveries.moved();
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
        self.deliveries.cut();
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
            .field("trimmed", &self.listing.trimmed)
            .finish_non_exhaustive()
    }
}
