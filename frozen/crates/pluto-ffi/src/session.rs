//! The phone's session with a Pluto server: the core's link to it, the state
//! its events fill, one-shot replies by key, the scheduled tasks stream, and
//! the connection's health. A session lost after it was established
//! reconnects by itself (`retries.rs`); after three tries it shows "Can't
//! reach the server" with Retry, while the tries go on. A remembered server
//! that does not answer at launch shows "Can't reach your server", and is
//! tried again the same way. A refused token ends the tries.
//!
//! Commands only go out once the server synchronized; a reconnected session
//! follows the open thread and the scheduled tasks again. A message cut
//! before its receipt waits in the link, which sends it again
//! (`ServerLink::deliver`); one the server refused comes back to its
//! composer. Temporary chats the phone opened are deleted once it leaves
//! them (`chat_mode.rs`'s sweep).
//!
//! The connection's events arrive on a pump thread, which applies them under
//! the hub's lock and tells the interface something changed.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use pluto_core::chat_files::ChatFiles;
use pluto_core::model::{Project, State, Thread};
use pluto_core::protocol::{Action, Event, Route};
use pluto_core::server_link::{Sending, ServerLink, TOO_MANY};
use pluto_core::spaces::{Space, space_of};
use pluto_core::timeline::Expansion;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::Hub;
use crate::attachments::Attached;
use crate::prefs::Prefs;

#[cfg(test)]
pub(crate) mod fake_server;
mod last_place;
#[cfg(test)]
mod light_list;
pub mod older;
mod pairing;
mod retries;
#[cfg(test)]
mod sent_once;

pub const NOT_CONNECTED: &str = "Not connected to the server: nothing was sent.";
const TAKEN_BACK: &str = "Back in the composer. It may have reached the server already: check the conversation before you send it again.";
/// On the connection screen, above "Where do I get a token?". A token lasts
/// 30 days, unless `auth session issue` was given another `--ttl`.
const TOKEN_REFUSED: &str = "The server refused this token: it is incomplete, expired or revoked. Get a new one on the computer, then paste it here.";

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Net {
    /// No session yet: the connection screen, with the last failure.
    Disconnected {
        error: Option<String>,
        /// The server refused the token: only another one helps.
        refused: bool,
    },
    /// The first connection of this server is on its way.
    Connecting,
    Connected,
    /// Lost after it was established: this attempt is on its way, or about
    /// to be.
    Reconnecting {
        attempt: u8,
    },
    /// The first attempts failed, or the phone has no network. The tries go
    /// on by themselves (`retries.rs`); Retry tries at once.
    Offline,
    /// Just reconnected; the bar says so for a moment.
    Back,
    /// A remembered server did not answer at launch; it is tried again like
    /// a lost one.
    Unreachable,
}

impl Net {
    /// Whether the session's data is on screen (as opposed to the
    /// connection screens).
    pub fn in_session(&self) -> bool {
        matches!(
            self,
            Net::Connected | Net::Reconnecting { .. } | Net::Offline | Net::Back
        )
    }

    /// Whether commands can go out: Send, Stop and the request cards wait
    /// for the server otherwise.
    pub fn online(&self) -> bool {
        matches!(self, Net::Connected | Net::Back)
    }
}

/// An image the server serves, by key (`favicon:{project}`,
/// `attachment:{id}`).
#[derive(Clone)]
pub enum Asset {
    /// Asked for, or found missing for this session.
    Pending,
    Missing,
    /// Raster bytes (an SVG arrives rendered as PNG).
    Ready(Arc<Vec<u8>>),
    /// A remote image the rule for what loads without a tap refused
    /// (ADR-0022); a tap may still load it.
    Refused,
    /// The last try failed then: the next one waits a little (the screens
    /// ask on every frame they show it).
    Failed(std::time::Instant),
}

/// How long a failed image waits before it is asked for again.
const ASSET_RETRY: Duration = Duration::from_secs(20);

pub struct Session {
    pub state: State,
    pub net: Net,
    /// The server, its token, the connection and when a lost one is tried again.
    pub link: ServerLink,
    /// The connection that reached the server at least once.
    established: bool,
    /// A launch from the remembered server: `Some(true)` once it was
    /// unreachable, so a retry stays on that page.
    pub launch: Option<bool>,
    /// The Chat space (else Code).
    pub chat: bool,
    pub selected: Option<String>,
    pub expansion: Expansion,
    /// The shell's first snapshot arrived.
    pub listed: bool,
    /// One-shot replies by request key.
    pub replies: HashMap<String, Result<Value, String>>,
    /// Requests and tracked commands (`command:{id}`) still waiting for
    /// their reply.
    pending: HashSet<String>,
    /// The messages without their receipt yet, oldest first.
    sends: Vec<Sent>,
    /// Messages waiting for their images to be stored
    /// (`persist:{message id}`), with their key in `sends`.
    persisting: HashMap<String, (Held, String)>,
    /// Settings changed here, before the change, until the server answers.
    setting_backups: HashMap<String, Value>,
    /// Each composer's attachments (`attachments.rs`).
    pub attachments: HashMap<String, Vec<Attached>>,
    /// Texts given back to their composer (by composer key).
    pub unsent: HashMap<String, Vec<String>>,
    /// What was typed and chosen in the agents' requests (`asks.rs`).
    pub asks: crate::asks::Asks,
    /// The memories and instructions, and those that could not be saved
    /// (`memory.rs`).
    pub personalization: crate::memory::Personalization,
    /// The removal of a project that its sheet asks about (`remove_project_view`).
    pub removal: Option<Value>,
    /// The agents whose usage access is being saved (`usage_access.rs`), each
    /// with its settings as sent.
    pub usage_answers: HashMap<String, Value>,
    /// The scheduled tasks (`scheduledTasks.subscribe`), once listed.
    pub tasks: Option<Result<Vec<Value>, String>>,
    tasks_streaming: bool,
    pub prefs: Prefs,
    /// Thread events for the phone's notifications (`notices.rs`).
    pub notices: crate::notices::Notices,
    /// A short message at the top of the screen, with its serial.
    pub toast: Option<(String, u64)>,
    serial: u64,
    /// The open thread to follow again once the shell lists it.
    resubscribe: Option<String>,
    /// The last visit sent (`thread.visit`), by thread and time.
    pub visited: Option<(String, String)>,
    /// Why the last connection failed, for the unreachable screen.
    pub last_error: Option<String>,
    /// Why the open thread could not be followed, by thread id.
    pub thread_error: Option<(String, String)>,
    pub assets: HashMap<String, Asset>,
    /// The images Codex generated for a thread (`generatedImages.list`),
    /// placed in its timeline like the desktop's local scan.
    pub generated: HashMap<String, Vec<pluto_core::generated_images::GeneratedImage>>,
    /// Temporary chats opened here, and those already sent `thread.delete`
    /// on this connection.
    temporary: HashSet<String>,
    deleted: HashSet<String>,
    /// What was asked of the threads that the list leaves out.
    older: older::Older,
    last_place: last_place::LastPlace,
}

impl Session {
    pub fn new(prefs: Prefs) -> Self {
        // The temporary chats this phone left before it closed, still to
        // delete.
        let temporary = prefs
            .get("temporaryChats")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        Self {
            state: State::default(),
            net: Net::Disconnected {
                error: None,
                refused: false,
            },
            link: light_link(),
            established: false,
            launch: None,
            chat: true,
            selected: None,
            expansion: Expansion::default(),
            listed: false,
            replies: HashMap::new(),
            pending: HashSet::new(),
            sends: Vec::new(),
            persisting: HashMap::new(),
            attachments: HashMap::new(),
            setting_backups: HashMap::new(),
            unsent: HashMap::new(),
            asks: Default::default(),
            personalization: Default::default(),
            removal: None,
            usage_answers: HashMap::new(),
            tasks: None,
            tasks_streaming: false,
            prefs,
            notices: crate::notices::Notices::load(None),
            toast: None,
            serial: 0,
            resubscribe: None,
            last_error: None,
            visited: None,
            thread_error: None,
            assets: HashMap::new(),
            generated: HashMap::new(),
            temporary,
            deleted: HashSet::new(),
            older: older::Older::default(),
            last_place: Default::default(),
        }
    }

    pub fn scratch_root(&self) -> Option<&str> {
        self.state.config["scratchWorkspaceRoot"].as_str()
    }

    pub fn project_space(&self, project: &Project) -> Space {
        space_of(self.scratch_root(), &project.workspace_root)
    }

    pub fn space(&self, thread: &Thread) -> Space {
        self.state
            .project(&thread.project_id)
            .map(|p| self.project_space(p))
            .unwrap_or(Space::Code)
    }

    /// The hidden project of `space` (the chat space or temporary chats).
    pub fn space_project(&self, space: Space) -> Option<&Project> {
        self.state
            .projects
            .iter()
            .find(|p| self.project_space(p) == space)
    }

    /// The code projects a thread can start in, by title: those archived are offered nowhere.
    pub fn code_projects(&self) -> Vec<&Project> {
        let mut projects: Vec<&Project> = self
            .state
            .projects
            .iter()
            .filter(|p| p.archived_at.is_none() && self.project_space(p) == Space::Code)
            .collect();
        projects.sort_by_key(|p| p.title.to_lowercase());
        projects
    }

    /// The threads a space lists, the latest first; temporary chats and
    /// subagents are listed nowhere. Side chats and workflow steps are,
    /// unlike on the desktop (`Thread::is_listed`): the phone has no other
    /// place for them.
    ///
    /// A server that can leave some out does (`older.rs`).
    pub fn listed(&self, chat: bool) -> Vec<Arc<Thread>> {
        let mut threads: Vec<_> = self
            .state
            .threads
            .iter()
            .filter(|t| t.archived_at.is_none() && !t.is_subagent())
            .filter(|t| {
                let space = self.space(t);
                space != Space::Temporary && space.is_chat() == chat
            })
            .cloned()
            .collect();
        threads.sort_by(|a, b| last_activity(b).cmp(last_activity(a)));
        threads
    }

    pub fn thread(&self, id: &str) -> Option<Arc<Thread>> {
        self.state.threads.iter().find(|t| t.id == id).cloned()
    }

    pub fn providers(&self) -> &[Value] {
        self.state.config["providers"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn settings(&self) -> &Value {
        &self.state.config["settings"]
    }

    /// The host and port the session talks to, for the status lines.
    pub fn host(&self) -> String {
        url_host(self.link.address())
    }

    pub fn show_toast(&mut self, text: impl Into<String>) {
        self.serial += 1;
        self.toast = Some((text.into(), self.serial));
    }

    /// Whether the request `key` (or `command:{id}`) still waits.
    pub fn waiting(&self, key: &str) -> bool {
        self.pending.contains(key)
    }

    /// The subagent or the side chat below `parent` that waits on the user
    /// (`refresh_subagent_requests`'s walk, from the child up).
    pub fn pending_subagent(&self, parent: &str) -> Option<Arc<Thread>> {
        self.state
            .threads
            .iter()
            .filter(|t| t.asks_parent())
            .find(|child| self.is_below(&child.id, parent))
            .cloned()
    }

    /// Whether the thread `id` is a subagent or a side chat of `parent`, or
    /// of one of those.
    fn is_below(&self, id: &str, parent: &str) -> bool {
        let mut seen = Vec::new();
        let mut current = id.to_owned();
        loop {
            let above = self
                .thread(&current)
                .filter(|t| t.is_subagent() || t.is_side_chat())
                .and_then(|t| t.lineage.parent_thread_id.clone());
            let Some(above) = above.filter(|above| !seen.contains(above)) else {
                return false;
            };
            if above == parent {
                return true;
            }
            seen.push(std::mem::replace(&mut current, above));
        }
    }

    /// Keeps the temporary chats still to delete in the phone's settings,
    /// so a chat left when the app was killed goes on the next connection.
    fn keep_temporary(&mut self) {
        let mut ids: Vec<&String> = self.temporary.iter().collect();
        ids.sort();
        let ids: Vec<&String> = ids.into_iter().rev().take(50).collect();
        let value = json!(ids);
        if *self.prefs.get("temporaryChats") != value {
            self.prefs.set("temporaryChats", value);
        }
    }

    /// Whether the thread is a temporary chat to delete once left. Its
    /// subagents and side chats are not: the server deletes them with it.
    pub fn is_temporary(&self, id: &str) -> bool {
        self.thread(id).is_some_and(|t| {
            self.space(&t) == Space::Temporary && !t.is_subagent() && !t.is_side_chat()
        })
    }

    /// Where the answer to the message `key` of `sends` comes: that of its
    /// images while they are stored.
    fn route_of(&self, key: &str) -> Route {
        let mut persisting = self.persisting.iter();
        if let Some((images, _)) = persisting.find(|(_, (_, sends_key))| sends_key == key) {
            return Route::Rpc(images.clone());
        }
        if key.starts_with("launch:") {
            Route::Rpc(key.to_owned())
        } else {
            Route::Command(key.to_owned())
        }
    }

    fn take_send(&mut self, key: &str) -> Option<Sent> {
        let at = self.sends.iter().position(|sent| sent.key == key)?;
        Some(self.sends.remove(at))
    }

    /// Hands back to their composers the messages that the link does not
    /// keep: those written for the server it left. Whether there was one.
    fn give_back_lost(&mut self) -> bool {
        let keys = self.sends.iter().map(|sent| sent.key.clone());
        let lost = keys.filter(|key| self.link.sending(&self.route_of(key)).is_none());
        let lost: Vec<String> = lost.collect();
        for key in &lost {
            self.persisting.retain(|_, (_, sends_key)| sends_key != key);
            if let Some(sent) = self.take_send(key) {
                self.give_back(sent);
            }
        }
        !lost.is_empty()
    }

    /// The messages without their receipt that belong in the conversation
    /// of `thread`, which may not show them yet, oldest first; and whether
    /// they wait for the server.
    pub fn sending(&self, thread: &str) -> impl Iterator<Item = (&Sent, bool)> {
        let launch = format!("launch:{thread}");
        let detail = self.state.detail.as_ref().filter(|d| d.id() == thread);
        let arrived = move |sent: &Sent| {
            detail.is_some_and(|detail| {
                let mut messages = detail.messages.iter();
                let mut items = detail.turn_items.iter();
                messages.any(|message| message["id"] == sent.message.as_str())
                    || items.any(|item| item.str("messageId") == Some(sent.message.as_str()))
            })
        };
        let of_thread = move |sent: &&Sent| sent.composer == thread || sent.key == launch;
        let sends = self.sends.iter().filter(of_thread);
        sends.filter(move |sent| !arrived(sent)).map(|sent| {
            let sending = self.link.sending(&self.route_of(&sent.key));
            (sent, sending == Some(Sending::Waits))
        })
    }

    /// The owner takes back the message `key`: it goes no more, and its text
    /// and attachments are in its composer again. False when it has its
    /// receipt already.
    pub fn take_back(&mut self, hub: &Arc<Hub>, key: &str) -> bool {
        let route = self.route_of(key);
        if !self.link.take_back(&route) {
            return false;
        }
        self.persisting.retain(|images, (_, sends_key)| {
            let goes = sends_key != key;
            if !goes {
                self.pending.remove(images);
            }
            goes
        });
        self.pending.remove(key);
        if let Some(sent) = self.take_send(key) {
            self.give_back(sent);
        }
        self.leave_unmade_thread(key);
        self.show_toast(TAKEN_BACK);
        // What stayed behind it may go now.
        self.deliver(hub);
        true
    }

    /// The screen of a thread that will not exist, by its `launch:` key,
    /// goes home.
    fn leave_unmade_thread(&mut self, key: &str) {
        let thread = key.strip_prefix("launch:");
        if thread.is_some() && self.selected.as_deref() == thread {
            self.selected = None;
            let selected = self.state.select(None);
            self.send(selected);
            self.resubscribe = None;
        }
    }

    /// A message the server did not take: its text and attachments go back
    /// to its composer.
    fn give_back(&mut self, sent: Sent) {
        let Sent {
            composer,
            text,
            attachments,
            ..
        } = sent;
        // Added to what the composer holds since.
        if !attachments.is_empty() {
            self.attachments
                .entry(composer.clone())
                .or_default()
                .extend(attachments);
        }
        if !text.trim().is_empty() {
            self.unsent.entry(composer).or_default().push(text);
        }
    }

    /// Sends `action` once the server synchronized; false without a
    /// synchronized connection.
    pub fn send(&mut self, action: Action) -> bool {
        self.link.send(action)
    }

    /// Why [`Self::send`] sent nothing: the server is out of reach, or it is
    /// there and leaves too many messages without an answer.
    pub fn not_sent(&self) -> &'static str {
        if self.link.synced() {
            TOO_MANY
        } else {
            NOT_CONNECTED
        }
    }

    /// Loads the open thread's earlier turns above.
    pub fn load_earlier(&mut self, thread_id: &str) {
        let cursor = self.state.begin_history_load(thread_id);
        if let (Some(cursor), Some(connection)) = (cursor, self.link.connection())
            && self.link.synced()
        {
            connection.load_history(thread_id, &cursor, None);
        }
    }

    /// Connects to `server` with `token`; a launch from remembered
    /// credentials shows the unreachable page when it fails.
    pub fn connect(
        &mut self,
        hub: &Arc<Hub>,
        server: String,
        token: Zeroizing<String>,
        remembered: bool,
    ) {
        self.link.aim(server, Some(token));
        self.established = false;
        self.launch = remembered.then_some(false);
        self.net = Net::Connecting;
        self.open(hub, remembered);
    }

    /// Opens a connection with the session's credentials.
    fn open(&mut self, hub: &Arc<Hub>, remembered: bool) {
        let (wake, woken) = mpsc::channel::<()>();
        let repaint = pluto_core::Repaint::new(move |_| {
            let _ = wake.send(());
        });
        let opened = self.link.open(repaint);
        // One may have been open: the app connects each time its screen is
        // created, while its service keeps the session.
        self.settle();
        if let Err(error) = opened {
            self.failed(error, remembered);
            return;
        }
        let generation = self.link.generation();
        // A reconnected session follows the open thread again once the shell
        // lists it (commands sent before the server synchronized would end
        // the connection).
        self.resubscribe = self.selected.clone();
        let hub = Arc::downgrade(hub);
        std::thread::Builder::new()
            .name("pluto-session".into())
            .spawn(move || pump(hub, woken, generation, remembered))
            .ok();
    }

    /// Applies the connection's waiting events; true once it ended.
    fn drain(&mut self, hub: &Arc<Hub>, remembered: bool) -> bool {
        for event in self.link.events() {
            if let Event::Disconnected(error) = event {
                self.failed(error, remembered);
                return true;
            }
            self.apply(hub, event);
        }
        self.deliver(hub);
        false
    }

    /// Sends what may go now, and handles what never will.
    fn deliver(&mut self, hub: &Arc<Hub>) {
        for event in self.link.deliver(&self.state) {
            self.apply(hub, event);
        }
    }

    /// Whether the link sends again what the request or tracked command
    /// `key` of `pending` waits for.
    fn goes_again(&self, key: &str) -> bool {
        let route = match key.strip_prefix("command:") {
            Some(id) => Route::Command(id.to_owned()),
            None if key.starts_with("launch:") => self.route_of(key),
            None => Route::Rpc(key.to_owned()),
        };
        self.link.sending(&route).is_some()
    }

    /// The connection is gone: what still waited will not hear back from it,
    /// and the next one tells what happened meanwhile. What the link sends
    /// again goes on waiting.
    fn settle(&mut self) {
        if self.give_back_lost() {
            self.show_toast(
                "The connection dropped while sending: your message is back in the composer. Check the thread before sending it again.",
            );
        }
        crate::memory::lost(self);
        for key in std::mem::take(&mut self.pending) {
            if ChatFiles::asked(&key) {
                continue;
            }
            if self.goes_again(&key) {
                self.pending.insert(key);
                continue;
            }
            let error = crate::asks::dropped(&key);
            if !self.usage_access_saved(&key, Some(error)) {
                self.replies.insert(key, Err(error.to_owned()));
            }
        }
        self.older.cut();
        self.notices.lost();
    }

    /// The connection ended or never started.
    fn failed(&mut self, error: String, remembered: bool) {
        self.last_error = Some(error.clone());
        self.link.ended(error.clone());
        self.settle();
        let refused = self.link.lost().is_some_and(|lost| lost.refused);
        if refused && (self.established || remembered) {
            let on = self.prefs.flag(crate::notices::PREF);
            self.notices.signed_out(on);
        }
        if refused || !(self.established || remembered) {
            self.link.close();
            let error = if refused { TOKEN_REFUSED.into() } else { error };
            self.net = Net::Disconnected {
                error: Some(error),
                refused,
            };
            return;
        }
        self.lost();
    }

    /// Leaves the server for the connection screen.
    pub fn disconnect(&mut self) {
        self.forget_place();
        // The link itself stays, aimed at nothing: its generation keeps
        // counting, so that a late event of the old connection stays out, and
        // the phone's network stays the one it was.
        let mut link = std::mem::take(&mut self.link);
        link.aim(String::new(), None);
        let none = crate::notices::Notices::load(None);
        let mut notices = std::mem::replace(&mut self.notices, none);
        notices.forget();
        *self = Session::new(self.prefs.clone());
        self.link = link;
        self.notices = notices;
    }

    fn apply(&mut self, hub: &Arc<Hub>, event: Event) {
        match event {
            Event::Data(Route::Config, value) => {
                self.last_error = None;
                self.state.config_event(&value);
                self.link.config(&value);
                if self.link.synced() && !self.net.online() {
                    let back = self.established;
                    self.net = if back { Net::Back } else { Net::Connected };
                    self.established = true;
                    // A new connection deletes again what the last one may
                    // not have.
                    self.deleted.clear();
                    // The tasks the last connection followed.
                    if self.tasks_streaming {
                        self.send(Action::Stream {
                            key: "scheduled-tasks".into(),
                            method: "scheduledTasks.subscribe",
                            payload: json!({}),
                        });
                    }
                    self.open_last_place();
                    if back {
                        // "Reconnected" stays for a moment, then the bar
                        // leaves.
                        Hub::later(hub, Duration::from_millis(1400), |app, _| {
                            if app.session.net == Net::Back {
                                app.session.net = Net::Connected;
                            }
                        });
                    }
                }
            }
            Event::Data(Route::Shell, value) => {
                match self.state.shell(&value) {
                    Ok(()) => self.listed = true,
                    Err(error) => self.show_toast(error),
                }
                let on = self.prefs.flag(crate::notices::PREF);
                let whole = State::lists_all(&value);
                self.notices
                    .scan(&self.state.threads, self.link.environment(), on, whole);
                self.forget_ended_secrets();
                self.threads_came();
                self.list_changed(value["kind"] == "snapshot" && whole);
                self.confirm_last_place();
            }
            Event::Data(Route::Thread(id), value) => {
                if let Err(error) = self.state.thread(&id, &value) {
                    self.show_toast(error);
                }
                self.forget_ended_secrets();
            }
            Event::Data(
                Route::History {
                    thread_id,
                    cursor,
                    complete,
                },
                value,
            ) => {
                if let Err(error) = self
                    .state
                    .history_page(&thread_id, &cursor, &value, complete)
                {
                    self.state.history_failed(&thread_id, &cursor, error);
                }
            }
            Event::Failed(
                Route::History {
                    thread_id, cursor, ..
                },
                message,
            ) => {
                self.state.history_failed(&thread_id, &cursor, message);
            }
            // A new thread can be asked for before the server created it:
            // it is followed again once the shell lists it.
            Event::Failed(Route::Thread(id), message)
                if self.selected.as_deref() == Some(id.as_str()) =>
            {
                // One that opened by itself may be gone: the list says it.
                if !self.is_opening(&id) {
                    self.thread_error = Some((id.clone(), message));
                }
                self.resubscribe = Some(id);
            }
            Event::Data(Route::Rpc(key), value) if key.starts_with("asset:") => {
                self.fetch_asset(hub, &key["asset:".len()..], &value);
            }
            Event::Failed(Route::Rpc(key), _) if key.starts_with("asset:") => {
                // A failure is tried again a little later.
                self.assets.insert(
                    key["asset:".len()..].to_owned(),
                    Asset::Failed(std::time::Instant::now()),
                );
            }
            Event::Data(Route::Rpc(key), value) if key.starts_with("file-upload:") => {
                self.pending.remove(&key);
                self.upload_target(hub, &key, Ok(value));
            }
            Event::Failed(Route::Rpc(key), message) if key.starts_with("file-upload:") => {
                self.pending.remove(&key);
                self.upload_target(hub, &key, Err(message));
            }
            Event::Data(Route::Rpc(key), value) => self.rpc_result(key, Ok(value)),
            Event::Failed(Route::Rpc(key), message) => self.rpc_result(key, Err(message)),
            Event::Data(Route::Command(id), value) => {
                self.take_send(&id);
                let key = format!("command:{id}");
                if self.pending.remove(&key) {
                    self.replies.insert(key, Ok(value));
                }
            }
            Event::Failed(Route::Command(id), message) => {
                let key = format!("command:{id}");
                // A tracked command shows its failure where it was asked.
                if self.pending.remove(&key) {
                    self.replies.insert(key, Err(message));
                } else if let Some(sent) = self.take_send(&id) {
                    self.give_back(sent);
                    self.show_toast(format!(
                        "Message not sent: {} Your text is back in the composer.",
                        sentence(&message)
                    ));
                } else {
                    self.show_toast(message);
                }
            }
            Event::Failed(_, message) => self.show_toast(message),
            // The phone shows no slow-request notice.
            Event::Data(..) | Event::Disconnected(_) | Event::Slow(_) => {}
        }
    }

    /// The list has threads it had not: the open one is followed again if it
    /// is there, and the temporary chats left are deleted.
    fn threads_came(&mut self) {
        if let Some(id) = self.resubscribe.clone()
            && self.thread(&id).is_some()
        {
            self.resubscribe = None;
            self.thread_error = None;
            self.send(Action::Select(Some(id)));
        }
        if let Some(id) = self.selected.clone()
            && self.is_temporary(&id)
        {
            self.temporary.insert(id);
            self.keep_temporary();
        }
        self.sweep_temporary();
    }

    /// What was typed for a secret goes as soon as the server says that its
    /// request ended.
    fn forget_ended_secrets(&mut self) {
        let open = self.state.detail.as_deref();
        self.asks.forget_ended(open, &self.state.threads);
    }

    /// A project's favicon (`favicon.rs`): `assets.createUrl` with a
    /// `project-favicon` resource, once per project.
    pub fn favicon(&mut self, project_id: &str) -> Option<Arc<Vec<u8>>> {
        let project = self.state.project(project_id)?.clone();
        if project.project_icon.is_some() {
            return None;
        }
        let mut resource = json!({"_tag": "project-favicon", "cwd": project.workspace_root});
        if let Some(path) = &project.favicon_path {
            resource["path"] = json!(path);
        }
        self.asset(&format!("favicon:{}", project.id), resource)
    }

    /// A message's image attachment (`attachments.rs`).
    pub fn attachment(&mut self, id: &str) -> Option<Arc<Vec<u8>>> {
        self.asset(
            &format!("attachment:{id}"),
            json!({"_tag": "attachment", "attachmentId": id}),
        )
    }

    /// An image Codex generated for `thread`, by its path on the server's
    /// host (`media-file`).
    pub fn generated_image(&mut self, thread: &str, path: &str) -> Option<Arc<Vec<u8>>> {
        self.asset(
            &format!("generated:{path}"),
            json!({"_tag": "media-file", "threadId": thread, "path": path}),
        )
    }

    /// Asks again for the images Codex generated for `thread`, when it ran
    /// with Codex (the server lists them; an older one has no such list).
    pub fn watch_generated(&mut self, thread: &str) {
        let codex = self.state.detail.as_ref().is_some_and(|d| {
            d.id() == thread
                && d.provider_threads
                    .iter()
                    .any(|t| t["driver"] == "codex" && t["appThreadId"] == thread)
        });
        let key = format!("generated:{thread}");
        if !codex || !self.net.online() || self.waiting(&key) {
            return;
        }
        self.request(key, "generatedImages.list", json!({"threadId": thread}));
    }

    /// An image already loaded under `key`.
    pub fn ready_asset(&self, key: &str) -> Option<Arc<Vec<u8>>> {
        match self.assets.get(key) {
            Some(Asset::Ready(bytes)) => Some(bytes.clone()),
            _ => None,
        }
    }

    /// Whether the rule for what loads without a tap refused `key`.
    pub fn refused_asset(&self, key: &str) -> bool {
        matches!(self.assets.get(key), Some(Asset::Refused))
    }

    /// Marks `key` as on its way; false when it already is (or failed
    /// moments ago). A refused image starts again: only a tap asks for it.
    pub fn start_asset(&mut self, key: &str) -> bool {
        match self.assets.get(key) {
            Some(Asset::Failed(at)) if at.elapsed() >= ASSET_RETRY => {}
            Some(Asset::Refused) => {}
            Some(_) => return false,
            None => {}
        }
        self.assets.insert(key.to_owned(), Asset::Pending);
        true
    }

    /// A download started with `start_asset` finished.
    pub fn finish_asset(
        &mut self,
        key: String,
        image: Result<Vec<u8>, pluto_core::http::GetError>,
    ) {
        let asset = match image {
            Ok(bytes) => Asset::Ready(Arc::new(bytes)),
            Err(pluto_core::http::GetError::Refused) => Asset::Refused,
            Err(pluto_core::http::GetError::Failed) => Asset::Failed(std::time::Instant::now()),
        };
        self.assets.insert(key, asset);
    }

    /// An image the server serves (`assets.createUrl`), asked for once.
    fn asset(&mut self, key: &str, resource: Value) -> Option<Arc<Vec<u8>>> {
        match self.assets.get(key) {
            Some(Asset::Ready(bytes)) => return Some(bytes.clone()),
            Some(Asset::Failed(at)) if at.elapsed() >= ASSET_RETRY => {}
            Some(_) => return None,
            None => {}
        }
        if !self.net.online() {
            return None;
        }
        self.assets.insert(key.to_owned(), Asset::Pending);
        self.send(Action::Request {
            key: format!("asset:{key}"),
            method: "assets.createUrl",
            payload: json!({"resource": resource}),
        });
        None
    }

    fn fetch_asset(&mut self, hub: &Arc<Hub>, key: &str, reply: &Value) {
        // Only from the server itself: an absolute URL elsewhere is refused.
        let url = reply["relativeUrl"].as_str().and_then(|relative| {
            let base = url::Url::parse(self.link.address().trim()).ok()?;
            base.join(relative)
                .ok()
                .filter(|url| url.origin() == base.origin())
        });
        // The server's marker for a project without a favicon keeps the
        // monogram for the session.
        let Some(url) = url.filter(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back())
                .is_some_and(|name| name != "project-favicon-missing")
        }) else {
            self.assets.insert(key.to_owned(), Asset::Missing);
            return;
        };
        let (key, generation) = (key.to_owned(), self.link.generation());
        let hub = Arc::downgrade(hub);
        std::thread::spawn(move || {
            let image = pluto_core::http::get(&url).and_then(|bytes| crate::images::raster(&bytes));
            let Some(hub) = hub.upgrade() else {
                return;
            };
            hub.update(|app, _| {
                // An image of an older connection or server stays out.
                if app.session.link.generation() != generation {
                    return;
                }
                match image {
                    Some(bytes) => {
                        app.session
                            .assets
                            .insert(key, Asset::Ready(Arc::new(bytes)));
                    }
                    // A failed download is tried again a little later.
                    None => {
                        app.session
                            .assets
                            .insert(key, Asset::Failed(std::time::Instant::now()));
                    }
                }
            });
        });
    }

    /// Sends a command whose failure shows as a toast.
    pub fn dispatch(&mut self, command: Value) -> bool {
        let sent = self.send(Action::Dispatch(command));
        if !sent {
            self.show_toast(self.not_sent());
        }
        sent
    }

    /// Sends a command whose reply lands in `replies` under
    /// `command:{id}`; returns that key.
    pub fn dispatch_tracked(&mut self, command: Value) -> String {
        let key = format!(
            "command:{}",
            command["commandId"].as_str().unwrap_or_default()
        );
        self.replies.remove(&key);
        self.pending.insert(key.clone());
        if !self.send(Action::Dispatch(command)) {
            self.pending.remove(&key);
            self.replies
                .insert(key.clone(), Err(self.not_sent().into()));
        }
        key
    }

    /// Sends a message from `composer`: refused, it comes back there.
    pub fn send_message(&mut self, mut command: Value, composer: String, text: String) -> bool {
        let id = command["commandId"].as_str().unwrap_or_default().to_owned();
        self.sends.push(Sent {
            key: id.clone(),
            message: text_of(&command["messageId"]),
            attachments: self.attachments.remove(&composer).unwrap_or_default(),
            composer: composer.clone(),
            text,
        });
        let uploads = take_uploads(&mut command["attachments"]);
        let sent = if uploads.is_empty() {
            self.dispatch(command)
        } else {
            self.persist(Held::Message(command), uploads, id.clone())
        };
        if !sent && let Some(sent) = self.take_send(&id) {
            self.attachments.insert(composer, sent.attachments);
        }
        sent
    }

    /// Starts a thread from `composer`'s draft (`orchestration.launchThread`):
    /// refused, the text comes back there.
    pub fn launch(
        &mut self,
        thread_id: &str,
        input: Value,
        composer: String,
        text: String,
    ) -> bool {
        let key = format!("launch:{thread_id}");
        self.sends.push(Sent {
            key: key.clone(),
            message: text_of(&input["initialMessage"]["messageId"]),
            attachments: self.attachments.remove(&composer).unwrap_or_default(),
            composer: composer.clone(),
            text,
        });
        let mut input = input;
        let uploads = take_uploads(&mut input["initialMessage"]["attachments"]);
        let refused = if uploads.is_empty() {
            self.request(key.clone(), "orchestration.launchThread", input);
            self.replies.contains_key(&key)
        } else {
            !self.persist(
                Held::Launch(thread_id.to_owned(), input),
                uploads,
                key.clone(),
            )
        };
        if refused && let Some(sent) = self.take_send(&key) {
            self.attachments.insert(composer, sent.attachments);
        }
        !refused
    }

    /// Stores a message's images (`assets.persistChatAttachments`, as
    /// `startThreadTurn` does) before the message goes with what the server
    /// kept: a message cannot carry them inline. False when it could not ask.
    fn persist(&mut self, held: Held, uploads: Vec<Value>, sends_key: String) -> bool {
        let (thread, message) = match &held {
            Held::Message(command) => (command["threadId"].clone(), command["messageId"].clone()),
            Held::Launch(thread, input) => {
                (json!(thread), input["initialMessage"]["messageId"].clone())
            }
        };
        let key = format!("persist:{}", message.as_str().unwrap_or_default());
        self.request(
            key.clone(),
            "assets.persistChatAttachments",
            json!({"threadId": thread, "messageId": message, "attachments": uploads}),
        );
        if self.replies.remove(&key).is_some() {
            self.show_toast(self.not_sent());
            return false;
        }
        // The new thread's screen waits on its launch meanwhile.
        if let Held::Launch(thread, _) = &held {
            self.pending.insert(format!("launch:{thread}"));
        }
        self.persisting.insert(key, (held, sends_key));
        true
    }

    /// The images were stored (or refused): the message goes on with them.
    fn persisted(&mut self, held: Held, sends_key: String, result: Result<Value, String>) {
        let stored =
            result.map(|value| value["attachments"].as_array().cloned().unwrap_or_default());
        match (held, stored) {
            (Held::Message(mut command), Ok(stored)) => {
                add_attachments(&mut command["attachments"], stored);
                if !self.dispatch(command)
                    && let Some(sent) = self.take_send(&sends_key)
                {
                    self.give_back(sent);
                }
            }
            (Held::Message(_), Err(error)) => {
                if let Some(sent) = self.take_send(&sends_key) {
                    self.give_back(sent);
                }
                self.show_toast(format!(
                    "Message not sent: could not upload the images: {} Your text is back in the composer.",
                    sentence(&error)
                ));
            }
            (Held::Launch(_, mut input), Ok(stored)) => {
                add_attachments(&mut input["initialMessage"]["attachments"], stored);
                self.request(sends_key.clone(), "orchestration.launchThread", input);
                if let Some(Err(error)) = self.replies.remove(&sends_key) {
                    self.rpc_result(sends_key, Err(error));
                }
            }
            (Held::Launch(..), Err(error)) => {
                self.rpc_result(
                    sends_key,
                    Err(format!("could not upload the images: {error}")),
                );
            }
        }
    }

    /// A one-shot request; its reply lands in `replies` under `key`.
    pub fn request(&mut self, key: impl Into<String>, method: &'static str, payload: Value) {
        let key = key.into();
        self.replies.remove(&key);
        self.pending.insert(key.clone());
        let sent = self.send(Action::Request {
            key: key.clone(),
            method,
            payload,
        });
        if !sent {
            self.pending.remove(&key);
            if key.starts_with("mutation:") || key.starts_with("settings:") {
                self.show_toast(self.not_sent());
            }
            self.replies.insert(key, Err(self.not_sent().into()));
        }
    }

    /// Drops the replies under `prefix` (a closed picker's searches).
    pub fn forget(&mut self, prefix: &str) {
        self.replies.retain(|key, _| !key.starts_with(prefix));
    }

    /// The replies under `prefix` are out of date, those on their way too:
    /// whoever shows them asks again, and the last reply is the one kept.
    pub fn ask_again(&mut self, prefix: &str) {
        self.forget(prefix);
        self.pending.retain(|key| !key.starts_with(prefix));
    }

    /// A request whose reply is only checked for failure.
    pub fn mutate(&mut self, method: &'static str, payload: Value) {
        self.request(format!("mutation:{method}"), method, payload);
    }

    /// Follows the scheduled tasks once.
    pub fn watch_tasks(&mut self) {
        if self.tasks_streaming {
            return;
        }
        self.tasks_streaming = true;
        self.send(Action::Stream {
            key: "scheduled-tasks".into(),
            method: "scheduledTasks.subscribe",
            payload: json!({}),
        });
    }

    /// Opens `id` (or none), following its timeline.
    pub fn select(&mut self, id: Option<String>) {
        if self.selected == id {
            return;
        }
        let selected = self.state.select(id.as_deref());
        self.selected = id.clone();
        self.expansion = Expansion::default();
        self.thread_error = None;
        if let Some(id) = &id
            && self.is_temporary(id)
        {
            self.temporary.insert(id.clone());
            self.keep_temporary();
        }
        // Offline, the thread is followed once the server is back.
        let online = self.net.online();
        self.resubscribe = if online { None } else { id };
        if online {
            self.send(selected);
        }
        match self.selected.clone() {
            Some(id) => self.keep_place(Some(&id)),
            None => self.last_place = last_place::LastPlace::Over,
        }
        self.sweep_temporary();
        self.seek_absent();
    }

    /// Follows the open thread again after it failed to load.
    pub fn follow_again(&mut self, id: &str) {
        self.thread_error = None;
        self.send(Action::Select(Some(id.to_owned())));
        self.seek_again(id);
    }

    /// Marks a temporary chat started here, deleted once the phone leaves it.
    pub fn opened_temporary(&mut self, id: &str) {
        self.temporary.insert(id.to_owned());
        self.keep_temporary();
    }

    /// The temporary chats opened here that the phone left; one whose side
    /// chat or subagent is open is not.
    fn left_temporary(&self) -> Vec<String> {
        let open = self.selected.as_deref();
        self.temporary
            .iter()
            .filter(|id| !open.is_some_and(|open| open == *id || self.is_below(open, id)))
            .filter(|id| !self.deleted.contains(*id) && self.thread(id).is_some())
            .cloned()
            .collect()
    }

    /// Deletes the temporary chats opened here that the phone left
    /// (`poll_chat_mode`); a chat open on the computer is not the phone's.
    fn sweep_temporary(&mut self) {
        if !self.net.online() {
            return;
        }
        for id in self.left_temporary() {
            if self.send(Action::Dispatch(pluto_core::model::command(
                "thread.delete",
                &id,
            ))) {
                self.deleted.insert(id.clone());
                self.temporary.remove(&id);
                self.keep_temporary();
            }
        }
    }

    /// A `server.updateSettings` patch, applied locally at once.
    pub fn update_setting(&mut self, key: &str, value: Value) {
        if !self.state.config["settings"].is_object() {
            self.state.config["settings"] = json!({});
        }
        // The value before the first change still on its way, for a refusal.
        let before = self.state.config["settings"][key].clone();
        self.setting_backups.entry(key.to_owned()).or_insert(before);
        self.state.config["settings"][key] = value.clone();
        self.request(
            format!("settings:{key}"),
            "server.updateSettings",
            json!({ "patch": { key: value } }),
        );
    }

    fn rpc_result(&mut self, key: String, result: Result<Value, String>) {
        self.pending.remove(&key);
        if self.older_answered(&key, &result) || crate::memory::answered(self, &key, &result) {
            return;
        }
        let result = self.asks.answered(&key, result);
        if self.usage_access_saved(&key, result.as_ref().err().map(String::as_str)) {
            return;
        }
        if let Some((held, sends_key)) = self.persisting.remove(&key) {
            self.persisted(held, sends_key, result);
            return;
        }
        // A setting the server refused goes back to what it was; one it took
        // keeps its new value.
        if let Some(setting) = key.strip_prefix("settings:") {
            let before = self.setting_backups.remove(setting);
            if let (Err(_), Some(before)) = (&result, before) {
                self.state.config["settings"][setting] = before;
            }
        }
        if let Some(sent) = self.take_send(&key)
            && let Err(error) = &result
        {
            // The launch was refused: the draft comes back.
            self.give_back(sent);
            self.leave_unmade_thread(&key);
            self.show_toast(format!(
                "Could not start the thread: {} Your text is back in the composer.",
                sentence(error)
            ));
            self.replies.insert(key, result);
            return;
        }
        // A launch the server took: nothing waits on its reply, but its
        // screen, when it was followed before it was made.
        if let Some(thread) = key.strip_prefix("launch:")
            && result.is_ok()
        {
            if let Some(id) = self.resubscribe.take_if(|id| *id == thread) {
                self.follow_again(&id);
            }
            return;
        }
        if let Some(thread) = key.strip_prefix("generated:") {
            // A server without the list keeps the timeline as it is.
            if let Ok(value) = &result {
                let images = value["images"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|image| {
                        Some(pluto_core::generated_images::GeneratedImage {
                            path: image["path"].as_str()?.into(),
                            modified: std::time::UNIX_EPOCH
                                + Duration::from_millis(image["modifiedAt"].as_u64()?),
                            bytes: image["sizeBytes"].as_u64().unwrap_or_default(),
                        })
                    })
                    .collect();
                self.generated.insert(thread.to_owned(), images);
            }
            return;
        }
        if key == "scheduled-tasks" {
            self.tasks = Some(match result {
                Ok(value) => Ok(value["tasks"].as_array().cloned().unwrap_or_default()),
                Err(error) => {
                    self.tasks_streaming = false;
                    Err(error)
                }
            });
            return;
        }
        if let Err(error) = &result
            && (key.starts_with("mutation:") || key.starts_with("settings:"))
        {
            self.show_toast(error.clone());
        }
        self.replies.insert(key, result);
    }
}

/// The link of a phone: without a network until Android tells of one, and
/// without the threads that are over (`older.rs`).
fn light_link() -> ServerLink {
    let mut link = ServerLink::default();
    link.trim_list();
    link
}

/// The pump of one connection: woken by its events, it applies them until
/// the connection ends or a newer one replaced it.
fn pump(hub: Weak<Hub>, woken: mpsc::Receiver<()>, generation: u64, remembered: bool) {
    while woken.recv().is_ok() {
        let Some(hub) = hub.upgrade() else {
            return;
        };
        let mut ended = false;
        hub.update(|app, hub| {
            if app.session.link.generation() != generation {
                ended = true;
                return;
            }
            ended = app.session.drain(hub, remembered);
        });
        if ended {
            return;
        }
    }
}

/// "192.168.1.20:3774" from "http://192.168.1.20:3774/".
pub fn url_host(server: &str) -> String {
    let rest = server
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(server);
    rest.trim_end_matches('/').to_owned()
}

/// When a thread was last used: its latest user message, else its update.
pub fn last_activity(thread: &Thread) -> &str {
    thread
        .latest_user_message_at
        .as_deref()
        .unwrap_or(&thread.updated_at)
}

/// A message as a sentence, for the toasts that go on after it.
fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// A message, or the first one of a new thread, until its receipt.
pub struct Sent {
    /// Its command id, or `launch:{thread}`.
    pub key: String,
    /// Its id in the conversation.
    pub message: String,
    /// The composer it was written in, which has it back if it is refused.
    composer: String,
    pub text: String,
    pub attachments: Vec<Attached>,
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// A message held while its images are stored (`Session::persist`).
enum Held {
    Message(Value),
    /// A new thread's id and its `orchestration.launchThread` input.
    Launch(String, Value),
}

/// Takes the images to store (those carrying their bytes as a data URL)
/// out of `attachments`; the files, already uploaded, stay.
fn take_uploads(attachments: &mut Value) -> Vec<Value> {
    let Some(list) = attachments.as_array_mut() else {
        return Vec::new();
    };
    let (uploads, kept) = std::mem::take(list)
        .into_iter()
        .partition(|attachment| attachment.get("dataUrl").is_some());
    *list = kept;
    uploads
}

/// Appends the attachments the server stored.
fn add_attachments(attachments: &mut Value, stored: Vec<Value>) {
    match attachments.as_array_mut() {
        Some(list) => list.extend(stored),
        None => *attachments = Value::Array(stored),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_drop_the_scheme() {
        assert_eq!(url_host("http://192.168.1.20:3774/"), "192.168.1.20:3774");
        assert_eq!(url_host("pluto.example"), "pluto.example");
    }

    #[test]
    fn images_are_stored_before_their_message() {
        let mut attachments = json!([
            {"type": "image", "name": "a.png", "dataUrl": "data:image/png;base64,AQID"},
            {"type": "file", "id": "att-1", "name": "notes.pdf"},
        ]);
        let uploads = take_uploads(&mut attachments);
        assert_eq!(uploads.len(), 1);
        assert_eq!(
            attachments,
            json!([{"type": "file", "id": "att-1", "name": "notes.pdf"}])
        );
        add_attachments(
            &mut attachments,
            vec![json!({"type": "image", "id": "img-1"})],
        );
        assert_eq!(attachments[1]["id"], "img-1");

        // Offline, the message and its image stay in the composer.
        let mut session = Session::new(crate::prefs::Prefs::load(None));
        session
            .attach("chat", "a.png".into(), "image/png".into(), vec![1, 2, 3])
            .unwrap();
        let mut command = pluto_core::commands::message_dispatch("t", "hi", &json!({}), "auto");
        command["attachments"] = json!(session.wire_attachments("chat").unwrap());
        assert!(!session.send_message(command, "chat".into(), "hi".into()));
        assert_eq!(session.attachments["chat"].len(), 1);
        assert!(session.persisting.is_empty());
    }

    /// A session whose server lists `threads`, in a code project (`p`) and
    /// in the temporary chats (`temporary`).
    fn session_with(threads: Value) -> Session {
        let mut session = Session::new(crate::prefs::Prefs::load(None));
        session.state.config = json!({"scratchWorkspaceRoot": "/x/scratch"});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"},
                {"id": "temporary", "title": "Temporary chats",
                    "workspaceRoot": "/x/temporary-chats"}],
            "threads": threads}});
        session.state.shell(&shell).unwrap();
        session
    }

    fn a_thread(id: &str, project: &str, lineage: Value) -> Value {
        let at = "2026-01-01T00:00:00.000Z";
        json!({"id": id, "projectId": project, "title": id, "createdAt": at, "updatedAt": at,
            "status": "idle", "lineage": lineage})
    }

    fn child_of(parent: &str, relationship: &str, side_chat: bool) -> Value {
        json!({"parentThreadId": parent, "relationshipToParent": relationship,
            "sideChat": side_chat})
    }

    #[test]
    fn all_but_subagents_are_listed_and_a_side_chat_also_asks_on_its_thread() {
        let mut side = a_thread("side", "p", child_of("main", "fork", true));
        side["pendingRuntimeRequest"] =
            json!({"id": "q", "kind": "user_input", "createdAt": "2026-01-01T00:00:00.000Z"});
        let session = session_with(json!([
            a_thread("main", "p", json!({})),
            a_thread("fork", "p", child_of("main", "fork", false)),
            a_thread("step", "p", json!({"workflowStep": true})),
            a_thread("agent", "p", child_of("main", "subagent", false)),
            side
        ]));
        let mut listed: Vec<String> = session.listed(false).iter().map(|t| t.id.clone()).collect();
        listed.sort();
        assert_eq!(listed, ["fork", "main", "side", "step"]);
        let asking = |parent: &str| session.pending_subagent(parent).map(|t| t.id.clone());
        assert_eq!(asking("main").as_deref(), Some("side"));
        assert_eq!(asking("fork"), None);
    }

    #[test]
    fn a_temporary_chat_stays_while_a_thread_it_holds_is_open() {
        let threads = json!([
            a_thread("T", "temporary", json!({})),
            a_thread("other", "temporary", json!({})),
            a_thread("S", "temporary", child_of("T", "fork", true)),
            a_thread("SS", "temporary", child_of("S", "fork", true)),
            a_thread("agent", "temporary", child_of("SS", "subagent", false))
        ]);
        for id in ["S", "SS", "agent"] {
            let mut session = session_with(threads.clone());
            // From the chat to what it holds and back: nothing goes.
            for open in ["T", id, "T"] {
                session.select(Some(open.into()));
                assert_eq!(session.left_temporary(), [""; 0], "{open} is open");
            }
            // The server deletes the rest with the chat.
            session.select(Some(id.into()));
            session.select(Some("other".into()));
            assert_eq!(session.left_temporary(), ["T"], "left {id}");
        }
    }

    /// The server may have taken a launch whose reply was lost: its thread's stream ends when the
    /// phone goes home, or the thread opened again would have no snapshot and a hole in its events.
    #[test]
    fn a_thread_whose_launch_failed_is_no_longer_followed() {
        let mut session = session_with(json!([]));
        let (connection, actions, _events) =
            pluto_core::protocol::Connection::fake(pluto_core::Repaint::new(|_| {}));
        session.link.hold(connection);
        session.link.config(&json!({"type": "snapshot"}));
        session.net = Net::Connected;
        session.select(Some("t".into()));
        session.sends.push(Sent {
            key: "launch:t".into(),
            message: "m".into(),
            composer: "new".into(),
            text: "hi".into(),
            attachments: Vec::new(),
        });
        session.rpc_result("launch:t".into(), Err("No receipt received.".into()));
        assert_eq!(session.selected, None);
        session.select(Some("t".into()));
        let selected: Vec<_> = std::iter::from_fn(|| actions.try_recv().ok())
            .filter_map(|action| match action {
                Action::Select(id) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(selected, [Some("t".into()), None, Some("t".into())]);
        assert_eq!(session.unsent["new"], ["hi"]);
    }
}
