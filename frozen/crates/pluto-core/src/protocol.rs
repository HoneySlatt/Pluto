//! T3 v0.1.0 uses Effect RPC JSON envelopes, not JSON-RPC 2.0, and
//! orchestration protocol 2 (`ORCHESTRATION_PROTOCOL_QUERY_PARAM`).
use crate::Repaint;
use crate::listing::Listing;
use crate::server_link::may_be_kept;
use crate::wake::Wake;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{TcpStream, ToSocketAddrs},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, client::IntoClientRequest, stream::MaybeTlsStream};
use zeroize::Zeroizing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Config,
    Shell,
    Thread(String),
    Command(String),
    /// A one-shot request, identified by a caller-chosen key.
    Rpc(String),
    Vcs(String),
    /// The server's lifecycle (`subscribeServerLifecycle`: welcome, ready,
    /// the legacy thread migration); optional.
    Lifecycle,
    /// An older page of a thread's timeline, by the cursor that asked for
    /// it; a jump's conversation page comes first, not `complete`.
    History {
        thread_id: String,
        cursor: String,
        complete: bool,
    },
}

#[derive(Clone)]
pub enum Action {
    /// Opens a thread in place of the one selected before, whose
    /// subscription ends unless it is followed too. A followed thread keeps
    /// its subscription; the selected one, selected again, starts over from
    /// a snapshot. `State::select` makes it, so that what the state holds
    /// and what the server sends change together.
    Select(Option<String>),
    /// Subscribes to a thread beside the selected one, until `Unfollow`: one
    /// whose subscription is alive keeps it, one whose subscription failed
    /// gets another. `State::follow` and `State::unfollow` make the two. How
    /// many are followed is the caller's to bound.
    Follow(String),
    Unfollow(String),
    Dispatch(Value),
    /// One-shot RPC; the reply arrives as `Route::Rpc(key)`.
    Request {
        key: String,
        method: &'static str,
        payload: Value,
    },
    /// Follows the VCS status of a working directory; `None` stops watching.
    WatchVcs(Option<String>),
    /// A streaming RPC (no receipt deadline); each value arrives as
    /// `Route::Rpc(key)` until `StopStream(key)`.
    Stream {
        key: String,
        method: &'static str,
        payload: Value,
    },
    /// A streaming RPC that the server is asked for its own sake: its values are dropped here,
    /// and its end with them. It lasts for `lease` after the last such action, or until
    /// `StopStream(key)`: a client whose window is hidden draws nothing any more, so it could not
    /// say that it stops.
    Hold {
        key: String,
        method: &'static str,
        payload: Value,
        lease: Duration,
    },
    StopStream(String),
    /// Checks the connection now (the app came back to the foreground): the
    /// server must answer within `LIMITS.probe` or the connection is lost.
    Ping,
}

/// How long a connection waits for the server. A value, so that a test waits less.
#[derive(Clone, Copy)]
struct Limits {
    /// Silence after which an open socket counts as lost: the server answers
    /// every heartbeat, so three missed ones mean it is gone.
    silence: Duration,
    /// How long an explicit probe (`Action::Ping`) waits for any answer.
    probe: Duration,
    /// How often the server is asked whether it is still there.
    heartbeat: Duration,
    /// How long the server may take to send its first snapshot.
    handshake: Duration,
}

const LIMITS: Limits = Limits {
    silence: Duration::from_secs(45),
    probe: Duration::from_secs(6),
    heartbeat: Duration::from_secs(15),
    handshake: Duration::from_secs(15),
};

pub enum Event {
    Data(Route, Value),
    Failed(Route, String),
    Disconnected(String),
    /// The requests waiting longer than their threshold, sent again when
    /// the list changes (`requestLatencyState.ts`); empty once none is.
    Slow(Vec<SlowRequest>),
}

/// A request that takes longer than usual.
#[derive(Clone, Debug, PartialEq)]
pub struct SlowRequest {
    pub method: &'static str,
    pub started: std::time::SystemTime,
    /// How long it may take before it counts as slow.
    pub threshold: Duration,
}

/// `SLOW_RPC_ACK_THRESHOLD_MS`, and the long-running methods' own; `None`
/// for the requests not watched (subscriptions, pull requests, usage).
fn slow_threshold(method: &str) -> Option<Duration> {
    if method.contains("subscribe")
        || method.starts_with("pullRequests.")
        || method == "server.getUsageSummary"
    {
        return None;
    }
    if method == "server.prepareAcpRegistryAgent" {
        return Some(AGENT_PREPARED);
    }
    Some(Duration::from_secs(
        if matches!(
            method,
            "server.updateProvider"
                | "server.refreshProviders"
                | "server.updateServer"
                // It sends the thread's code to the other machine before it answers.
                | "threadHandoff.start"
                // It checks a whole repository out before it answers.
                | "workspace.addTaskFolderRepository"
        ) {
            120
        } else {
            15
        },
    ))
}

/// How long the server gives itself to install the package of an agent (`PACKAGE_INSTALL_TIMEOUT`),
/// which it does before it answers.
const AGENT_PREPARED: Duration = Duration::from_secs(20 * 60);

/// How long the answer to a write on a forge may take. The server cuts each command of the forge's
/// tool after 30 or 60 s by itself, and runs a few for one write: a rebase, then the merge.
const WRITE_ANSWER: Duration = Duration::from_secs(300);

/// Whether a request changes something on a forge. Told that it is interrupted, the server kills the
/// forge's tool in the middle of its work (`ProcessRunner`'s scope): these are never interrupted.
pub(crate) fn writes_on_a_forge(method: &str) -> bool {
    matches!(
        method,
        "pullRequests.runAction"
            | "pullRequests.submitReview"
            | "pullRequests.comment"
            | "pullRequests.updateComment"
            | "pullRequests.setFilesViewed"
            | "pullRequests.replyToThread"
            | "pullRequests.setThreadResolution"
            | "pullRequests.setReaction"
            | "pullRequests.update"
            | "pullRequests.requestReviewers"
            | "pullRequests.setLabels"
            | "issues.create"
            | "issues.comment"
            | "issues.update"
            | "issues.setState"
            | "issues.react"
    )
}

pub struct Connection {
    actions: mpsc::Sender<Action>,
    pub events: mpsc::Receiver<Event>,
    wake: Arc<Wake>,
    /// The HTTP API answers outside the socket (older thread history).
    api: Arc<Api>,
    outbox: mpsc::SyncSender<Event>,
    repaint: Repaint,
}

/// The server's HTTP origin and the credential its API requires; the
/// credential stays in memory only.
struct Api {
    origin: url::Url,
    token: Zeroizing<String>,
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

impl Connection {
    pub fn open(server: &str, token: Zeroizing<String>, repaint: Repaint) -> Result<Self, String> {
        Self::open_listing(server, token, repaint, Listing::default())
    }

    /// The same, for a client that asks for the list of threads by `listing`.
    pub(crate) fn open_listing(
        server: &str,
        token: Zeroizing<String>,
        repaint: Repaint,
        listing: Listing,
    ) -> Result<Self, String> {
        let url = socket_url(server)?;
        let api = Arc::new(Api {
            origin: http_origin(server)?,
            token: token.clone(),
        });
        let (actions, inbox) = mpsc::channel();
        let (outbox, events) = mpsc::sync_channel(128);
        let wake = Arc::new(Wake::new().map_err(|_| "Could not start the connection worker")?);
        let worker_wake = wake.clone();
        let worker_outbox = outbox.clone();
        let worker_repaint = repaint.clone();
        std::thread::Builder::new()
            .name("t3-connection".into())
            .spawn(move || {
                let (outbox, repaint) = (worker_outbox, worker_repaint);
                let emit = |event| {
                    let sent = outbox.send(event).is_ok();
                    repaint.now();
                    sent
                };
                if let Err(error) = run(url, token, listing, inbox, &worker_wake, LIMITS, &emit) {
                    emit(Event::Disconnected(error));
                }
            })
            .map_err(|_| "Could not start the connection worker")?;
        Ok(Self {
            actions,
            events,
            wake,
            api,
            outbox,
            repaint,
        })
    }

    pub fn send(&self, action: Action) {
        if self.actions.send(action).is_ok() {
            self.wake.notify();
        }
    }

    /// Fetches the timeline page before `cursor` (`threadHistoryHttp.ts`);
    /// it arrives as `Route::History`. A jump to `through` (an entry before
    /// the page) first loads the conversation rows up to it, then the
    /// complete page (`loadEarlier`'s two views).
    /// `GET /api/auth/session` (the session's scopes and permissions), its
    /// answer as `Route::Rpc(key)`.
    pub fn load_auth_session(&self, key: &str) {
        let (api, outbox, repaint) = (self.api.clone(), self.outbox.clone(), self.repaint.clone());
        let key = key.to_owned();
        let _ = std::thread::Builder::new()
            .name("t3-auth-session".into())
            .spawn(move || {
                let event = match api.auth_session() {
                    Ok(value) => Event::Data(Route::Rpc(key), value),
                    Err(error) => Event::Failed(Route::Rpc(key), error),
                };
                let _ = outbox.send(event);
                repaint.now();
            });
    }

    pub fn load_history(&self, thread_id: &str, cursor: &str, through: Option<&str>) {
        let (api, outbox, repaint) = (self.api.clone(), self.outbox.clone(), self.repaint.clone());
        let (thread_id, cursor) = (thread_id.to_owned(), cursor.to_owned());
        let through = through.map(str::to_owned);
        let failed = Route::History {
            thread_id: thread_id.clone(),
            cursor: cursor.clone(),
            complete: true,
        };
        let spawned = std::thread::Builder::new()
            .name("t3-history".into())
            .spawn(move || {
                let route = |complete| Route::History {
                    thread_id: thread_id.clone(),
                    cursor: cursor.clone(),
                    complete,
                };
                let views: &[Option<&str>] = if through.is_some() {
                    &[Some("conversation"), None]
                } else {
                    &[None]
                };
                for view in views {
                    let page = api.history_page(&thread_id, &cursor, through.as_deref(), *view);
                    let failed = page.is_err();
                    let event = match page {
                        Ok(page) => Event::Data(route(view.is_none()), page),
                        Err(error) => Event::Failed(route(true), error),
                    };
                    let _ = outbox.send(event);
                    repaint.now();
                    if failed {
                        return;
                    }
                }
            });
        if spawned.is_err() {
            let _ = self.outbox.send(Event::Failed(
                failed,
                "Could not load earlier activity.".into(),
            ));
        }
    }
}

impl Api {
    /// `GET /api/orchestration/threads/:threadId/history?cursor=`, with the
    /// optional `throughEntryId` and `view`.
    fn auth_session(&self) -> Result<Value, String> {
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .map_err(|_| "Invalid server address")?
            .clear()
            .extend(["api", "auth", "session"]);
        // Sized up front: a reallocation would leave a copy of the token.
        let mut headers = Zeroizing::new(String::with_capacity(self.token.len() + 32));
        if !self.token.trim().is_empty() {
            headers.push_str("Authorization: Bearer ");
            headers.push_str(self.token.trim());
            headers.push_str("\r\n");
        }
        let body = crate::http::get_with_headers(&url, &headers)?;
        serde_json::from_slice(&body).map_err(|e| e.to_string())
    }

    fn history_page(
        &self,
        thread_id: &str,
        cursor: &str,
        through: Option<&str>,
        view: Option<&str>,
    ) -> Result<Value, String> {
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .map_err(|_| "Invalid server address")?
            .clear()
            .extend(["api", "orchestration", "threads", thread_id, "history"]);
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("cursor", cursor);
            if let Some(view) = view {
                query.append_pair("view", view);
            }
            if let Some(through) = through {
                query.append_pair("throughEntryId", through);
            }
        }
        // Sized up front: a reallocation would leave a copy of the token.
        let mut headers = Zeroizing::new(String::with_capacity(self.token.len() + 64));
        if !self.token.trim().is_empty() {
            headers.push_str("Authorization: Bearer ");
            headers.push_str(self.token.trim());
            headers.push_str("\r\n");
        }
        headers.push_str("x-t3-orchestration-protocol: 2\r\n");
        let body = crate::http::get_with_headers(&url, &headers)?;
        let text = std::str::from_utf8(&body).ok();
        text.and_then(|text| read_json(text).ok())
            .ok_or_else(|| "Could not load earlier activity.".into())
    }
}

impl Connection {
    /// A connection to no server: the test reads what the app sends and
    /// feeds the events.
    #[doc(hidden)]
    pub fn fake(repaint: Repaint) -> (Self, mpsc::Receiver<Action>, mpsc::SyncSender<Event>) {
        let (actions, inbox) = mpsc::channel();
        let (outbox, events) = mpsc::sync_channel(128);
        let connection = Self {
            actions,
            events,
            wake: Arc::new(Wake::new().expect("eventfd")),
            api: Arc::new(Api {
                origin: url::Url::parse("http://127.0.0.1:1").expect("url"),
                token: Zeroizing::new(String::new()),
            }),
            outbox: outbox.clone(),
            repaint,
        };
        (connection, inbox, outbox)
    }
}

impl Drop for Connection {
    /// The worker notices the closed channel and ends.
    fn drop(&mut self) {
        self.wake.notify();
    }
}

pub fn socket_url(server: &str) -> Result<url::Url, String> {
    let mut url = url::Url::parse(server.trim()).map_err(|_| "Enter a valid server URL")?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Enter the server address only; use the authentication field for credentials".into(),
        );
    }
    let scheme = match url.scheme() {
        "http" | "ws" => "ws",
        "https" | "wss" => "wss",
        _ => return Err("The server URL must use HTTP(S) or WS(S)".into()),
    };
    if scheme == "ws" && !url.host().is_some_and(|host| plain_allowed(&host)) {
        return Err("Use HTTPS for a server outside this computer or its local network".into());
    }
    url.set_scheme(scheme).map_err(|_| "Invalid URL scheme")?;
    if !matches!(url.path(), "" | "/" | "/ws") {
        return Err("Use the server origin without a path".into());
    }
    url.set_path("/ws");
    url.set_query(Some("orchestrationProtocol=2"));
    Ok(url)
}

/// Where the server's HTTP API answers, by the socket's own rules: the token and what goes with it
/// cross no public network in clear. The caller sets the path.
pub fn http_origin(server: &str) -> Result<url::Url, String> {
    let mut url = socket_url(server)?;
    let scheme = if url.scheme() == "wss" {
        "https"
    } else {
        "http"
    };
    url.set_scheme(scheme).map_err(|()| "Invalid URL scheme")?;
    url.set_path("/");
    url.set_query(None);
    Ok(url)
}

/// Plain HTTP stays on this computer or a private network: loopback, the
/// home network's private ranges, link-local, and the 100.64.0.0/10 range
/// overlay networks such as Tailscale use. The token crosses it unencrypted.
fn plain_allowed(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(name) => *name == "localhost",
        url::Host::Ipv4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || (a == 100 && (64..128).contains(&b))
        }
        url::Host::Ipv6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

pub fn request(id: u64, method: &str, payload: Value) -> Value {
    json!({"_tag":"Request","id":id.to_string(),"tag":method,"payload":payload,"headers":[]})
}

pub fn frames(text: &str) -> Result<Vec<Value>, String> {
    let value = read_json(text).map_err(|_| "The server sent invalid JSON")?;
    Ok(match value {
        Value::Array(values) => values,
        value => vec![value],
    })
}

/// Reads the JSON that the server wrote. JavaScript counts text in UTF-16 units and may cut a
/// character in two, as the server does at the ends of a command's output: such a half is read as
/// U+FFFD, for one of them must not cost the connection. Only a text that is refused is read again.
pub(crate) fn read_json(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text).or_else(|refused| match without_halves(text) {
        Some(whole) => serde_json::from_str(&whole),
        None => Err(refused),
    })
}

/// The JSON `text` with U+FFFD for each surrogate escape that has not its other half; None when it
/// has none.
fn without_halves(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let unit = |at: usize| {
        let digits = bytes.get(at..at + 6)?.strip_prefix(b"\\u")?;
        digits.iter().try_fold(0, |unit, digit| {
            Some(unit << 4 | char::from(*digit).to_digit(16)?)
        })
    };
    let mut whole = String::new();
    let (mut copied, mut at) = (0, 0);
    while let Some(next) = bytes
        .get(at..)
        .and_then(|rest| rest.iter().position(|byte| *byte == b'\\'))
    {
        at += next;
        at += match unit(at) {
            Some(0xD800..0xDC00) if matches!(unit(at + 6), Some(0xDC00..0xE000)) => 12,
            Some(0xD800..0xE000) => {
                whole.push_str(&text[copied..at]);
                whole.push_str("\\ufffd");
                copied = at + 6;
                6
            }
            Some(_) => 6,
            // Another escape, whose second character may be a backslash.
            None => 2,
        };
    }
    (copied > 0).then(|| whole + &text[copied..])
}

/// Writes wait until sent; reads never wait (`wait` does instead).
fn send(socket: &mut Socket, value: Value) -> Result<(), String> {
    set_blocking(socket, true);
    let sent = socket.send(Message::Text(value.to_string().into()));
    set_blocking(socket, false);
    sent.map_err(|_| "Connection lost while writing to the server".into())
}

fn tcp_of(socket: &Socket) -> Option<&TcpStream> {
    match socket.get_ref() {
        MaybeTlsStream::Plain(tcp) => Some(tcp),
        MaybeTlsStream::Rustls(tls) => Some(tls.get_ref()),
        _ => None,
    }
}

fn set_blocking(socket: &Socket, blocking: bool) {
    if let Some(tcp) = tcp_of(socket) {
        let _ = tcp.set_nonblocking(!blocking);
    }
}

/// Sleeps until the server writes, the client wakes the worker, or `due` comes, if it does.
fn wait(socket: &Socket, wake: &Wake, due: Option<Instant>) {
    let timeout = due.map(|due| due.saturating_duration_since(Instant::now()));
    let Some(tcp) = tcp_of(socket) else {
        let most = Duration::from_millis(100);
        std::thread::sleep(timeout.map_or(most, |timeout| timeout.min(most)));
        return;
    };
    wake.sleep(tcp, timeout);
}

fn connect(url: &url::Url, token: &str) -> Result<Socket, String> {
    let host = url
        .host_str()
        .ok_or("Missing server host")?
        .trim_matches(['[', ']']);
    let port = url.port_or_known_default().ok_or("Missing server port")?;
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|_| "Could not resolve the server address")?;
    let mut tcp = None;
    for address in addresses {
        if let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_secs(5)) {
            tcp = Some(stream);
            break;
        }
    }
    let tcp = tcp.ok_or("Could not reach the server")?;
    // An acknowledgement and the request that follows it are two small writes: the second would
    // wait for the other side's TCP to answer the first, some 40 ms.
    let _ = tcp.set_nodelay(true);
    tcp.set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| "Could not configure the connection")?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| "Could not configure the connection")?;
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| "Invalid server address")?;
    if !token.trim().is_empty() {
        let mut value = format!("Bearer {}", token.trim())
            .parse::<tungstenite::http::HeaderValue>()
            .map_err(|_| "Invalid authentication credential")?;
        value.set_sensitive(true);
        request.headers_mut().insert("authorization", value);
    }
    // A snapshot is one frame: a full projection (a server without bounded
    // snapshots) outgrows tungstenite's default 16 MiB limit on long threads.
    let config = tungstenite::protocol::WebSocketConfig::default()
        .max_frame_size(Some(256 << 20))
        .max_message_size(Some(256 << 20));
    let (socket, _) = tungstenite::client_tls_with_config(request, tcp, Some(config), None).map_err(|error| match error {
        tungstenite::handshake::HandshakeError::Failure(tungstenite::Error::Http(response)) => format!("Server refused the connection (HTTP {}). Check authentication and server compatibility.",response.status().as_u16()),
        _ => "WebSocket connection failed. Check the server address and TLS certificate.".into(),
    })?;
    let tcp = tcp_of(&socket).ok_or("Unsupported TLS transport")?;
    tcp.set_read_timeout(None)
        .map_err(|_| "Could not configure the connection")?;
    tcp.set_nonblocking(true)
        .map_err(|_| "Could not configure the connection")?;
    Ok(socket)
}

/// What the server still has to answer, by request id: where the answer
/// goes, and since when a reply is awaited (`None` for a subscription).
type Pending = BTreeMap<u64, (Route, Option<Instant>)>;

/// Ends the requests whose route is one of `ended`; what the server already
/// sent for them is dropped.
fn interrupt(
    socket: &mut Socket,
    pending: &mut Pending,
    ended: impl Fn(&Route) -> bool,
) -> Result<(), String> {
    for (id, _) in pending.extract_if(.., |_, (route, _)| ended(route)) {
        send(
            socket,
            json!({"_tag":"Interrupt","requestId":id.to_string()}),
        )?;
    }
    Ok(())
}

/// How long the request `id` is waited for. No receipt after 30 s: a command may have been accepted;
/// the long-running requests get a minute past their threshold, and the writes on a forge a time of
/// their own.
fn patience(id: u64, watched: &BTreeMap<u64, SlowRequest>, writes: &BTreeSet<u64>) -> Duration {
    let usual = Duration::from_secs(30);
    match watched.get(&id) {
        _ if writes.contains(&id) => WRITE_ANSWER,
        Some(r) => (r.threshold + Duration::from_secs(60)).max(usual),
        None => usual,
    }
}

/// The requests whose answer is no longer waited for, and whether the server is told to stop them.
fn late(
    pending: &Pending,
    watched: &BTreeMap<u64, SlowRequest>,
    writes: &BTreeSet<u64>,
    now: Instant,
) -> Vec<(u64, bool)> {
    let requests = pending.iter();
    requests
        .filter(|(id, (_, at))| {
            at.is_some_and(|at| now.saturating_duration_since(at) > patience(**id, watched, writes))
        })
        .map(|(id, _)| (*id, !writes.contains(id)))
        .collect()
}

/// The requests that take longer than usual.
fn slow(pending: &Pending, watched: &BTreeMap<u64, SlowRequest>, now: Instant) -> Vec<SlowRequest> {
    let watched = watched.iter().filter(|(id, request)| {
        let at = pending.get(id).and_then(|(_, at)| *at);
        at.is_some_and(|at| now.saturating_duration_since(at) > request.threshold)
    });
    watched.map(|(_, request)| request.clone()).collect()
}

/// When each request becomes slow, then late.
fn request_deadlines(
    pending: &Pending,
    watched: &BTreeMap<u64, SlowRequest>,
    writes: &BTreeSet<u64>,
) -> impl Iterator<Item = Instant> {
    let awaited = pending
        .iter()
        .filter_map(|(id, (_, at))| Some((*id, (*at)?)));
    awaited.flat_map(move |(id, at)| {
        let slow = watched.get(&id).map(|request| at + request.threshold);
        let late = at + patience(id, watched, writes);
        [slow, Some(late)].into_iter().flatten()
    })
}

fn run(
    url: url::Url,
    token: Zeroizing<String>,
    listing: Listing,
    inbox: mpsc::Receiver<Action>,
    wake: &Wake,
    limits: Limits,
    emit: &impl Fn(Event) -> bool,
) -> Result<(), String> {
    let mut socket = connect(&url, &token)?;
    drop(token);
    let mut next_id = 1_u64;
    let mut pending = Pending::new();
    // The threads subscribed to: the selected one and those followed.
    let mut selected: Option<String> = None;
    let mut followed: BTreeSet<String> = BTreeSet::new();
    // The streams of `Action::Hold`, by their keys, and when each ends.
    let mut held: BTreeMap<String, Instant> = BTreeMap::new();
    // Requests timed for the slow-request notice, and the last list sent.
    let mut watched: BTreeMap<u64, SlowRequest> = BTreeMap::new();
    let mut writes: BTreeSet<u64> = BTreeSet::new();
    // What the link may keep until its receipt, and send again under the same route.
    let mut kept: BTreeSet<u64> = BTreeSet::new();
    let mut reported_slow: Vec<SlowRequest> = Vec::new();
    let mut subscribe =
        |socket: &mut Socket, pending: &mut Pending, route, method, payload, stream| {
            let id = next_id;
            next_id += 1;
            send(socket, request(id, method, payload))?;
            pending.insert(
                id,
                (route, if stream { None } else { Some(Instant::now()) }),
            );
            Ok::<_, String>(id)
        };
    subscribe(
        &mut socket,
        &mut pending,
        Route::Config,
        "subscribeServerConfig",
        json!({}),
        true,
    )?;
    let mut negotiated = false;
    let opened = Instant::now();
    let mut heartbeat = Instant::now();
    // The last frame from the server, and an explicit probe waiting for one.
    let mut heard = Instant::now();
    let mut probe: Option<Instant> = None;
    loop {
        loop {
            let action = inbox.try_recv();
            let keeps = action.as_ref().is_ok_and(may_be_kept);
            match action {
                // A probe needs no synchronization.
                Ok(Action::Ping) => {
                    send(&mut socket, json!({"_tag":"Ping"}))?;
                    probe.get_or_insert_with(Instant::now);
                }
                Ok(action) if negotiated => match action {
                    Action::Select(_) | Action::Follow(_) | Action::Unfollow(_) => {
                        let opened = match action {
                            Action::Select(id) => {
                                if id.is_some() && id == selected {
                                    interrupt(
                                        &mut socket,
                                        &mut pending,
                                        |route| matches!(route, Route::Thread(open) if Some(open) == id.as_ref()),
                                    )?;
                                }
                                selected.clone_from(&id);
                                id
                            }
                            Action::Follow(id) => {
                                followed.insert(id.clone());
                                Some(id)
                            }
                            Action::Unfollow(id) => {
                                followed.remove(&id);
                                None
                            }
                            _ => None,
                        };
                        interrupt(&mut socket, &mut pending, |route| {
                            matches!(route, Route::Thread(id)
                                if selected.as_ref() != Some(id) && !followed.contains(id))
                        })?;
                        if let Some(id) = opened
                            && !pending.values().any(
                                |(route, _)| matches!(route, Route::Thread(open) if *open == id),
                            )
                        {
                            subscribe(
                                &mut socket,
                                &mut pending,
                                Route::Thread(id.clone()),
                                "orchestration.subscribeThread",
                                json!({"threadId":id,"acceptBoundedSnapshot":true,"acceptCompactTurnItems":true}),
                                true,
                            )?;
                        }
                    }
                    Action::Dispatch(command) => {
                        let id = command["commandId"]
                            .as_str()
                            .ok_or("Missing command id")?
                            .to_owned();
                        let id = subscribe(
                            &mut socket,
                            &mut pending,
                            Route::Command(id),
                            "orchestration.dispatchCommand",
                            command,
                            false,
                        )?;
                        if keeps {
                            kept.insert(id);
                        }
                    }
                    Action::Request {
                        key,
                        method,
                        payload,
                    } => {
                        let id = subscribe(
                            &mut socket,
                            &mut pending,
                            Route::Rpc(key),
                            method,
                            payload,
                            false,
                        )?;
                        if writes_on_a_forge(method) {
                            writes.insert(id);
                        }
                        if keeps {
                            kept.insert(id);
                        }
                        if let Some(threshold) = slow_threshold(method) {
                            watched.insert(
                                id,
                                SlowRequest {
                                    method,
                                    started: std::time::SystemTime::now(),
                                    threshold,
                                },
                            );
                        }
                    }
                    Action::Stream {
                        key,
                        method,
                        payload,
                    } => {
                        subscribe(
                            &mut socket,
                            &mut pending,
                            Route::Rpc(key),
                            method,
                            payload,
                            true,
                        )?;
                    }
                    Action::Hold {
                        key,
                        method,
                        payload,
                        lease,
                    } => {
                        // One that the server ended or refused is not opened again while held.
                        let until = Instant::now() + lease;
                        if held.insert(key.clone(), until).is_none() {
                            subscribe(
                                &mut socket,
                                &mut pending,
                                Route::Rpc(key),
                                method,
                                payload,
                                true,
                            )?;
                        }
                    }
                    Action::StopStream(key) => {
                        held.remove(&key);
                        let stopped = Route::Rpc(key);
                        interrupt(&mut socket, &mut pending, |route| *route == stopped)?;
                    }
                    Action::WatchVcs(cwd) => {
                        interrupt(&mut socket, &mut pending, |route| {
                            matches!(route, Route::Vcs(_))
                        })?;
                        if let Some(cwd) = cwd {
                            subscribe(
                                &mut socket,
                                &mut pending,
                                Route::Vcs(cwd.clone()),
                                "subscribeVcsStatus",
                                json!({"cwd":cwd}),
                                true,
                            )?;
                        }
                    }
                    Action::Ping => {}
                },
                Ok(_) => {
                    return Err("Wait for server synchronization before sending commands".into());
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = socket.close(None);
                    return Ok(());
                }
            }
        }
        // One time for all that follows: what is not due by it is slept until below.
        let now = Instant::now();
        for (key, _) in held.extract_if(.., |_, until| *until <= now) {
            let ended = Route::Rpc(key);
            interrupt(&mut socket, &mut pending, |route| *route == ended)?;
        }
        // A request no longer pending is no longer watched.
        watched.retain(|id, _| pending.contains_key(id));
        writes.retain(|id| pending.contains_key(id));
        kept.retain(|id| pending.contains_key(id));
        let slow = slow(&pending, &watched, now);
        if slow != reported_slow {
            reported_slow = slow.clone();
            if !emit(Event::Slow(slow)) {
                return Ok(());
            }
        }
        for (id, stopped) in late(&pending, &watched, &writes, now) {
            // Its receipt is still heard: the link may send it again meanwhile, and the server,
            // which may be in the middle of it, is not told to stop.
            if kept.contains(&id) {
                if let Some((route, awaited)) = pending.get_mut(&id) {
                    *awaited = None;
                    emit(Event::Failed(route.clone(), NO_RECEIPT.into()));
                }
            } else if let Some((route, _)) = pending.remove(&id) {
                emit(Event::Failed(route, NO_RECEIPT.into()));
                if stopped {
                    send(
                        &mut socket,
                        json!({"_tag":"Interrupt","requestId":id.to_string()}),
                    )?;
                }
            }
        }
        let passed = |from: Instant, limit| now.saturating_duration_since(from) > limit;
        if !negotiated && passed(opened, limits.handshake) {
            return Err("The server did not complete the handshake".into());
        }
        if passed(heartbeat, limits.heartbeat) {
            send(&mut socket, json!({"_tag":"Ping"}))?;
            heartbeat = now;
        }
        if passed(heard, limits.silence) || probe.is_some_and(|at| passed(at, limits.probe)) {
            return Err("The server stopped answering".into());
        }
        let read = socket.read();
        if read.is_ok() {
            heard = Instant::now();
            probe = None;
        }
        match read {
            Ok(Message::Text(text)) => {
                for mut frame in frames(&text)? {
                    if matches!(
                        frame["_tag"].as_str(),
                        Some("Defect" | "ClientProtocolError")
                    ) {
                        return Err("The server rejected this client's RPC protocol".into());
                    }
                    let id = frame["requestId"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                        .or_else(|| frame["requestId"].as_u64());
                    let Some(id) = id else {
                        continue;
                    };
                    if frame["_tag"] == "Chunk" {
                        send(
                            &mut socket,
                            json!({"_tag":"Ack","requestId":frame["requestId"]}),
                        )?;
                    }
                    let Some((route, _)) = pending.get(&id).cloned() else {
                        continue;
                    };
                    if matches!(&route, Route::Rpc(key) if held.contains_key(key)) {
                        if frame["_tag"] == "Exit" {
                            pending.remove(&id);
                        }
                        continue;
                    }
                    match frame["_tag"].as_str() {
                        Some("Chunk") => {
                            // Values move on to the client: a thread snapshot
                            // can be large.
                            let values = frame
                                .get_mut("values")
                                .and_then(Value::as_array_mut)
                                .map(std::mem::take)
                                .ok_or("Invalid stream chunk")?;
                            for value in values {
                                if route == Route::Config
                                    && value["type"] == "snapshot"
                                    && !negotiated
                                {
                                    let version = value["config"]["environment"]["orchestrationProtocolVersion"].as_u64().unwrap_or(1);
                                    if version != 2 {
                                        return Err(format!(
                                            "Unsupported orchestration protocol {version}; this client requires protocol 2"
                                        ));
                                    }
                                    subscribe(
                                        &mut socket,
                                        &mut pending,
                                        Route::Shell,
                                        "orchestration.subscribeShell",
                                        listing.input(&value["config"]),
                                        true,
                                    )?;
                                    subscribe(
                                        &mut socket,
                                        &mut pending,
                                        Route::Lifecycle,
                                        "subscribeServerLifecycle",
                                        json!({}),
                                        true,
                                    )?;
                                    negotiated = true;
                                }
                                if !emit(Event::Data(route.clone(), value)) {
                                    return Ok(());
                                }
                            }
                        }
                        Some("Exit") => {
                            pending.remove(&id);
                            if kept.contains(&id) {
                                if interrupted(&frame["exit"]) {
                                    emit(Event::Failed(route, STOPPED.into()));
                                    continue;
                                }
                                // The answer to one try is the answer to all.
                                pending.retain(|_, (other, _)| *other != route);
                            }
                            if frame["exit"]["_tag"] == "Success" {
                                if matches!(route, Route::Vcs(_) | Route::Lifecycle) {
                                    continue;
                                }
                                if !matches!(route, Route::Command(_) | Route::Rpc(_)) {
                                    return Err("A required server subscription ended. Reconnect to synchronize.".into());
                                }
                                if !emit(Event::Data(route, frame["exit"]["value"].clone())) {
                                    return Ok(());
                                }
                            } else {
                                if matches!(route, Route::Config | Route::Shell) {
                                    return Err("Server synchronization failed. Check permissions and server compatibility.".into());
                                }
                                if !emit(Event::Failed(route, remote_error(&frame["exit"]))) {
                                    return Ok(());
                                }
                            }
                        }
                        _ => {}
                    }
                }
                // Handing the values over waits while the client is busy
                // (a full queue): that time is not the server's silence.
                heard = Instant::now();
            }
            Ok(Message::Close(_)) => return Err("The server closed the connection".into()),
            Ok(_) => {}
            // Nothing to read: sleep until there is, the client wakes this
            // thread, or the next deadline comes.
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                let due = [
                    Some(heartbeat + limits.heartbeat),
                    Some(heard + limits.silence),
                    probe.map(|at| at + limits.probe),
                    (!negotiated).then(|| opened + limits.handshake),
                ];
                let due = due.into_iter().flatten();
                let due = due
                    .chain(held.values().copied())
                    .chain(request_deadlines(&pending, &watched, &writes))
                    // What was due by then is done, but for a slow request, told once.
                    .filter(|due| *due >= now)
                    .min();
                wait(&socket, wake, due);
            }
            Err(error) => {
                return Err(format!(
                    "Connection lost ({error}). Reconnect to reload authoritative server state."
                ));
            }
        }
    }
}

/// Why a request fails when its answer did not come in time. It is no refusal: the server may have
/// done what was asked.
pub const NO_RECEIPT: &str = "No receipt received. The operation may have been accepted; check the conversation before retrying.";
/// The same for what the link may keep, when the server stopped it, as it does when it ends: it said
/// neither yes nor no, and is no longer at work on it. For the link alone, which tells its client
/// [`NO_RECEIPT`].
pub(crate) const STOPPED: &str = "The server stopped before it answered";
/// What `remote_error` says of a refusal that carries no words.
pub const UNNAMED_ERROR: &str = "The server rejected the request";
/// What it says of a new thread whose id the server gave already: the thread is there, or was.
pub const THREAD_ID_TAKEN: &str = "The server already has this thread";
/// What it says of a file to read that is not there.
pub const NO_SUCH_FILE: &str = "This file does not exist";
/// What it says of a file to read that holds something else than text.
pub const NOT_TEXT: &str = "This file is not text";
/// What it says of a method the server does not have, being older than this client.
pub const UNKNOWN_REQUEST: &str = "The server does not know this request";

/// Whether the `exit` of a request says only that the server stopped it.
fn interrupted(exit: &Value) -> bool {
    let causes = exit["cause"].as_array().filter(|causes| !causes.is_empty());
    causes.is_some_and(|causes| causes.iter().all(|cause| cause["_tag"] == "Interrupt"))
}

/// What a request the server ended in failure says to the user, from the `exit` it sent.
pub fn remote_error(exit: &Value) -> String {
    // Effect's `RpcServer` ends a method it has no handler for with this defect, and no error.
    let unknown = |cause: &Value| {
        let defect = cause["defect"].as_str();
        defect.is_some_and(|words| words.starts_with("Unknown request tag:"))
    };
    if exit["cause"]
        .as_array()
        .is_some_and(|causes| causes.iter().any(unknown))
    {
        return UNKNOWN_REQUEST.to_owned();
    }
    let errors = || {
        exit["cause"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|cause| &cause["error"])
    };
    if errors().any(|error| error["threadIdTaken"] == true) {
        return THREAD_ID_TAKEN.to_owned();
    }
    if errors().any(no_such_file) {
        return NO_SUCH_FILE.to_owned();
    }
    let not_text = |error: &Value| {
        error["_tag"] == "ProjectReadFileError" && error["failure"] == "binary_file"
    };
    if errors().any(not_text) {
        return NOT_TEXT.to_owned();
    }
    // The failure of a request answered here carries a reason, its message being a client-side
    // getter.
    for error in errors() {
        if let Some(words) = crate::pull_requests::refusal_words(error)
            .or_else(|| crate::issues::refusal_words(error))
        {
            return words;
        }
        let worded = match error["_tag"].as_str() {
            Some("SecretRequestError") => secret_request_error,
            Some("PeerLinkRequestError") => link_request_error,
            _ => continue,
        };
        if let Some(reason) = error["reason"].as_str() {
            return worded(reason).to_owned();
        }
    }
    // Most errors make their message on the client too, from their other fields. Those with a
    // `detail` build it around that text, which the contract means to be shown.
    errors()
        .flat_map(|error| [&error["message"], &error["detail"]])
        .filter_map(Value::as_str)
        .find(|words| !words.trim().is_empty())
        .unwrap_or(UNNAMED_ERROR)
        .to_owned()
}

/// Whether a file could not be read because it is not there, the folder it was looked for in being
/// there. The words of the error are those of any other failure: what the system said is in its
/// cause.
fn no_such_file(error: &Value) -> bool {
    let causes = std::iter::successors(Some(&error["cause"]), |cause| cause.get("cause"));
    error["_tag"] == "ProjectReadFileError"
        && error["operation"] != "realpath-workspace-root"
        && causes
            .filter_map(|cause| cause["message"].as_str())
            .any(|words| words.starts_with("ENOENT"))
}

/// `SecretRequestError`'s messages by reason.
fn secret_request_error(reason: &str) -> &'static str {
    match reason {
        "load_failed" => "Could not load the secret request.",
        "not_found" => "This secret request no longer exists.",
        "already_answered" => "This secret request was already answered.",
        "agent_stopped" => "The agent that asked has stopped, so this secret can't be used.",
        "store_failed" => "Could not store the secret.",
        "record_failed" => "Saved the secret, but could not update the request.",
        _ => "Could not answer the request. Try again.",
    }
}

/// `PeerLinkRequestError`'s.
fn link_request_error(reason: &str) -> &'static str {
    match reason {
        "load_failed" => "Could not load the link request.",
        "not_found" => "This link request no longer exists.",
        "already_answered" => "This link request was already answered.",
        "record_failed" => "Could not update the link request.",
        _ => "Could not answer the link request. Try again.",
    }
}

#[cfg(test)]
mod following_tests;
#[cfg(test)]
mod receipt_tests;
#[cfg(test)]
mod rest_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// T3's own long methods, and the start of a move: it sends the thread's code to the other
    /// machine before it answers, and passed for a stalled request after 15 seconds.
    #[test]
    fn a_request_that_works_before_it_answers_has_longer_to_do_it() {
        let after = |method| slow_threshold(method).map(|threshold| threshold.as_secs());
        for long in [
            "server.updateProvider",
            "server.refreshProviders",
            "server.updateServer",
            "threadHandoff.start",
        ] {
            assert_eq!(after(long), Some(120), "{long}");
        }
        for short in ["threadHandoff.options", "threadHandoff.cancel"] {
            assert_eq!(after(short), Some(15), "{short}");
        }
        assert_eq!(after("subscribeThread"), None);
        // As long as the server's own limit: a large agent on a slow line is no stalled request.
        assert_eq!(after("server.prepareAcpRegistryAgent"), Some(1200));
    }

    /// Errors as the server encodes them: their `message` is a getter, so it is often not sent.
    #[test]
    fn a_refusal_says_the_reason_the_server_gave() {
        let refused = |errors: &[Value]| {
            let cause: Vec<Value> = errors
                .iter()
                .map(|error| json!({"_tag": "Fail", "error": error}))
                .collect();
            remote_error(&json!({"_tag": "Failure", "cause": cause}))
        };
        for error in [
            json!({"_tag": "ProviderMcpSignInError", "server": "files", "detail": "why"}),
            json!({"_tag": "ProviderSetupError", "instanceId": "codex", "operation": "login",
                "detail": "why"}),
            // An error whose message is sent keeps it, detail or not.
            json!({"_tag": "OrchestrationV2DispatchCommandError", "message": "why",
                "detail": "a stack"}),
            json!({"_tag": "SomeLaterError", "message": " ", "detail": "why"}),
        ] {
            assert_eq!(refused(std::slice::from_ref(&error)), "why", "{error}");
        }
        assert_eq!(
            refused(&[
                json!({"_tag": "EnvironmentScopeRequiredError"}),
                json!({"_tag": "ProviderSetupError", "detail": "why"}),
            ]),
            "why"
        );
        for error in [
            Value::Null,
            json!({}),
            json!("why"),
            json!({"detail": ""}),
            json!({"detail": 4}),
            json!({"detail": {"code": "secret"}}),
        ] {
            assert_eq!(
                refused(std::slice::from_ref(&error)),
                "The server rejected the request",
                "{error}"
            );
        }
        assert_eq!(refused(&[]), "The server rejected the request");
        // A secret request is worded by its reason.
        assert_eq!(
            refused(&[json!({"_tag": "SecretRequestError", "reason": "not_found"})]),
            "This secret request no longer exists."
        );
        // So is the request of a link, whatever comes before it.
        for (reason, words) in [
            (
                "already_answered",
                "This link request was already answered.",
            ),
            ("later", "Could not answer the link request. Try again."),
        ] {
            let error = json!({"_tag": "PeerLinkRequestError", "reason": reason});
            assert_eq!(refused(&[json!({}), error]), words);
        }
    }

    /// `OrchestrationV2ThreadLaunchError`, whose message says nothing of it.
    #[test]
    fn a_thread_that_the_server_already_has_is_told_from_a_refusal() {
        let refused = |taken: Value| {
            let error = json!({"_tag": "OrchestrationV2ThreadLaunchError",
                "message": "Failed to launch thread", "threadIdTaken": taken});
            remote_error(&json!({"_tag": "Failure", "cause": [{"_tag": "Fail", "error": error}]}))
        };
        assert_eq!(refused(json!(true)), THREAD_ID_TAKEN);
        for other in [Value::Null, json!(false), json!("true")] {
            assert_eq!(refused(other), "Failed to launch thread");
        }
    }

    /// `ProjectReadFileError`, as the server in daily use sends it: only its cause says why.
    #[test]
    fn a_file_that_is_not_there_is_told_from_one_that_could_not_be_read() {
        let words = "Failed to read workspace file '.pluto/memory.json' in '/srv/chats'.";
        let refused = |operation: &str, system: &str| {
            let cause = json!({"name": "PlatformError", "message": "NotFound: FileSystem.realPath",
                "cause": {"name": "Error", "message": system}});
            let error = json!({"_tag": "ProjectReadFileError", "message": words,
                "operation": operation, "cause": cause});
            remote_error(&json!({"_tag": "Failure", "cause": [{"_tag": "Fail", "error": error}]}))
        };
        let missing = "ENOENT: no such file or directory, realpath '/srv/chats/.pluto/memory.json'";
        assert_eq!(refused("realpath-target", missing), NO_SUCH_FILE);
        // The disk of the whole space is away: its files are somewhere.
        assert_eq!(refused("realpath-workspace-root", missing), words);
        let forbidden = "EACCES: permission denied, open '/srv/chats/.pluto/memory.json'";
        assert_eq!(refused("open", forbidden), words);
    }

    /// `ProjectReadFileError` again: no copy of such a file can be made from its text.
    #[test]
    fn a_file_that_holds_no_text_is_told_from_one_that_could_not_be_read() {
        let refused = |failure: &str| {
            let error = json!({"_tag": "ProjectReadFileError", "failure": failure,
                "message": "Failed to read workspace file 'a' in '/srv'."});
            remote_error(&json!({"_tag": "Failure", "cause": [{"_tag": "Fail", "error": error}]}))
        };
        assert_eq!(refused("binary_file"), NOT_TEXT);
        assert_ne!(refused("path_not_file"), NOT_TEXT);
    }

    /// Half of a character, which JavaScript sends as it is.
    #[test]
    fn half_a_character_costs_a_character_not_the_message() {
        let read = |text: &str| frames(text).map(|values| values[0].clone());
        for (sent, expected) in [
            // At the end of a text, at its start, alone, and in a name.
            (r#""ok \ud83d""#, json!("ok \u{fffd}")),
            (r#""\ude00 ok""#, json!("\u{fffd} ok")),
            (
                r#"{"text":"\uD83D","é":1}"#,
                json!({"text": "\u{fffd}", "é": 1}),
            ),
            (r#"{"\ud83d":"👍"}"#, json!({"\u{fffd}": "👍"})),
            // Beside whole ones, in any case, and beside other escapes.
            (r#""\ud83d\ud83d\ude00\ude00""#, json!("\u{fffd}😀\u{fffd}")),
            (r#""\uD83D\uDE00\ud83d\u00e9\n""#, json!("😀\u{fffd}é\n")),
            // An escaped backslash before the letters of one is no escape.
            (r#""\\ud83d \ud83d""#, json!("\\ud83d \u{fffd}")),
            (r#""\\\ud83d\\""#, json!("\\\u{fffd}\\")),
            (r#""\\ud83d""#, json!("\\ud83d")),
            (r#""\ud83d\ude00""#, json!("😀")),
        ] {
            assert_eq!(read(sent), Ok(expected), "{sent}");
        }
        for malformed in [
            r#"{"text":"\ud83d""#,
            r#""\ud83d\""#,
            r#""\ud83d\é""#,
            r#""\ud8""#,
            r#""\ud83d\u12"#,
            r#""\ud83d\u+123""#,
            r"\ud83d",
            r#""\ud83d" x"#,
            "\\",
            "",
        ] {
            assert!(read(malformed).is_err(), "{malformed}");
        }
    }

    #[test]
    fn a_method_the_server_does_not_have_is_told_from_a_refusal() {
        let ended = |cause: Value| remote_error(&json!({"_tag": "Failure", "cause": cause}));
        let unknown = "Unknown request tag: provider.auth.subscribe";
        assert_eq!(
            ended(json!([{"_tag": "Die", "defect": unknown}])),
            UNKNOWN_REQUEST
        );
        for cause in [
            json!([{"_tag": "Die", "defect": "a bug"}]),
            json!([{"_tag": "Die", "defect": {"name": "Error", "message": "a bug"}}]),
            json!([{"_tag": "Interrupt"}]),
            json!([{"_tag": "Fail", "error": {"_tag": "EnvironmentScopeRequiredError"}}]),
            json!([]),
            json!("odd"),
            Value::Null,
        ] {
            assert_eq!(ended(cause.clone()), UNNAMED_ERROR, "{cause}");
        }
    }

    #[test]
    fn a_write_on_a_forge_is_waited_for_longer_than_a_read() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut pending = Pending::new();
        pending.insert(1, (Route::Rpc("detail".into()), Some(start)));
        pending.insert(2, (Route::Rpc("merge".into()), Some(start)));
        pending.insert(3, (Route::Rpc("stream".into()), None));
        assert!(!writes_on_a_forge("pullRequests.detail"));
        assert!(writes_on_a_forge("pullRequests.runAction"));
        assert!(!writes_on_a_forge("issues.templates"));
        for write in ["create", "comment", "update", "setState", "react"] {
            assert!(writes_on_a_forge(&format!("issues.{write}")), "{write}");
        }
        let late = |now| late(&pending, &BTreeMap::new(), &BTreeSet::from([2]), now);
        assert!(late(after(30)).is_empty());
        // A rebase of 30 s, then a merge of 30 s, then the reading of what came of it.
        assert_eq!(late(after(180)), [(1, true)]);
        // Given up, it is not cut: the forge may be in the middle of it.
        assert_eq!(late(after(301)), [(1, true), (2, false)]);
    }

    #[test]
    fn plain_http_stays_on_private_networks() {
        for ok in [
            "http://127.0.0.1:3774",
            "http://localhost:3774",
            "http://192.168.1.20:3774",
            "http://10.0.0.2:3774",
            "http://100.101.102.103:3774",
            "http://[fd00::1]:3774",
        ] {
            assert!(socket_url(ok).is_ok(), "{ok}");
        }
        for refused in [
            "http://example.com",
            "http://8.8.8.8:3774",
            "http://[2001:db8::1]",
        ] {
            assert!(socket_url(refused).is_err(), "{refused}");
        }
        assert!(socket_url("https://example.com").is_ok());
    }

    #[test]
    fn history_pages_are_read_from_the_http_api() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..read]);
            }
            // The half of a character that a cut output ends with.
            let body = r#"{"snapshotSequence":4,"items":["cut \ud83d"],"nextCursor":null,"hasMoreHistory":false}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            String::from_utf8(request).unwrap()
        });
        let url = socket_url(&format!("http://127.0.0.1:{port}")).unwrap();
        let mut origin = url.clone();
        origin.set_scheme("http").unwrap();
        origin.set_query(None);
        let api = Api {
            origin,
            token: Zeroizing::new("secret".into()),
        };
        let page = api
            .history_page("thread:a%3Ab", "abc=", Some("m1"), Some("conversation"))
            .unwrap();
        assert_eq!(page["snapshotSequence"], 4);
        assert_eq!(page["items"][0], "cut \u{fffd}");
        let request = server.join().unwrap();
        assert!(
            request.starts_with(
                "GET /api/orchestration/threads/thread:a%253Ab/history?cursor=abc%3D&view=conversation&throughEntryId=m1 HTTP/1.1\r\n"
            ),
            "{request}"
        );
        assert!(request.contains("\r\nAuthorization: Bearer secret\r\n"));
        assert!(request.contains("\r\nx-t3-orchestration-protocol: 2\r\n"));
    }
}
