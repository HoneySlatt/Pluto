//! The server's browser (`packages/client-runtime/src/preview/serverBrowserStream.ts`,
//! `apps/web/src/browser/ServerBrowserSurface.tsx`): tabs the server runs
//! (`runtime: "server"`), which agents see and drive too, shown here from
//! the `/api/preview-stream/ws` WebSocket: JPEG frames (each acknowledged),
//! the page's viewport, who has control, dialogs, popups and the agent's
//! pointer; input goes back as JSON while this client has control.
//!
//! Each tab gets a local id from the Browser surface's counter so the
//! panel and the page view treat it like a local tab.
pub mod asks;

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use pluto_core::wake::Wake;
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;
use zeroize::Zeroizing;

use crate::preview::{KeyStroke, Pointer, TabState, held};
use asks::{Download, FileChooser, Place, SelectMenu};

/// What the stream told about its tab.
#[derive(Default)]
pub struct StreamState {
    pub frame: Option<Arc<egui::ColorImage>>,
    pub frame_seq: u64,
    /// The page's layout size in CSS pixels: the input's coordinates.
    pub viewport: Option<(f32, f32)>,
    /// `control`: whether this client may operate, who controls, the dialog.
    pub control: Option<Value>,
    /// The agent's pointer and when it moved.
    pub pointer: Option<(f32, f32, Instant)>,
    /// A tab the page opened while this client had control.
    pub popup: Option<String>,
    /// The page's open list, and the files it asks for: both go with the connection.
    pub menu: Option<SelectMenu>,
    pub chooser: Option<FileChooser>,
    /// What the page downloaded, until the owner is told.
    pub downloads: Vec<Download>,
    /// Why the stream stopped for good (gone, host setup, unauthorized).
    pub failure: Option<String>,
    pub connected: bool,
    /// The server takes another size for its frames while it streams, and the one it was told last.
    takes_cap: bool,
    cap: Option<(u32, u32)>,
    /// Its page is out of sight: no picture of it is wanted.
    paused: bool,
}

/// One server tab: its thread, server id, latest snapshot and stream.
pub struct ServerTab {
    pub thread: String,
    pub tab_id: String,
    pub snapshot: Value,
    /// The run of the server that had the tab last (`serverEpoch`). A tab of another one is gone
    /// there: it is opened again, by its address, once it is shown.
    epoch: Option<String>,
    state: Arc<Mutex<StreamState>>,
    outgoing: Option<Outgoing>,
    /// The size last asked for.
    size: Option<(u32, u32)>,
}

impl ServerTab {
    /// Ends its stream, and what the page asked by it. Its last picture stays, and what it
    /// downloaded.
    fn detach(&mut self) {
        self.outgoing = None;
        self.size = None;
        let kept = self.state.lock().map(|mut state| StreamState {
            frame: state.frame.take(),
            frame_seq: state.frame_seq,
            viewport: state.viewport,
            downloads: std::mem::take(&mut state.downloads),
            ..Default::default()
        });
        // The thread of the stream that ends still has the former one.
        self.state = Arc::new(Mutex::new(kept.unwrap_or_default()));
    }
}

/// A tab that the server no longer has.
pub struct Lost {
    pub thread: String,
    /// Its id there, which tells the server that two asks are for the same tab.
    pub tab_id: String,
    pub url: String,
    /// It had none of the owner's log-ins, and is not to get them.
    pub private: bool,
}

/// `INCOGNITO_BROWSER_PROFILE_ID`.
pub const PRIVATE: &str = "incognito";

/// What is saved of the tabs that tells them apart: each one's id here, its id and its server's run,
/// and its address.
pub type Addresses = Vec<(u64, String, Option<String>, String)>;

/// What goes to a tab's stream, whose thread sleeps meanwhile; the stream ends once it is dropped.
struct Outgoing {
    messages: Option<mpsc::Sender<String>>,
    wake: Arc<Wake>,
}

impl Outgoing {
    fn send(&self, message: String) {
        if let Some(messages) = &self.messages {
            let _ = messages.send(message);
            self.wake.notify();
        }
    }
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        self.messages = None;
        self.wake.notify();
    }
}

/// The server tabs this client knows, by local id.
#[derive(Default)]
pub struct ServerBrowser {
    pub tabs: HashMap<u64, ServerTab>,
    /// `serverEpoch` and `revision` of what was applied (`applyPreviewServerEvent`).
    pub epoch: Option<String>,
    pub revision: u64,
    /// Reveal requests already handled.
    pub revealed: std::collections::HashSet<String>,
}

fn modifiers_of(bits: u32) -> u32 {
    // CDP and the stream share the bits: Alt 1, Ctrl 2, Meta 4, Shift 8.
    bits
}

impl ServerBrowser {
    pub fn id_of(&self, thread: &str, tab_id: &str) -> Option<u64> {
        self.tabs
            .iter()
            .find(|(_, t)| t.thread == thread && t.tab_id == tab_id)
            .map(|(id, _)| *id)
    }

    pub fn owns(&self, id: u64) -> bool {
        self.tabs.contains_key(&id)
    }

    /// Adds or updates a tab from its snapshot; returns its local id.
    pub fn upsert(&mut self, snapshot: &Value, next_id: &mut u64) -> Option<u64> {
        let thread = snapshot["threadId"].as_str()?.to_owned();
        let tab_id = snapshot["tabId"].as_str()?.to_owned();
        if let Some(id) = self.id_of(&thread, &tab_id) {
            if let Some(tab) = self.tabs.get_mut(&id) {
                tab.snapshot = snapshot.clone();
                tab.epoch = self.epoch.clone();
            }
            return Some(id);
        }
        *next_id += 1;
        let id = *next_id;
        self.tabs.insert(
            id,
            ServerTab {
                thread,
                tab_id,
                snapshot: snapshot.clone(),
                epoch: self.epoch.clone(),
                state: Default::default(),
                outgoing: None,
                size: None,
            },
        );
        Some(id)
    }

    /// A tab saved with the panels, by [`ServerBrowser::saved`].
    pub fn restore(&mut self, thread: &str, saved: &Value, next_id: &mut u64) -> Option<u64> {
        let status = json!({"_tag": "Idle", "url": saved["url"], "title": saved["title"]});
        let mut snapshot =
            json!({"threadId": thread, "tabId": saved["tabId"], "navStatus": status});
        if saved["private"] == true {
            snapshot["profileId"] = json!(PRIVATE);
        }
        let id = self.upsert(&snapshot, next_id)?;
        self.tabs.get_mut(&id)?.epoch = saved["epoch"].as_str().map(str::to_owned);
        Some(id)
    }

    /// The tab as it is saved: its address opens it again on a server that no longer has it.
    pub fn saved(&self, id: u64) -> Option<Value> {
        let tab = self.tabs.get(&id)?;
        let status = &tab.snapshot["navStatus"];
        Some(
            json!({"kind": "server-browser", "tabId": tab.tab_id, "epoch": tab.epoch,
            "url": status["url"], "title": status["title"], "private": !self.is_owners(id)}),
        )
    }

    /// Whether the owner opened the tab, with their profile: it may have their log-ins. An agent's
    /// has none, nor has one that was opened again after an agent's.
    pub fn is_owners(&self, id: u64) -> bool {
        self.tabs.get(&id).is_some_and(|tab| {
            tab.snapshot["automationOwner"].is_null() && tab.snapshot["profileId"] != PRIVATE
        })
    }

    /// Where each tab is, in order.
    pub fn addresses(&self) -> Addresses {
        let tabs = self.tabs.iter().map(|(id, tab)| {
            let url = tab.snapshot["navStatus"]["url"].as_str();
            let url = url.unwrap_or_default().to_owned();
            (*id, tab.tab_id.clone(), tab.epoch.clone(), url)
        });
        let mut all: Vec<_> = tabs.collect();
        all.sort_unstable();
        all
    }

    /// Whether the server's present run has the tab, as far as is known.
    pub fn present(&self, id: u64) -> bool {
        self.tabs
            .get(&id)
            .is_some_and(|tab| tab.epoch.is_some() && tab.epoch == self.epoch)
    }

    /// What opens a tab again, when the server that runs now lacks it.
    pub fn lost(&self, id: u64) -> Option<Lost> {
        let tab = self.tabs.get(&id)?;
        let url = tab.snapshot["navStatus"]["url"].as_str()?;
        let lost = self.epoch.is_some() && tab.epoch != self.epoch;
        let site = url.starts_with("http://") || url.starts_with("https://");
        (lost && site).then(|| Lost {
            thread: tab.thread.clone(),
            tab_id: tab.tab_id.clone(),
            url: url.to_owned(),
            private: !self.is_owners(id),
        })
    }

    /// Has a lost tab open at `url` when it comes back.
    pub fn aim(&mut self, id: u64, url: String) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.snapshot["navStatus"] = json!({"_tag": "Idle", "url": url, "title": ""});
        }
    }

    /// Another server is asked, or the same one after a while: its tabs are not known until it says
    /// what it has.
    pub fn leave(&mut self) {
        self.epoch = None;
        self.revision = 0;
        self.detach_all();
    }

    /// Ends the streams of the tabs. The one that is shown starts another.
    pub fn detach_all(&mut self) {
        self.tabs.values_mut().for_each(ServerTab::detach);
    }

    pub fn detach(&mut self, id: u64) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.detach();
        }
    }

    /// Whether the tab's stream ended for good.
    pub fn stopped(&self, id: u64) -> bool {
        self.state(id).is_some_and(|state| state.failure.is_some())
    }

    /// The tab `id`, opened again as `snapshot`. The other tab that an event may have made of it is
    /// given back, for its place to go.
    pub fn reopened(&mut self, id: u64, snapshot: &Value) -> Option<u64> {
        let thread = snapshot["threadId"].as_str()?;
        let tab_id = snapshot["tabId"].as_str()?;
        let twin = self.id_of(thread, tab_id).filter(|twin| *twin != id);
        if let Some(twin) = twin {
            self.tabs.remove(&twin);
        }
        let epoch = self.epoch.clone();
        let tab = self.tabs.get_mut(&id)?;
        *tab = ServerTab {
            thread: thread.to_owned(),
            tab_id: tab_id.to_owned(),
            snapshot: snapshot.clone(),
            epoch,
            state: Default::default(),
            outgoing: None,
            size: None,
        };
        twin
    }

    /// Forgets a tab and stops its stream.
    pub fn remove(&mut self, id: u64) -> Option<ServerTab> {
        self.tabs.remove(&id)
    }

    /// Opens the tab's stream if it has none, and the server has the tab.
    pub fn attach(&mut self, id: u64, server: &str, token: &str, ctx: &egui::Context) {
        if !self.present(id) {
            return;
        }
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if tab.outgoing.is_some() {
            return;
        }
        let Ok(mut url) = url::Url::parse(server.trim()) else {
            return;
        };
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        if url.set_scheme(scheme).is_err() {
            return;
        }
        url.set_path("/api/preview-stream/ws");
        url.query_pairs_mut()
            .clear()
            .append_pair("threadId", &tab.thread)
            .append_pair("tabId", &tab.tab_id)
            .append_pair("maxWidth", "3840")
            .append_pair("maxHeight", "2160");
        let Ok(wake) = Wake::new().map(Arc::new) else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        tab.outgoing = Some(Outgoing {
            messages: Some(sender),
            wake: wake.clone(),
        });
        let state = tab.state.clone();
        let token = Zeroizing::new(token.to_owned());
        let ctx = ctx.clone();
        std::thread::spawn(move || stream(url, token, state, receiver, &wake, ctx));
    }

    fn send(&self, id: u64, message: Value) {
        if let Some(outgoing) = self.tabs.get(&id).and_then(|t| t.outgoing.as_ref()) {
            outgoing.send(message.to_string());
        }
    }

    /// The page came into sight, or left it: a server from 0.1.17 on draws it only while it is seen.
    pub fn set_visible(&self, id: u64, visible: bool) {
        if let Some(mut state) = self.state(id) {
            // A stream that connects later tells it then.
            state.paused = !visible;
        }
        let kind = if visible { "resume" } else { "pause" };
        self.send(id, json!({"type": kind}));
    }

    /// Whether this client controls the tab (`controller === "you"`).
    pub fn controlling(&self, id: u64) -> bool {
        self.tabs.get(&id).is_some_and(|tab| {
            tab.state
                .lock()
                .is_ok_and(|s| s.control.as_ref().is_some_and(|c| c["controller"] == "you"))
        })
    }

    pub fn control(&self, id: u64) -> Option<Value> {
        self.tabs.get(&id)?.state.lock().ok()?.control.clone()
    }

    pub fn agent_pointer(&self, id: u64) -> Option<(f32, f32)> {
        let state = self.tabs.get(&id)?.state.lock().ok()?;
        state
            .pointer
            .filter(|(_, _, at)| at.elapsed() < Duration::from_secs(3))
            .map(|(x, y, _)| (x, y))
    }

    pub fn take_popup(&self, id: u64) -> Option<String> {
        self.tabs.get(&id)?.state.lock().ok()?.popup.take()
    }

    fn state(&self, id: u64) -> Option<std::sync::MutexGuard<'_, StreamState>> {
        self.tabs.get(&id)?.state.lock().ok()
    }

    pub fn select_menu(&self, id: u64) -> Option<SelectMenu> {
        self.state(id)?.menu.clone()
    }

    pub fn close_select_menu(&self, id: u64) {
        if let Some(mut state) = self.state(id) {
            state.menu = None;
        }
    }

    /// The owner chose the option `index` of the list `menu`.
    pub fn choose(&self, id: u64, menu: &str, index: usize) {
        self.close_select_menu(id);
        self.send(
            id,
            json!({"type": "selectMenu", "id": menu, "index": index}),
        );
    }

    pub fn file_chooser(&self, id: u64) -> Option<FileChooser> {
        self.state(id)?.chooser.clone()
    }

    /// Notes that the files the page asked for are being chosen; `end_chooser` ends it.
    pub fn busy_chooser(&self, id: u64) -> Option<Arc<Mutex<StreamState>>> {
        self.state(id)?.chooser.as_mut()?.busy = true;
        Some(self.tabs.get(&id)?.state.clone())
    }

    pub fn take_downloads(&self, id: u64) -> Vec<Download> {
        let state = self.state(id);
        state.map_or_else(Vec::new, |mut state| std::mem::take(&mut state.downloads))
    }

    /// The file that the tab's address led to, when the browser cannot show it.
    pub fn file_instead(&self, id: u64) -> Option<Download> {
        let status = &self.tabs.get(&id)?.snapshot["navStatus"];
        (status["_tag"] == "LoadFailed").then(|| asks::download(&status["download"]))?
    }

    /// Where the tab's files are asked for and given.
    pub fn place(&self, id: u64, server: &str, token: &str) -> Option<Place> {
        let tab = self.tabs.get(&id)?;
        Some(Place {
            server: server.to_owned(),
            token: Zeroizing::new(token.to_owned()),
            thread: tab.thread.clone(),
            tab: tab.tab_id.clone(),
        })
    }

    /// The tab as the page view and chrome read it.
    pub fn tab(&self, id: u64) -> Option<TabState> {
        let tab = self.tabs.get(&id)?;
        let state = tab.state.lock().ok()?;
        let status = &tab.snapshot["navStatus"];
        let failed = status["_tag"] == "LoadFailed";
        Some(TabState {
            url: status["url"].as_str().unwrap_or_default().to_owned(),
            title: status["title"].as_str().unwrap_or_default().to_owned(),
            loading: status["_tag"] == "Loading",
            can_go_back: tab.snapshot["canGoBack"] == true,
            can_go_forward: tab.snapshot["canGoForward"] == true,
            frame: state.frame.clone(),
            frame_seq: state.frame_seq,
            error: state.failure.clone().or_else(|| {
                failed.then(|| {
                    status["description"]
                        .as_str()
                        .unwrap_or("Could not open the page")
                        .to_owned()
                })
            }),
            display_size: state.viewport,
            ..Default::default()
        })
    }

    pub fn take_control(&self, id: u64, take: bool) {
        self.send(
            id,
            json!({"type": if take { "takeControl" } else { "releaseControl" }}),
        );
    }

    /// The dialog that the tab's page waits for.
    pub fn dialog(&self, id: u64) -> Option<Value> {
        let control = self.state(id)?.control.clone()?;
        Some(control["dialog"].clone()).filter(Value::is_object)
    }

    pub fn answer_dialog(&self, id: u64, answer: Value) {
        self.send(id, answer);
    }

    /// Whether the page hears the keyboard: this client controls it, and no dialog holds it.
    pub fn listens(&self, id: u64) -> bool {
        self.controlling(id) && self.dialog(id).is_none()
    }

    pub fn back(&self, id: u64) {
        self.send(id, json!({"type": "history", "delta": -1}));
    }
    pub fn forward(&self, id: u64) {
        self.send(id, json!({"type": "history", "delta": 1}));
    }
    pub fn reload(&self, id: u64) {
        self.send(id, json!({"type": "reload"}));
    }
    /// False when the page is not this client's to lead elsewhere.
    pub fn navigate(&self, id: u64, url: String) -> bool {
        let mine = self.controlling(id);
        if mine {
            self.send(id, json!({"type": "navigate", "url": url}));
        }
        mine
    }

    /// The page follows the panel's size while this client controls it.
    pub fn resize(&mut self, id: u64, width: u32, height: u32) {
        let controlling = self.controlling(id);
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let size = (width.clamp(100, 3840), height.clamp(100, 2160));
        if !controlling {
            // Who has it meanwhile gives it another.
            tab.size = None;
            return;
        }
        if tab.size == Some(size) {
            return;
        }
        tab.size = Some(size);
        self.send(
            id,
            json!({"type": "resize", "width": size.0, "height": size.1}),
        );
    }

    /// Asks for frames of the page in the panel's own `pixels`, whoever controls it. The server
    /// halves the size it is asked for while the page moves, so twice as much is asked.
    pub fn fit_frames(&self, id: u64, pixels: (f32, f32)) {
        // By steps: a panel being resized would otherwise start the stream again at each frame.
        let twice = |pixels: f32, most: u32| (2 * pixels as u32).next_multiple_of(256).min(most);
        let cap = (twice(pixels.0, 7680), twice(pixels.1, 4320));
        let Some(mut state) = self.state(id) else {
            return;
        };
        if !state.takes_cap || state.cap == Some(cap) || cap.0 == 0 || cap.1 == 0 {
            return;
        }
        state.cap = Some(cap);
        drop(state);
        self.send(
            id,
            json!({"type": "frameCap", "maxWidth": cap.0, "maxHeight": cap.1}),
        );
    }

    pub fn pointer(&self, id: u64, event: Pointer, bits: u32) {
        if !self.controlling(id) {
            return;
        }
        let modifiers = modifiers_of(bits);
        let message = match event {
            Pointer::Move { x, y, buttons } => {
                json!({"type": "mouse", "action": "move", "x": x, "y": y, "button": held(buttons), "buttons": buttons, "clickCount": 0, "modifiers": modifiers})
            }
            Pointer::Press {
                x,
                y,
                button,
                buttons,
                clicks,
            } => json!({"type": "mouse", "action": "down", "x": x, "y": y, "button": button,
                "buttons": buttons, "clickCount": clicks, "modifiers": modifiers}),
            Pointer::Release {
                x,
                y,
                button,
                buttons,
                clicks,
            } => json!({"type": "mouse", "action": "up", "x": x, "y": y, "button": button,
                "buttons": buttons, "clickCount": clicks, "modifiers": modifiers}),
            Pointer::Wheel { x, y, dx, dy } => {
                json!({"type": "wheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy, "modifiers": modifiers})
            }
        };
        self.send(id, message);
    }

    pub fn key(&self, id: u64, stroke: KeyStroke) {
        if !self.controlling(id) {
            return;
        }
        let mut message = json!({
            "type": "key",
            "action": if stroke.pressed { "down" } else { "up" },
            "key": stroke.key,
            "code": stroke.code,
            "keyCode": stroke.virtual_key,
            "modifiers": modifiers_of(stroke.modifiers),
        });
        if let Some(text) = stroke.text {
            message["text"] = json!(text);
        }
        self.send(id, message);
    }

    pub fn text(&self, id: u64, text: String) {
        if !self.controlling(id) {
            return;
        }
        for part in parts(&text) {
            self.send(id, json!({"type": "text", "text": part}));
        }
    }
}

/// The most that the server types at once, in UTF-16 units: it cuts what is longer.
const MOST_TYPED: usize = 10_000;

fn parts(mut text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    while !text.is_empty() {
        let mut units = 0;
        let end = text.char_indices().find(|(_, letter)| {
            units += letter.len_utf16();
            units > MOST_TYPED
        });
        let (part, rest) = text.split_at(end.map_or(text.len(), |(at, _)| at));
        parts.push(part);
        text = rest;
    }
    parts
}

/// The choice of files for `chooser` is over: the page was answered, or is still to be.
pub fn end_chooser(state: &Mutex<StreamState>, chooser: &str, answered: bool) {
    let Ok(mut state) = state.lock() else {
        return;
    };
    let ours = state.chooser.as_mut().filter(|asked| asked.id == chooser);
    if answered && ours.is_some() {
        state.chooser = None;
    } else if let Some(asked) = ours {
        asked.busy = false;
    }
}

/// The stream's connection loop: reconnects with backoff
/// (`min(500·2^n, 10000)` ms) until the tab is gone, the host lacks what
/// it needs, or the client drops the tab.
fn stream(
    url: url::Url,
    token: Zeroizing<String>,
    state: Arc<Mutex<StreamState>>,
    outgoing: mpsc::Receiver<String>,
    wake: &Wake,
    ctx: egui::Context,
) {
    let mut attempt = 0u32;
    let mut shown = 0;
    loop {
        let result = session(&url, &token, &state, &outgoing, wake, &ctx);
        if let Ok(mut state) = state.lock() {
            state.connected = false;
            // The server gives it anew with the connection, and nothing is for the page meanwhile.
            state.control = None;
            state.menu = None;
            state.chooser = None;
            state.takes_cap = false;
            state.cap = None;
            // It worked for a while.
            if state.frame_seq != shown {
                shown = state.frame_seq;
                attempt = 0;
            }
        }
        ctx.request_repaint();
        match result {
            Ok(()) => return,
            Err(Some(failure)) => {
                if let Ok(mut state) = state.lock() {
                    state.failure = Some(failure);
                }
                return;
            }
            Err(None) => {}
        }
        let delay = (500u64 << attempt.min(5)).min(10_000);
        attempt += 1;
        std::thread::sleep(Duration::from_millis(delay));
        // What was asked during the cut was for the page as it was then. A dropped tab closes the
        // channel: stop.
        loop {
            match outgoing.try_recv() {
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
    }
}

type Socket = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

/// One connection. `Ok`: the client dropped the tab; `Err(Some)`: a final
/// failure; `Err(None)`: try again.
fn session(
    url: &url::Url,
    token: &str,
    state: &Arc<Mutex<StreamState>>,
    outgoing: &mpsc::Receiver<String>,
    wake: &Wake,
    ctx: &egui::Context,
) -> Result<(), Option<String>> {
    let host = url
        .host_str()
        .ok_or(None)?
        .trim_matches(['[', ']'])
        .to_owned();
    let port = url.port_or_known_default().ok_or(None)?;
    let tcp = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|_| None)?
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(5)).ok())
        .ok_or(None)?;
    // A server that says nothing does not hold the handshake for ever.
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let mut request = url.as_str().into_client_request().map_err(|_| None)?;
    if !token.trim().is_empty() {
        let mut value = format!("Bearer {}", token.trim())
            .parse::<tungstenite::http::HeaderValue>()
            .map_err(|_| None)?;
        value.set_sensitive(true);
        request.headers_mut().insert("authorization", value);
    }
    let config = tungstenite::protocol::WebSocketConfig::default()
        .max_frame_size(Some(64 << 20))
        .max_message_size(Some(64 << 20));
    let (mut socket, _) = tungstenite::client_tls_with_config(request, tcp, Some(config), None)
        .map_err(|error| match error {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))
                if matches!(response.status().as_u16(), 401 | 403) =>
            {
                Some("This connection cannot watch the server's browser.".to_owned())
            }
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))
                if response.status().as_u16() == 404 =>
            {
                Some("The browser tab is gone.".to_owned())
            }
            _ => None,
        })?;
    let tcp = tcp_of(&socket).ok_or(None)?;
    // A copy of the descriptor, to wait on while the socket is read.
    let tcp = tcp.try_clone().map_err(|_| None)?;
    let blocking = |blocking: bool| tcp.set_nonblocking(!blocking).map_err(|_| None);
    blocking(false)?;
    let mut paused = false;
    if let Ok(mut state) = state.lock() {
        state.connected = true;
        state.failure = None;
        paused = state.paused;
    }
    if paused {
        blocking(true)?;
        let sent = socket.send(tungstenite::Message::text(r#"{"type":"pause"}"#));
        blocking(false)?;
        sent.map_err(|_| None)?;
    }
    // Why the server is about to close, in full: a closing reason is short.
    let mut said = None;
    loop {
        // What the panel asked for.
        loop {
            match outgoing.try_recv() {
                Ok(message) => {
                    blocking(true)?;
                    let sent = socket.send(tungstenite::Message::text(message));
                    blocking(false)?;
                    sent.map_err(|_| None)?;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = socket.close(None);
                    return Ok(());
                }
            }
        }
        match socket.read() {
            Ok(tungstenite::Message::Binary(data)) => {
                blocking(true)?;
                let sent = socket.send(tungstenite::Message::text(r#"{"type":"ack"}"#));
                blocking(false)?;
                sent.map_err(|_| None)?;
                if let Ok(image) =
                    image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg)
                {
                    let rgba = image.to_rgba8();
                    let frame = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    if let Ok(mut state) = state.lock() {
                        state.frame = Some(Arc::new(frame));
                        state.frame_seq += 1;
                    }
                    ctx.request_repaint();
                }
            }
            Ok(tungstenite::Message::Text(text)) => {
                if let Ok(message) = serde_json::from_str::<Value>(text.as_str()) {
                    match message["type"].as_str() {
                        Some("hostSetup") => said = Some(host_setup(&message)),
                        Some("unavailable") => {
                            said = message["message"].as_str().map(str::to_owned);
                        }
                        _ => apply(state, &message, ctx),
                    }
                }
            }
            Ok(tungstenite::Message::Close(frame)) => {
                let code = frame.as_ref().map_or(1005, |f| u16::from(f.code));
                let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                return Err(match code {
                    4404 => Some("The browser tab is gone.".to_owned()),
                    4500 => {
                        let unknown = "The server's browser is not available.";
                        let told = Some(reason).filter(|reason| !reason.is_empty());
                        said.or(told).or_else(|| Some(unknown.to_owned()))
                    }
                    4503 => {
                        let parsed = serde_json::from_str(&reason).unwrap_or_default();
                        said.or_else(|| Some(host_setup(&parsed)))
                    }
                    4401 | 1008 => {
                        Some("This connection cannot watch the server's browser.".to_owned())
                    }
                    _ => None,
                });
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                // All that came is read: until more does, or something is to be sent.
                wake.sleep(&tcp, None);
            }
            Err(_) => return Err(None),
        }
    }
}

/// `previewStreamHostSetupMessage`: what the server's machine lacks.
fn host_setup(parsed: &Value) -> String {
    let command = parsed["command"].as_str().unwrap_or_default();
    let what = match parsed["need"].as_str() {
        Some("sandbox") => "The server's browser needs its sandbox set up.",
        _ => "The server's browser is missing system libraries.",
    };
    if command.is_empty() {
        what.to_owned()
    } else {
        format!("{what} Run on the server: {command}")
    }
}

fn tcp_of(socket: &Socket) -> Option<&TcpStream> {
    match socket.get_ref() {
        tungstenite::stream::MaybeTlsStream::Plain(stream) => Some(stream),
        tungstenite::stream::MaybeTlsStream::Rustls(stream) => Some(stream.get_ref()),
        _ => None,
    }
}

/// A text message from the stream.
fn apply(state: &Arc<Mutex<StreamState>>, message: &Value, ctx: &egui::Context) {
    let Ok(mut state) = state.lock() else {
        return;
    };
    match message["type"].as_str() {
        Some("viewport") => {
            if let (Some(w), Some(h)) = (message["width"].as_f64(), message["height"].as_f64()) {
                state.viewport = Some((w as f32, h as f32));
            }
        }
        Some("control") => state.control = Some(message.clone()),
        Some("frameCapSupported") => state.takes_cap = true,
        Some("pointer") => {
            if let (Some(x), Some(y)) = (message["x"].as_f64(), message["y"].as_f64()) {
                state.pointer = Some((x as f32, y as f32, Instant::now()));
            }
        }
        Some("selectMenu") => state.menu = asks::select_menu(message),
        Some("selectMenuClosed") => {
            state.menu.take_if(|menu| message["id"] == menu.id.as_str());
        }
        Some("fileChooser") => state.chooser = asks::file_chooser(message),
        Some("fileChooserClosed") => {
            let closed = |chooser: &mut FileChooser| message["id"] == chooser.id.as_str();
            state.chooser.take_if(closed);
        }
        Some("download") => state.downloads.extend(asks::download(message)),
        Some("popup") => state.popup = message["tabId"].as_str().map(str::to_owned),
        Some("clipboard") => {
            if let Some(text) = message["text"].as_str() {
                ctx.copy_text(text.to_owned());
            }
        }
        _ => {}
    }
    ctx.request_repaint();
}

#[cfg(test)]
impl ServerBrowser {
    /// What the server says of the tab `id`, as its stream reads it.
    pub(crate) fn hear(&self, id: u64, message: &Value, ctx: &egui::Context) {
        apply(&self.tabs[&id].state, message, ctx);
    }

    /// What is sent to the tab `id` from now on, without a server.
    pub(crate) fn overhear(&mut self, id: u64) -> mpsc::Receiver<String> {
        let (sender, receiver) = mpsc::channel();
        self.tabs.get_mut(&id).expect("the tab").outgoing = Some(Outgoing {
            messages: Some(sender),
            wake: Arc::new(Wake::new().expect("an eventfd")),
        });
        receiver
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tab streamed by a server that this test plays.
    fn streamed() -> (ServerBrowser, u64, tungstenite::WebSocket<TcpStream>) {
        let (browser, id, socket, _) = listening();
        (browser, id, socket)
    }

    type Played = tungstenite::WebSocket<TcpStream>;

    /// The same, and where the client connects again.
    fn listening() -> (ServerBrowser, u64, Played, std::net::TcpListener) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let mut browser = ServerBrowser {
            epoch: Some("e1".into()),
            ..Default::default()
        };
        let snapshot = json!({"threadId": "a", "tabId": "tab"});
        let id = browser.upsert(&snapshot, &mut 0).unwrap();
        browser.attach(id, &address, "", &egui::Context::default());
        let mut socket = accepted(&listener);
        give_control(&mut socket);
        until(|| browser.controlling(id));
        (browser, id, socket, listener)
    }

    fn accepted(listener: &std::net::TcpListener) -> Played {
        let (stream, _) = listener.accept().unwrap();
        let patience = Some(Duration::from_secs(20));
        stream.set_read_timeout(patience).unwrap();
        tungstenite::accept(stream).unwrap()
    }

    fn give_control(socket: &mut Played) {
        let control = json!({"type": "control", "canOperate": true, "controller": "you"});
        let control = tungstenite::Message::text(control.to_string());
        socket.send(control).unwrap();
    }

    fn until(done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "too long");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn heard(socket: &mut Played) -> Value {
        serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap()
    }

    /// The frames follow the panel's own pixels, once the server says that it can, and again on
    /// another connection.
    #[test]
    fn the_frames_are_asked_in_the_panels_pixels() {
        let ctx = egui::Context::default();
        let mut browser = ServerBrowser::default();
        let snapshot = json!({"threadId": "a", "tabId": "tab"});
        let id = browser.upsert(&snapshot, &mut 0).expect("a tab");
        let sent = browser.overhear(id);
        browser.fit_frames(id, (1500.0, 1950.0));
        assert!(sent.try_recv().is_err(), "an older server is asked nothing");
        browser.hear(id, &json!({"type": "frameCapSupported"}), &ctx);
        browser.fit_frames(id, (1500.0, 1950.0));
        let asked: Value = serde_json::from_str(&sent.try_recv().expect("a size")).unwrap();
        // The server halves it while the page moves: no fewer pixels than the panel's then.
        assert_eq!(
            asked,
            json!({"type": "frameCap", "maxWidth": 3072, "maxHeight": 4096})
        );
        for pixels in [(1500.0, 1950.0), (1510.0, 1960.0), (0.0, 0.0)] {
            browser.fit_frames(id, pixels);
            assert!(sent.try_recv().is_err(), "{pixels:?}");
        }
        browser.fit_frames(id, (9000.0, 9000.0));
        let asked: Value = serde_json::from_str(&sent.try_recv().expect("a size")).unwrap();
        assert_eq!(
            asked,
            json!({"type": "frameCap", "maxWidth": 7680, "maxHeight": 4320})
        );
    }

    /// Keys typed while the link is cut are not for the page that comes back later.
    #[test]
    fn what_is_typed_during_a_cut_is_not_played_late() {
        let (browser, id, socket, listener) = listening();
        drop(socket);
        until(|| !browser.controlling(id));
        browser.text(id, "lost".into());
        // This one is sent whoever has control.
        browser.reload(id);
        let mut socket = accepted(&listener);
        give_control(&mut socket);
        until(|| browser.controlling(id));
        browser.text(id, "a".into());
        assert_eq!(heard(&mut socket), json!({"type": "text", "text": "a"}));
    }

    /// The link may be dead without a word: another is made, and the former has no say any more.
    #[test]
    fn a_tab_starts_another_stream() {
        let (mut browser, id, mut former, listener) = listening();
        browser.detach(id);
        assert!(!browser.controlling(id));
        let address = format!("http://{}", listener.local_addr().unwrap());
        browser.attach(id, &address, "", &egui::Context::default());
        let mut socket = accepted(&listener);
        give_control(&mut socket);
        until(|| browser.controlling(id));
        while former.read().is_ok_and(|message| !message.is_close()) {}
        browser.text(id, "a".into());
        assert_eq!(heard(&mut socket), json!({"type": "text", "text": "a"}));
    }

    /// Out of sight when the link comes back, a page is not drawn.
    #[test]
    fn a_page_out_of_sight_stays_so_on_another_connection() {
        let (browser, id, mut socket, listener) = listening();
        browser.set_visible(id, false);
        assert_eq!(heard(&mut socket), json!({"type": "pause"}));
        drop(socket);
        let mut socket = accepted(&listener);
        assert_eq!(heard(&mut socket), json!({"type": "pause"}));
        browser.set_visible(id, true);
        assert_eq!(heard(&mut socket), json!({"type": "resume"}));
    }

    #[test]
    fn a_server_without_a_browser_says_why() {
        use tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};
        for (code, message, told) in [
            (
                4500,
                json!({"type": "unavailable", "message": "It is being installed."}),
                "It is being installed.",
            ),
            (
                4503,
                json!({"type": "hostSetup", "need": "sandbox", "command": "a long command"}),
                "The server's browser needs its sandbox set up. Run on the server: a long command",
            ),
        ] {
            let (browser, id, mut socket) = streamed();
            let message = tungstenite::Message::text(message.to_string());
            socket.send(message).unwrap();
            let end = CloseFrame {
                code: CloseCode::from(code),
                reason: "short".into(),
            };
            socket.close(Some(end)).unwrap();
            until(|| browser.stopped(id));
            assert_eq!(browser.tab(id).unwrap().error.as_deref(), Some(told));
        }
    }

    /// What the owner types goes out at once, not after a wait for the next frame: each key here
    /// waits for the one before to arrive.
    #[test]
    fn a_key_goes_out_at_once() {
        let (browser, id, mut socket) = streamed();
        let start = Instant::now();
        for _ in 0..40 {
            browser.text(id, "a".into());
            let heard = socket.read().unwrap();
            let heard: Value = serde_json::from_str(heard.to_text().unwrap()).unwrap();
            assert_eq!(heard, json!({"type": "text", "text": "a"}));
        }
        // 40 waits of 30 ms made 1.2 s.
        let took = start.elapsed();
        assert!(took < Duration::from_millis(600), "{took:?}");
    }

    #[test]
    fn a_long_paste_goes_whole() {
        assert!(parts("").is_empty());
        assert_eq!(parts("été"), ["été"]);
        // An emoji counts for two, and is not cut.
        let long = format!("{}😀{}", "a".repeat(9_999), "é".repeat(10_001));
        let cut = parts(&long);
        assert_eq!(cut.concat(), long);
        let units: Vec<usize> = cut.iter().map(|p| p.encode_utf16().count()).collect();
        assert_eq!(units, [9_999, 10_000, 3]);
    }

    #[test]
    fn a_tab_that_is_closed_ends_its_stream() {
        let (mut browser, id, mut socket) = streamed();
        browser.remove(id);
        loop {
            match socket.read() {
                Ok(message) if message.is_close() => break,
                Ok(_) => {}
                Err(error) => panic!("{error}"),
            }
        }
    }

    /// The server times the link by an empty message, which is acknowledged as a frame is.
    #[test]
    fn a_probe_is_acknowledged() {
        let (_browser, _, mut socket) = streamed();
        socket
            .send(tungstenite::Message::binary(Vec::new()))
            .unwrap();
        assert_eq!(
            socket.read().unwrap().to_text().unwrap(),
            r#"{"type":"ack"}"#
        );
    }
}
