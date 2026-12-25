//! The preview browser behind the right panel's Browser tabs. Upstream's
//! desktop app shows previews in an Electron webview; egui cannot embed a
//! web view (and on Wayland no native one can sit inside its window), so a
//! headless Chromium-family browser renders each tab off screen and the
//! DevTools protocol carries its frames (`Page.startScreencast`) to the
//! panel and the panel's pointer and keys back to the page.
//!
//! The same browser draws the pages agents publish with `html_render` in the
//! chat (`crate::html_render`): such a tab reports its content height
//! through a binding, casts lossless frames for crisp text, and hands the
//! links its page opens to the client instead of opening them.
//!
//! The browser runs with a throwaway profile in the temporary directory,
//! never the user's own. It talks over `--remote-debugging-pipe` (file
//! descriptors 3 and 4, NUL-separated JSON), so it exits on its own once
//! the client goes away, crash included, even behind launcher scripts.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use eframe::egui;
use serde_json::{Value, json};

mod find;
mod guard;
#[cfg(test)]
mod reach_tests;

use find::Search;
pub use find::{Found, Outcome};
use guard::{Answer, Frames, Reach};

/// Chromium-family browsers that can run headless, by command name;
/// `T3_PREVIEW_BROWSER` names another.
const CANDIDATES: [&str; 9] = [
    "chromium",
    "chromium-browser",
    "google-chrome-stable",
    "google-chrome",
    "brave",
    "brave-browser",
    "brave-origin",
    "microsoft-edge",
    "vivaldi",
];

/// The preview browser's executable, if one is installed.
pub fn browser_binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("T3_PREVIEW_BROWSER") {
        return Some(PathBuf::from(path));
    }
    let paths = std::env::var_os("PATH")?;
    CANDIDATES.iter().find_map(|name| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|path| path.is_file())
    })
}

/// A pointer event on a page, in CSS pixels.
#[derive(Clone, Debug)]
pub enum Pointer {
    Move {
        x: f32,
        y: f32,
    },
    Press {
        x: f32,
        y: f32,
        button: &'static str,
        clicks: u32,
    },
    Release {
        x: f32,
        y: f32,
        button: &'static str,
        clicks: u32,
    },
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
}

/// A key on a page: its DOM `key` and `code`, Windows virtual key code and
/// the text it types, if any.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyStroke {
    pub key: String,
    pub code: String,
    pub virtual_key: u32,
    pub text: Option<String>,
    pub pressed: bool,
    /// It was down already: the keyboard repeats it.
    pub repeat: bool,
    /// CDP modifier bits: Alt 1, Ctrl 2, Meta 4, Shift 8.
    pub modifiers: u32,
}

enum Request {
    Open {
        tab: u64,
        url: Option<String>,
        render: bool,
    },
    Navigate {
        tab: u64,
        url: String,
    },
    History {
        tab: u64,
        offset: i64,
    },
    Reload {
        tab: u64,
    },
    Stop {
        tab: u64,
    },
    Resize {
        tab: u64,
        width: u32,
        height: u32,
        scale: f32,
    },
    Visible {
        tab: u64,
        visible: bool,
    },
    Pointer {
        tab: u64,
        event: Pointer,
        modifiers: u32,
    },
    Key {
        tab: u64,
        stroke: KeyStroke,
    },
    Text {
        tab: u64,
        text: String,
    },
    /// Replaces the page's document, keeping its URL (and so the base its
    /// relative links resolve against).
    SetContent {
        tab: u64,
        html: String,
    },
    /// A render tab whose document at `url` is `html`, served by the
    /// browser itself (`Fetch.fulfillRequest`), so the page takes `url`'s
    /// origin: an MCP app's host page.
    OpenApp {
        tab: u64,
        url: String,
        html: String,
        /// The address of the app's own document, and what it declared to reach (`_meta.ui.csp`).
        document: String,
        csp: Value,
    },
    /// Runs a script in the page (an MCP app host's message to its app).
    Evaluate {
        tab: u64,
        expression: String,
    },
    /// Marks the matches of a query on the page.
    Find {
        tab: u64,
        search: Search,
    },
    /// The element at a point, for the Design surface's comments.
    Inspect {
        tab: u64,
        x: f32,
        y: f32,
        pick: bool,
    },
    Close {
        tab: u64,
    },
    Shutdown,
}

/// What the engine thread waits on: the panel's requests and the
/// browser's messages.
enum Input {
    Panel(Request),
    Browser(String),
    Closed,
}

/// What the panel shows of a tab.
#[derive(Clone, Default)]
pub struct TabState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The latest frame and a counter that moves with each new one.
    pub frame: Option<Arc<egui::ColorImage>>,
    pub frame_seq: u64,
    /// The page's size in CSS pixels in the latest frame, which may hold more
    /// or fewer pixels than the screen gives the page.
    pub display_size: Option<(f32, f32)>,
    pub error: Option<String>,
    /// A render tab's content height in CSS pixels, as its page reports it.
    pub content_height: Option<f32>,
    /// The last address a render tab's page asked to go to or to open after a click, for the client
    /// to offer.
    pub links: Vec<String>,
    /// What the last search of the page found.
    pub found: Option<Found>,
    /// The element under the pointer while commenting (`ELEMENT_SCRIPT`).
    pub inspected: Option<Value>,
    /// Elements clicked while commenting, for the client to take.
    pub picked: Vec<Value>,
    /// Messages an MCP app posted to its host (`APP_BINDING`), for the
    /// client to take.
    pub app_messages: Vec<Value>,
}

/// The running preview browser.
pub struct Preview {
    commands: Sender<Input>,
    tabs: Arc<Mutex<HashMap<u64, TabState>>>,
    pub failure: Arc<Mutex<Option<String>>>,
    /// The origin the browser was started to take for a safe one (`guard::plain_origin`).
    origin: Option<String>,
    /// Joined on drop, so the browser and its profile are gone before the
    /// client exits.
    engine: Option<std::thread::JoinHandle<()>>,
}

impl Preview {
    /// Starts the browser for the pages of the Pluto server at `server`.
    pub fn start(ctx: egui::Context, server: &str) -> Self {
        Self::start_with(ctx, server, Vec::new())
    }

    /// The same, with `switches` of the browser's own besides.
    fn start_with(ctx: egui::Context, server: &str, switches: Vec<String>) -> Self {
        let switches = [self::switches(ctx.pixels_per_point(), server), switches].concat();
        let (commands, inbox) = mpsc::channel();
        let tabs = Arc::new(Mutex::new(HashMap::new()));
        let failure = Arc::new(Mutex::new(None));
        let (shared, failed, browser) = (tabs.clone(), failure.clone(), commands.clone());
        let engine = std::thread::spawn(move || {
            if let Err(error) = run(inbox, browser, &shared, &ctx, &switches) {
                if let Ok(mut failure) = failed.lock() {
                    *failure = Some(error);
                }
                ctx.request_repaint();
            }
        });
        Self {
            commands,
            tabs,
            failure,
            origin: guard::plain_origin(server),
            engine: Some(engine),
        }
    }

    /// Whether the pages of `server` load in this browser. One it was not started for may not.
    pub fn serves(&self, server: &str) -> bool {
        let origin = guard::plain_origin(server);
        origin.is_none() || origin == self.origin
    }

    pub fn tab(&self, tab: u64) -> Option<TabState> {
        self.tabs.lock().ok()?.get(&tab).cloned()
    }

    fn send(&self, command: Request) {
        let _ = self.commands.send(Input::Panel(command));
    }

    pub fn open(&self, tab: u64, url: Option<String>) {
        self.send(Request::Open {
            tab,
            url,
            render: false,
        });
    }
    /// A tab for a published page (`html_render`) at `url`.
    pub fn open_render(&self, tab: u64, url: String) {
        self.send(Request::Open {
            tab,
            url: Some(url),
            render: true,
        });
    }
    /// Shows `html` in place of the tab's document, at the same URL.
    pub fn set_content(&self, tab: u64, html: String) {
        self.send(Request::SetContent { tab, html });
    }
    /// Asks for the element at `(x, y)` (CSS pixels): it becomes the tab's
    /// `inspected` element, and also joins `picked` when `pick`.
    pub fn inspect(&self, tab: u64, x: f32, y: f32, pick: bool) {
        self.send(Request::Inspect { tab, x, y, pick });
    }
    /// The elements clicked since the last call.
    pub fn take_picked(&self, tab: u64) -> Vec<Value> {
        self.tabs
            .lock()
            .ok()
            .and_then(|mut tabs| {
                tabs.get_mut(&tab)
                    .map(|state| std::mem::take(&mut state.picked))
            })
            .unwrap_or_default()
    }
    /// A render tab for an MCP app: `html`, shown as the document at `url`, frames the app's own at
    /// `document`, which reaches what `csp`, its `_meta.ui.csp`, declares.
    pub fn open_app(&self, tab: u64, url: String, html: String, document: String, csp: Value) {
        self.send(Request::OpenApp {
            tab,
            url,
            html,
            document,
            csp,
        });
    }
    /// Runs `expression` in the tab's page.
    pub fn evaluate(&self, tab: u64, expression: String) {
        self.send(Request::Evaluate { tab, expression });
    }
    /// Marks the matches of `query` on the tab's page and goes `step` from the match `from`, or to
    /// the first in view when it is 0; an empty query takes the marks away. The answer comes in the
    /// tab's `found`, with `asked`.
    pub fn find(&self, tab: u64, asked: u64, query: String, from: usize, step: i64) {
        let search = Search {
            asked,
            query,
            from,
            step,
        };
        self.send(Request::Find { tab, search });
    }
    /// The messages an MCP app posted since the last call.
    pub fn take_app_messages(&self, tab: u64) -> Vec<Value> {
        self.tabs
            .lock()
            .ok()
            .and_then(|mut tabs| {
                tabs.get_mut(&tab)
                    .map(|state| std::mem::take(&mut state.app_messages))
            })
            .unwrap_or_default()
    }
    /// The links a render tab's page opened since the last call.
    pub fn take_links(&self, tab: u64) -> Vec<String> {
        self.tabs
            .lock()
            .ok()
            .and_then(|mut tabs| {
                tabs.get_mut(&tab)
                    .map(|state| std::mem::take(&mut state.links))
            })
            .unwrap_or_default()
    }
    pub fn navigate(&self, tab: u64, url: String) {
        self.send(Request::Navigate { tab, url });
    }
    pub fn back(&self, tab: u64) {
        self.send(Request::History { tab, offset: -1 });
    }
    pub fn forward(&self, tab: u64) {
        self.send(Request::History { tab, offset: 1 });
    }
    pub fn reload(&self, tab: u64) {
        self.send(Request::Reload { tab });
    }
    pub fn stop(&self, tab: u64) {
        self.send(Request::Stop { tab });
    }
    pub fn resize(&self, tab: u64, width: u32, height: u32, scale: f32) {
        self.send(Request::Resize {
            tab,
            width,
            height,
            scale,
        });
    }
    pub fn set_visible(&self, tab: u64, visible: bool) {
        self.send(Request::Visible { tab, visible });
    }
    pub fn pointer(&self, tab: u64, event: Pointer, modifiers: u32) {
        self.send(Request::Pointer {
            tab,
            event,
            modifiers,
        });
    }
    pub fn key(&self, tab: u64, stroke: KeyStroke) {
        self.send(Request::Key { tab, stroke });
    }
    pub fn text(&self, tab: u64, text: String) {
        self.send(Request::Text { tab, text });
    }
    pub fn close(&self, tab: u64) {
        self.send(Request::Close { tab });
    }
}

/// A preview without a browser: a test writes what its pages show, and reads what was asked of them.
#[cfg(test)]
pub(crate) struct FakeBrowser {
    inbox: mpsc::Receiver<Input>,
    tabs: Arc<Mutex<HashMap<u64, TabState>>>,
}

#[cfg(test)]
impl FakeBrowser {
    pub(crate) fn new() -> (Preview, Self) {
        Self::serving("")
    }

    /// The browser of the pages of `server`.
    pub(crate) fn serving(server: &str) -> (Preview, Self) {
        let (commands, inbox) = mpsc::channel();
        let tabs = Arc::default();
        let browser = Self {
            inbox,
            tabs: Arc::clone(&tabs),
        };
        let preview = Preview {
            commands,
            tabs,
            failure: Arc::default(),
            origin: guard::plain_origin(server),
            engine: None,
        };
        (preview, browser)
    }

    /// The MCP app in the tab `tab` posts `message` to its host.
    pub(crate) fn post(&self, tab: u64, message: Value) {
        let mut tabs = self.tabs.lock().expect("the tabs");
        tabs.entry(tab).or_default().app_messages.push(message);
    }

    /// Changes what the tab `tab` shows.
    pub(crate) fn change(&self, tab: u64, change: impl FnOnce(&mut TabState)) {
        change(self.tabs.lock().expect("the tabs").entry(tab).or_default());
    }

    /// The searches asked for since the last call (`Preview::find`), the other requests forgotten.
    pub(crate) fn searches(&self) -> Vec<(u64, String, usize, i64)> {
        let asked = self.inbox.try_iter().filter_map(|input| match input {
            Input::Panel(Request::Find { search, .. }) => {
                Some((search.asked, search.query, search.from, search.step))
            }
            _ => None,
        });
        asked.collect()
    }

    /// Whether the pointer was pressed on a page since the last call.
    pub(crate) fn pressed(&self) -> bool {
        let pressed = |input: &Input| {
            matches!(
                input,
                Input::Panel(Request::Pointer {
                    event: Pointer::Press { .. },
                    ..
                })
            )
        };
        // Each is read, not only those up to the first press.
        self.inbox.try_iter().filter(pressed).count() > 0
    }

    /// What the pointer did on each tab's page since the last call.
    pub(crate) fn pointers(&self) -> Vec<(u64, Pointer)> {
        let pointers = self.inbox.try_iter().filter_map(|input| match input {
            Input::Panel(Request::Pointer { tab, event, .. }) => Some((tab, event)),
            _ => None,
        });
        pointers.collect()
    }

    /// The keys pressed and let go since the last call.
    pub(crate) fn keys(&self) -> Vec<KeyStroke> {
        let keys = self.inbox.try_iter().filter_map(|input| match input {
            Input::Panel(Request::Key { stroke, .. }) => Some(stroke),
            _ => None,
        });
        keys.collect()
    }

    /// The addresses gone to since the last call.
    pub(crate) fn visited(&self) -> Vec<String> {
        let inputs = self.inbox.try_iter();
        let gone_to = inputs.filter_map(|input| match input {
            Input::Panel(Request::Navigate { url, .. }) => Some(url),
            Input::Panel(Request::Open { url, .. }) => url,
            _ => None,
        });
        gone_to.collect()
    }

    /// The sizes asked for and the scripts run since the last call, in order.
    pub(crate) fn asked(&self) -> (Vec<(u32, u32)>, Vec<String>) {
        let (mut sizes, mut scripts) = (Vec::new(), Vec::new());
        for input in self.inbox.try_iter() {
            match input {
                Input::Panel(Request::Resize { width, height, .. }) => sizes.push((width, height)),
                Input::Panel(Request::Evaluate { expression, .. }) => scripts.push(expression),
                Input::Panel(Request::OpenApp { tab, .. }) => {
                    let mut tabs = self.tabs.lock().expect("the tabs");
                    tabs.entry(tab).or_default();
                }
                _ => {}
            }
        }
        (sizes, scripts)
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.send(Request::Shutdown);
        if let Some(engine) = self.engine.take() {
            let _ = engine.join();
        }
    }
}

/// A tab's page: its DevTools target and session, and its viewport.
struct Page {
    target: String,
    session: String,
    /// The address it goes to once set up, and how many of its settings are not answered yet.
    first: Option<String>,
    unset: usize,
    viewport: Option<(u32, u32, f32)>,
    visible: bool,
    casting: bool,
    /// How many cast frames were shown, to tell one that came before a still.
    casts: u64,
    /// What a render tab's page may reach: such a page has lossless frames, a height binding and no
    /// windows. None for a browser's tab, which goes where the owner sends it.
    reach: Option<Arc<Reach>>,
    /// When the owner last clicked or pressed a key on it.
    used: Option<Instant>,
}

/// How long after a click a page's window or link is taken for what was clicked.
const CLICKED: Duration = Duration::from_secs(2);

impl Page {
    /// The address `url` that the page asked for, when the owner can be asked about it: it comes
    /// from their click, and leads to a site.
    fn offered(&self, url: &str) -> Option<String> {
        let clicked = self.used.is_some_and(|used| used.elapsed() < CLICKED);
        let site = url.starts_with("http://") || url.starts_with("https://");
        (clicked && site).then(|| url.to_owned())
    }

    /// The page's size in CSS pixels, once its area gave it one.
    fn size(&self) -> Option<(f32, f32)> {
        self.viewport
            .map(|(width, height, _)| (width as f32, height as f32))
    }
}

/// Describes the element at a viewport point: its box, a selector, its
/// HTML and its notable computed styles (the fields of upstream's
/// `ElementContextDetails`), and the text it shows.
const ELEMENT_SCRIPT: &str = r#"(function(x,y){var el=document.elementFromPoint(x,y);if(!el)return null;var r=el.getBoundingClientRect();function sel(e){var parts=[];while(e&&e.nodeType===1&&parts.length<5){if(e.id){parts.unshift('#'+CSS.escape(e.id));break;}var s=e.tagName.toLowerCase()+Array.from(e.classList).slice(0,2).map(function(c){return '.'+CSS.escape(c);}).join('');var p=e.parentElement;if(p){var same=Array.from(p.children).filter(function(c){return c.tagName===e.tagName;});if(same.length>1)s+=':nth-of-type('+(same.indexOf(e)+1)+')';}parts.unshift(s);if(e===document.body)break;e=p;}return parts.join(' > ');}var cs=getComputedStyle(el);var keys=['display','position','width','height','margin','padding','gap','font-family','font-size','font-weight','line-height','color','background-color','background-image','border','border-radius','box-shadow','text-align','grid-template-columns','flex-direction','justify-content','align-items'];var styles=keys.map(function(k){var v=cs.getPropertyValue(k);return v&&v!=='none'&&v!=='normal'&&v!=='auto'&&v!=='0px'&&v!=='rgba(0, 0, 0, 0)'?k+': '+v+';':'';}).filter(Boolean).join('\n');var html=el.outerHTML;if(html.length>4000)html=html.slice(0,3999)+'…';var text=(el.innerText||el.textContent||'').replace(/\s+/g,' ').trim().slice(0,80);return {x:r.left,y:r.top,width:r.width,height:r.height,tag:el.tagName.toLowerCase(),selector:sel(el),html:html,styles:styles,text:text,title:document.title||null};})"#;

/// The binding a render tab's page reports its content height through.
const HEIGHT_BINDING: &str = "__plutoContentHeight";

/// Lets a page, a frame or a worker that waits before it runs go on.
const RESUME: &str = "Runtime.runIfWaitingForDebugger";

/// The binding an MCP app's host page relays the app's messages through
/// (`crate::ui::mcp_apps`).
pub const APP_BINDING: &str = "__plutoMcpApp";

/// A tab on its way to its page.
struct Opening {
    tab: u64,
    url: Option<String>,
    reach: Option<Arc<Reach>>,
}

/// A browser context of the render tabs, by its settings (`Reach::context`).
enum Context {
    /// Asked for, with the tabs that wait for it.
    Awaited(Vec<Opening>),
    Ready(String),
}

fn encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Reports the content height as the server measures it and as the
/// render bootstrap reports it to a framed client (`size-changed`): the
/// scroll height once the page overflows, else the document's own height.
const HEIGHT_SCRIPT: &str = r#"(function(){if(window!==window.top)return;var h;function z(){var r=document.documentElement;if(!r||!window.__plutoContentHeight)return;var v=Math.ceil(r.scrollHeight>r.clientHeight?r.scrollHeight:r.getBoundingClientRect().height);if(v===h)return;h=v;window.__plutoContentHeight(String(v));}if(window.ResizeObserver){var o=new ResizeObserver(z);document.addEventListener("DOMContentLoaded",function(){o.observe(document.documentElement);if(document.body)o.observe(document.body);z();});}window.addEventListener("load",z);})();"#;

/// The headless browser process and its temporary profile.
struct Process {
    child: Child,
    /// Dropped after `drop` below has stopped the browser that writes in it.
    _profile: Profile,
}

impl Drop for Process {
    fn drop(&mut self) {
        // The launcher script may have forked the browser: its group goes.
        // SAFETY: `kill` touches no memory of ours; the group is the child's own (`setpgid` below).
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The browser's temporary profile, removed when dropped: on any failure to start, or with its
/// `Process`.
struct Profile(PathBuf);

impl Profile {
    /// A fresh, empty profile.
    fn create() -> Result<Self, String> {
        let path = profile_path();
        let _ = std::fs::remove_dir_all(&path);
        let profile = Self(path);
        let folder = profile.0.join("Default");
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(folder.join("Preferences"), guard::PREFERENCES))
            .map_err(|_| "Could not create the preview profile")?;
        Ok(profile)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The temporary profile's path, another at each call: a browser may start while the last one of
/// this process stops.
fn profile_path() -> PathBuf {
    static STARTED: AtomicU64 = AtomicU64::new(0);
    let nth = STARTED.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("pluto-preview-{}-{nth}", std::process::id()))
}

/// A pipe's read and write ends, closed when dropped.
fn pipe() -> Result<(OwnedFd, OwnedFd), String> {
    let mut fds = [0; 2];
    // SAFETY: `fds` is the array of two descriptors `pipe2` writes.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err("Could not open the preview pipe".into());
    }
    // SAFETY: `pipe2` just opened both descriptors, and nothing else owns them.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

/// Starts the browser; returns it, the pipe it reads commands from and
/// the pipe it answers on.
fn launch(switches: &[String]) -> Result<(Process, File, File), String> {
    let binary = browser_binary().ok_or("No Chromium-based browser was found")?;
    start(&binary, switches, Profile::create()?)
}

/// The browser's switches, for a window drawn at `scale` and the pages of `server`.
///
/// Chromium casts at the scale it started with, whatever scale a page is given after: without the
/// switch, a page at 1.5 is cast at 1 and its text blurs. A window moved to a denser screen keeps
/// the first screen's detail while its page moves.
fn switches(scale: f32, server: &str) -> Vec<String> {
    let mut switches = [
        "--no-first-run",
        "--no-default-browser-check",
        "--mute-audio",
        "--disable-background-networking",
        "--disable-sync",
        // Nothing is asked of Google that no page asked for: without these, Chromium asks for the
        // updates of its parts, and for the accounts signed in, each time it starts.
        "--disable-component-update",
        "--gaia-url=http://127.0.0.1:9",
    ]
    .map(String::from)
    .to_vec();
    switches.push(format!("--force-device-scale-factor={scale}"));
    if let Some(origin) = guard::plain_origin(server) {
        switches.push(format!(
            "--unsafely-treat-insecure-origin-as-secure={origin}"
        ));
    }
    switches
}

/// Starts `binary` headless on `profile`. Whatever fails, the profile and the pipes'
/// descriptors are released.
fn start(
    binary: &std::path::Path,
    switches: &[String],
    profile: Profile,
) -> Result<(Process, File, File), String> {
    let (commands_read, commands_write) = pipe()?;
    let (answers_read, answers_write) = pipe()?;
    let mut command = Command::new(binary);
    command
        .arg("--headless=new")
        .arg("--remote-debugging-pipe")
        .arg(format!("--user-data-dir={}", profile.0.display()))
        .args(switches)
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (child_commands, child_answers) = (commands_read.as_raw_fd(), answers_write.as_raw_fd());
    // SAFETY: the closure runs in the child between fork and exec, so it only calls
    // async-signal-safe functions (setpgid, prctl, fcntl, dup2, close, errno) and allocates
    // nothing. The two descriptors it reads stay open in the parent until `spawn` returns.
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(move || {
            // Its own process group, so the whole tree can be stopped.
            libc::setpgid(0, 0);
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            // The DevTools pipe: commands on fd 3, answers on fd 4. The ends
            // move above both first: one may already be fd 3 or 4, where
            // dup2 would keep its close-on-exec flag (or clobber the other).
            let commands = libc::fcntl(child_commands, libc::F_DUPFD, 10);
            let answers = libc::fcntl(child_answers, libc::F_DUPFD, 10);
            if commands < 0
                || answers < 0
                || libc::dup2(commands, 3) < 0
                || libc::dup2(answers, 4) < 0
            {
                return Err(std::io::Error::last_os_error());
            }
            libc::close(commands);
            libc::close(answers);
            Ok(())
        });
    }
    let child = command.spawn();
    // The child holds its own copies now; ours close here, whether it started or not.
    drop((commands_read, answers_write));
    let child = child.map_err(|_| format!("Could not start {}", binary.display()))?;
    let process = Process {
        child,
        _profile: profile,
    };
    Ok((
        process,
        File::from(commands_write),
        File::from(answers_read),
    ))
}

/// A DevTools connection: requests by id and their purpose.
struct Devtools {
    pipe: File,
    next_id: u64,
    pending: HashMap<u64, Pending>,
}

enum Pending {
    /// The render tabs' context with these settings.
    Context {
        settings: String,
    },
    Created(Opening),
    Attached {
        opening: Opening,
        target: String,
    },
    /// A setting of a new page, which loads nothing before all are answered.
    Setting {
        tab: u64,
    },
    /// The body of a document paused in `session`, which its answer gives back with its policy.
    Body {
        session: String,
        reach: Arc<Reach>,
        paused: Value,
    },
    History {
        tab: u64,
        offset: i64,
    },
    /// A still of a page whose screencast just started: Chromium only casts
    /// frames it paints from then on, so a page already painted sends none.
    Still {
        tab: u64,
        /// The page's `casts` when it was asked for.
        casts: u64,
        /// The page's size in CSS pixels.
        size: (f32, f32),
    },
    Inspect {
        tab: u64,
        pick: bool,
    },
    /// The world that `search` runs in.
    FindWorld {
        tab: u64,
        search: Search,
    },
    Find {
        tab: u64,
        asked: u64,
    },
    Ignore,
}

impl Devtools {
    /// Whether a still of the tab's page is yet to come.
    fn awaits_still(&self, tab: u64) -> bool {
        let mut pending = self.pending.values();
        pending.any(|pending| matches!(pending, Pending::Still { tab: of, .. } if *of == tab))
    }

    fn send(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
        pending: Pending,
    ) -> Result<(), String> {
        self.next_id += 1;
        let mut message = json!({"id": self.next_id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        self.pending.insert(self.next_id, pending);
        let mut bytes = message.to_string().into_bytes();
        bytes.push(0);
        self.pipe
            .write_all(&bytes)
            .map_err(|_| "The preview browser closed".to_owned())
    }
}

/// Creates the target of a tab, in its context if it has one.
fn create(devtools: &mut Devtools, opening: Opening, context: Option<&str>) -> Result<(), String> {
    let mut params = json!({"url": "about:blank"});
    if let Some(context) = context {
        params["browserContextId"] = json!(context);
    }
    devtools.send(
        None,
        "Target.createTarget",
        params,
        Pending::Created(opening),
    )
}

/// Opens a tab: in the browser's own context, or for a render tab in the one that lets it reach
/// what it may, created if none has these settings yet.
fn open(
    devtools: &mut Devtools,
    contexts: &mut HashMap<String, Context>,
    opening: Opening,
) -> Result<(), String> {
    let Some(reach) = &opening.reach else {
        return create(devtools, opening, None);
    };
    let settings = reach.context();
    let key = settings.to_string();
    match contexts.get_mut(&key) {
        Some(Context::Ready(context)) => create(devtools, opening, Some(context.as_str())),
        Some(Context::Awaited(waiting)) => {
            waiting.push(opening);
            Ok(())
        }
        None => {
            contexts.insert(key.clone(), Context::Awaited(vec![opening]));
            devtools.send(
                None,
                "Target.createBrowserContext",
                settings,
                Pending::Context { settings: key },
            )
        }
    }
}

/// What holds a render tab's page, or one of its frames, to what it may reach.
fn holds() -> Vec<(&'static str, Value)> {
    let patterns = json!([
        {"urlPattern": "*", "requestStage": "Request"},
        {"urlPattern": "*", "resourceType": "Document", "requestStage": "Response"},
    ]);
    vec![
        ("Page.enable", json!({})),
        ("Fetch.enable", json!({"patterns": patterns})),
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": guard::WITHOUT_CALLS, "runImmediately": true}),
        ),
        // Its frames and workers, each held in its turn.
        (
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true}),
        ),
    ]
}

/// Sets up a new tab's page in `session`. It goes to its address once Chromium has answered every
/// setting: sent along with them, the first document would load before they hold it.
fn begin(
    devtools: &mut Devtools,
    opening: Opening,
    target: String,
    session: String,
) -> Result<Page, String> {
    let Opening { tab, url, reach } = opening;
    let mut settings = Vec::new();
    if reach.is_some() {
        settings.extend(holds());
        settings.extend([
            // The client draws dark appearances only.
            (
                "Emulation.setEmulatedMedia",
                json!({"features": [{"name": "prefers-color-scheme", "value": "dark"}]}),
            ),
            ("Runtime.addBinding", json!({"name": HEIGHT_BINDING})),
            ("Runtime.addBinding", json!({"name": APP_BINDING})),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": HEIGHT_SCRIPT}),
            ),
            ("Runtime.enable", json!({})),
        ]);
    } else {
        settings.push(("Page.enable", json!({})));
    }
    settings.push((RESUME, json!({})));
    let unset = settings.len();
    for (method, params) in settings {
        devtools.send(Some(&session), method, params, Pending::Setting { tab })?;
    }
    Ok(Page {
        target,
        session,
        first: url,
        unset,
        viewport: None,
        visible: true,
        casting: false,
        casts: 0,
        reach,
        used: None,
    })
}

fn run(
    inbox: Receiver<Input>,
    browser: Sender<Input>,
    tabs: &Mutex<HashMap<u64, TabState>>,
    ctx: &egui::Context,
    switches: &[String],
) -> Result<(), String> {
    let (_process, pipe, answers) = launch(switches)?;
    drive(pipe, answers, inbox, browser, tabs, ctx)
}

/// Carries the panel's requests to a browser that reads them on `pipe` and answers on `answers`,
/// until either is gone.
fn drive(
    pipe: File,
    answers: File,
    inbox: Receiver<Input>,
    browser: Sender<Input>,
    tabs: &Mutex<HashMap<u64, TabState>>,
    ctx: &egui::Context,
) -> Result<(), String> {
    // The browser's messages, one per NUL-terminated chunk.
    std::thread::spawn(move || {
        let mut reader = BufReader::new(answers);
        let mut chunk = Vec::new();
        loop {
            chunk.clear();
            match reader.read_until(0, &mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    chunk.pop_if(|b| *b == 0);
                    let text = String::from_utf8_lossy(&chunk).into_owned();
                    if browser.send(Input::Browser(text)).is_err() {
                        return;
                    }
                }
            }
        }
        let _ = browser.send(Input::Closed);
    });
    let mut devtools = Devtools {
        pipe,
        next_id: 0,
        pending: HashMap::new(),
    };
    devtools.send(
        None,
        "Target.setDiscoverTargets",
        json!({"discover": true}),
        Pending::Ignore,
    )?;
    // Every page waits before it loads, so that a window a render tab opens never does.
    devtools.send(
        None,
        "Target.setAutoAttach",
        json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true,
            "filter": [{"type": "page"}]}),
        Pending::Ignore,
    )?;
    let mut pages: HashMap<u64, Page> = HashMap::new();
    let mut frames = Frames::default();
    // The sessions of the tabs' pages that wait to be set up, by target.
    let mut arrived: HashMap<String, String> = HashMap::new();
    // The render tabs' contexts, by their settings.
    let mut contexts: HashMap<String, Context> = HashMap::new();
    let update = |tab: u64, f: &mut dyn FnMut(&mut TabState)| {
        if let Ok(mut tabs) = tabs.lock() {
            f(tabs.entry(tab).or_default());
        }
        ctx.request_repaint();
    };
    loop {
        let message = match inbox.recv() {
            Ok(Input::Browser(text)) => text,
            Ok(Input::Closed) => return Err("The preview browser closed".into()),
            Ok(Input::Panel(Request::Shutdown)) | Err(_) => return Ok(()),
            // Requests from the panel.
            Ok(Input::Panel(command)) => {
                let session_of = |pages: &HashMap<u64, Page>, tab: u64| {
                    pages.get(&tab).map(|p| p.session.clone())
                };
                match command {
                    Request::OpenApp {
                        tab,
                        url,
                        html,
                        document,
                        csp,
                    } => {
                        update(tab, &mut |state| state.loading = true);
                        let reach = Some(Arc::new(Reach::App {
                            host: url.clone(),
                            html,
                            document,
                            csp,
                        }));
                        let url = Some(url);
                        let opening = Opening { tab, url, reach };
                        open(&mut devtools, &mut contexts, opening)?;
                    }
                    Request::Open { tab, url, render } => {
                        update(tab, &mut |state| state.loading = url.is_some());
                        let page = url.as_deref().filter(|_| render);
                        let reach = page.map(|url| Arc::new(Reach::page(url)));
                        let opening = Opening { tab, url, reach };
                        open(&mut devtools, &mut contexts, opening)?;
                    }
                    Request::Navigate { tab, url } => {
                        // Another page of the same tab is held to its own folder.
                        if let Some(page) = pages.get_mut(&tab)
                            && matches!(page.reach.as_deref(), Some(Reach::Page { .. }))
                        {
                            page.reach = Some(Arc::new(Reach::page(&url)));
                        }
                        if let Some(page) = pages.get_mut(&tab)
                            && page.unset > 0
                        {
                            page.first = Some(url);
                        } else if let Some(session) = session_of(&pages, tab) {
                            update(tab, &mut |state| {
                                state.loading = true;
                                state.error = None;
                            });
                            devtools.send(
                                Some(&session),
                                "Page.navigate",
                                json!({"url": url}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::History { tab, offset } => {
                        if let Some(session) = session_of(&pages, tab) {
                            devtools.send(
                                Some(&session),
                                "Page.getNavigationHistory",
                                json!({}),
                                Pending::History { tab, offset },
                            )?;
                        }
                    }
                    Request::Reload { tab } => {
                        if let Some(session) = session_of(&pages, tab) {
                            devtools.send(
                                Some(&session),
                                "Page.reload",
                                json!({}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::Stop { tab } => {
                        if let Some(session) = session_of(&pages, tab) {
                            devtools.send(
                                Some(&session),
                                "Page.stopLoading",
                                json!({}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::Resize {
                        tab,
                        width,
                        height,
                        scale,
                    } => {
                        if let Some(page) = pages.get_mut(&tab) {
                            if page.viewport == Some((width, height, scale)) {
                                continue;
                            }
                            page.viewport = Some((width, height, scale));
                            let session = page.session.clone();
                            devtools.send(
                            Some(&session),
                            "Emulation.setDeviceMetricsOverride",
                            json!({"width": width, "height": height, "deviceScaleFactor": scale, "mobile": false}),
                            Pending::Ignore,
                        )?;
                            cast(&mut devtools, page, true)?;
                            still(&mut devtools, page, tab)?;
                        }
                    }
                    Request::Visible { tab, visible } => {
                        if let Some(page) = pages.get_mut(&tab)
                            && page.visible != visible
                        {
                            page.visible = visible;
                            cast(&mut devtools, page, visible)?;
                            if visible {
                                still(&mut devtools, page, tab)?;
                            }
                        }
                    }
                    Request::Pointer {
                        tab,
                        event,
                        modifiers,
                    } => {
                        if let Pointer::Press { .. } | Pointer::Release { .. } = event
                            && let Some(page) = pages.get_mut(&tab)
                        {
                            page.used = Some(Instant::now());
                        }
                        if let Some(session) = session_of(&pages, tab) {
                            let params = match event {
                                Pointer::Move { x, y } => {
                                    json!({"type": "mouseMoved", "x": x, "y": y, "modifiers": modifiers})
                                }
                                Pointer::Press {
                                    x,
                                    y,
                                    button,
                                    clicks,
                                } => {
                                    json!({"type": "mousePressed", "x": x, "y": y, "button": button, "clickCount": clicks, "modifiers": modifiers})
                                }
                                Pointer::Release {
                                    x,
                                    y,
                                    button,
                                    clicks,
                                } => {
                                    json!({"type": "mouseReleased", "x": x, "y": y, "button": button, "clickCount": clicks, "modifiers": modifiers})
                                }
                                Pointer::Wheel { x, y, dx, dy } => {
                                    json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy, "modifiers": modifiers})
                                }
                            };
                            devtools.send(
                                Some(&session),
                                "Input.dispatchMouseEvent",
                                params,
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::Key { tab, stroke } => {
                        if let Some(page) = pages.get_mut(&tab) {
                            page.used = Some(Instant::now());
                        }
                        if let Some(session) = session_of(&pages, tab) {
                            let kind = match (stroke.pressed, stroke.text.is_some()) {
                                (true, true) => "keyDown",
                                (true, false) => "rawKeyDown",
                                (false, _) => "keyUp",
                            };
                            let mut params = json!({
                                "type": kind,
                                "key": stroke.key,
                                "code": stroke.code,
                                "windowsVirtualKeyCode": stroke.virtual_key,
                                "nativeVirtualKeyCode": stroke.virtual_key,
                                "modifiers": stroke.modifiers,
                                "autoRepeat": stroke.repeat,
                            });
                            if let (true, Some(text)) = (stroke.pressed, &stroke.text) {
                                params["text"] = json!(text);
                                params["unmodifiedText"] = json!(text);
                            }
                            devtools.send(
                                Some(&session),
                                "Input.dispatchKeyEvent",
                                params,
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::Text { tab, text } => {
                        if let Some(session) = session_of(&pages, tab) {
                            devtools.send(
                                Some(&session),
                                "Input.insertText",
                                json!({"text": text}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::SetContent { tab, html } => {
                        if let Some(page) = pages.get(&tab) {
                            // A page target's main frame shares its id.
                            let (session, frame) = (page.session.clone(), page.target.clone());
                            devtools.send(
                                Some(&session),
                                "Page.setDocumentContent",
                                json!({"frameId": frame, "html": html}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::Evaluate { tab, expression } => {
                        if let Some(session) = session_of(&pages, tab) {
                            devtools.send(
                                Some(&session),
                                "Runtime.evaluate",
                                json!({"expression": expression}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                    Request::Find { tab, search } => {
                        // Asked for at each search: the world of a page that left is no more.
                        if let Some(page) = pages.get(&tab) {
                            devtools.send(
                                Some(&page.session),
                                "Page.createIsolatedWorld",
                                find::world(&page.target),
                                Pending::FindWorld { tab, search },
                            )?;
                        }
                    }
                    Request::Inspect { tab, x, y, pick } => {
                        if let Some(session) = session_of(&pages, tab) {
                            devtools.send(
                                Some(&session),
                                "Runtime.evaluate",
                                json!({"expression": format!("{ELEMENT_SCRIPT}({x},{y})"), "returnByValue": true}),
                                Pending::Inspect { tab, pick },
                            )?;
                        }
                    }
                    Request::Close { tab } => {
                        frames.closed(tab);
                        if let Some(page) = pages.remove(&tab) {
                            devtools.send(
                                None,
                                "Target.closeTarget",
                                json!({"targetId": page.target}),
                                Pending::Ignore,
                            )?;
                        }
                        if let Ok(mut tabs) = tabs.lock() {
                            tabs.remove(&tab);
                        }
                    }
                    Request::Shutdown => {}
                }
                continue;
            }
        };
        let Ok(message) = serde_json::from_str::<Value>(&message) else {
            continue;
        };
        if let Some(id) = message["id"].as_u64() {
            let result = &message["result"];
            match devtools.pending.remove(&id) {
                Some(Pending::Still { tab, casts, size }) => {
                    // A cast frame that came first is newer.
                    if pages.get(&tab).is_none_or(|page| page.casts != casts) {
                        continue;
                    }
                    let Some(image) = result["data"].as_str().and_then(decode_frame) else {
                        continue;
                    };
                    let mut image = Some(Arc::new(image));
                    update(tab, &mut |state| {
                        state.frame = image.take();
                        state.display_size = Some(size);
                        state.frame_seq += 1;
                    });
                }
                Some(Pending::Inspect { tab, pick }) => {
                    let element = result["result"]["value"].clone();
                    let element = element.is_object().then_some(element);
                    update(tab, &mut |state| {
                        if pick && let Some(element) = &element {
                            state.picked.push(element.clone());
                        }
                        state.inspected = element.clone();
                    });
                }
                Some(Pending::FindWorld { tab, search }) => {
                    let Some(page) = pages.get(&tab) else {
                        continue;
                    };
                    match result["executionContextId"].as_i64() {
                        Some(world) => devtools.send(
                            Some(&page.session),
                            "Runtime.evaluate",
                            find::evaluate(&search, world),
                            Pending::Find {
                                tab,
                                asked: search.asked,
                            },
                        )?,
                        None => {
                            let found = find::answer(search.asked, &message);
                            update(tab, &mut |state| state.found = Some(found));
                        }
                    }
                }
                Some(Pending::Find { tab, asked }) => {
                    let found = find::answer(asked, &message);
                    update(tab, &mut |state| state.found = Some(found));
                }
                Some(Pending::Context { settings }) => {
                    let ready = result["browserContextId"].as_str().map(str::to_owned);
                    let Some(Context::Awaited(waiting)) = contexts.remove(&settings) else {
                        continue;
                    };
                    let Some(context) = ready else {
                        // Never in a context that would let it reach more.
                        for Opening { tab, .. } in waiting {
                            update(tab, &mut |state| {
                                state.error = Some("Could not open the page".into())
                            });
                        }
                        continue;
                    };
                    for name in guard::LOCAL_NETWORK {
                        devtools.send(
                            None,
                            "Browser.setPermission",
                            json!({"permission": {"name": name}, "setting": "granted",
                                "browserContextId": context}),
                            Pending::Ignore,
                        )?;
                    }
                    devtools.send(
                        None,
                        "Browser.setDownloadBehavior",
                        json!({"behavior": "deny", "browserContextId": context}),
                        Pending::Ignore,
                    )?;
                    for opening in waiting {
                        create(&mut devtools, opening, Some(&context))?;
                    }
                    contexts.insert(settings, Context::Ready(context));
                }
                Some(Pending::Body {
                    session,
                    reach,
                    paused,
                }) => {
                    let (method, answer) = guard::document(&reach, &paused, result);
                    devtools.send(Some(&session), method, answer, Pending::Ignore)?;
                }
                Some(Pending::Created(opening)) => {
                    let Some(target) = result["targetId"].as_str().map(str::to_owned) else {
                        update(opening.tab, &mut |state| {
                            state.error = Some("Could not open the page".into())
                        });
                        continue;
                    };
                    let session = arrived.remove(&target);
                    // Closed before it had a page.
                    if !tabs
                        .lock()
                        .is_ok_and(|tabs| tabs.contains_key(&opening.tab))
                    {
                        devtools.send(
                            None,
                            "Target.closeTarget",
                            json!({"targetId": target}),
                            Pending::Ignore,
                        )?;
                        continue;
                    }
                    if let Some(session) = session {
                        let tab = opening.tab;
                        let page = begin(&mut devtools, opening, target, session)?;
                        pages.insert(tab, page);
                        continue;
                    }
                    devtools.send(
                        None,
                        "Target.attachToTarget",
                        json!({"targetId": target, "flatten": true}),
                        Pending::Attached { target, opening },
                    )?;
                }
                Some(Pending::Attached { opening, target }) => {
                    let Some(session) = result["sessionId"].as_str().map(str::to_owned) else {
                        continue;
                    };
                    let tab = opening.tab;
                    let page = begin(&mut devtools, opening, target, session)?;
                    pages.insert(tab, page);
                }
                Some(Pending::Setting { tab }) => {
                    let Some(page) = pages.get_mut(&tab) else {
                        continue;
                    };
                    // Never a page that is not held whole.
                    if !message["error"].is_null() && page.reach.is_some() {
                        page.first = None;
                        update(tab, &mut |state| {
                            state.loading = false;
                            state.error = Some("Could not open the page".into())
                        });
                    }
                    page.unset = page.unset.saturating_sub(1);
                    if page.unset == 0
                        && let Some(url) = page.first.take()
                    {
                        devtools.send(
                            Some(&page.session),
                            "Page.navigate",
                            json!({"url": url}),
                            Pending::Ignore,
                        )?;
                    }
                }
                Some(Pending::History { tab, offset }) => {
                    let current = result["currentIndex"].as_i64().unwrap_or(0);
                    let entries = result["entries"].as_array().cloned().unwrap_or_default();
                    if let (Some(entry), Some(page)) = (
                        usize::try_from(current + offset)
                            .ok()
                            .and_then(|i| entries.get(i)),
                        pages.get(&tab),
                    ) {
                        if offset == 0 {
                            // The blank page a tab starts on is not history.
                            let back = current > 0
                                && entries[current as usize - 1]["url"] != "about:blank";
                            let forward = (current as usize) + 1 < entries.len();
                            let url = entry["url"].as_str().unwrap_or_default().to_owned();
                            // A page without a title reports its URL.
                            let title = entry["title"]
                                .as_str()
                                .filter(|t| *t != url)
                                .unwrap_or_default()
                                .to_owned();
                            update(tab, &mut |state| {
                                state.can_go_back = back;
                                state.can_go_forward = forward;
                                state.title = title.clone();
                            });
                        } else {
                            let session = page.session.clone();
                            devtools.send(
                                Some(&session),
                                "Page.navigateToHistoryEntry",
                                json!({"entryId": entry["id"]}),
                                Pending::Ignore,
                            )?;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let method = message["method"].as_str().unwrap_or_default();
        let params = &message["params"];
        let session = message["sessionId"].as_str();
        let tab_of = |session: Option<&str>| {
            pages
                .iter()
                .find(|(_, page)| Some(page.session.as_str()) == session)
                .map(|(tab, _)| *tab)
        };
        match method {
            "Page.screencastFrame" => {
                let Some(tab) = tab_of(session) else {
                    continue;
                };
                let ack = params["sessionId"].clone();
                devtools.send(
                    session,
                    "Page.screencastFrameAck",
                    json!({"sessionId": ack}),
                    Pending::Ignore,
                )?;
                let size = pages.get(&tab).and_then(Page::size);
                // Its size or scale just changed: the page's still, asked for since, is newer.
                let former = size.is_some_and(|size| !same_size(&params["metadata"], size));
                if former && devtools.awaits_still(tab) {
                    continue;
                }
                if let Some(image) = params["data"].as_str().and_then(decode_frame) {
                    if let Some(page) = pages.get_mut(&tab) {
                        page.casts += 1;
                    }
                    let mut image = Some(Arc::new(image));
                    update(tab, &mut |state| {
                        state.frame = image.take();
                        state.display_size = size;
                        state.frame_seq += 1;
                    });
                }
            }
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                let Some(tab) = tab_of(session) else {
                    continue;
                };
                let url = params["frame"]["url"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                update(tab, &mut |state| state.url = url.clone());
                if let Some(session) = session {
                    devtools.send(
                        Some(session),
                        "Page.getNavigationHistory",
                        json!({}),
                        Pending::History { tab, offset: 0 },
                    )?;
                }
            }
            "Page.frameStartedLoading" | "Page.frameStoppedLoading" => {
                let Some((tab, page)) = pages
                    .iter()
                    .find(|(_, p)| Some(p.session.as_str()) == session)
                else {
                    continue;
                };
                if params["frameId"].as_str() == Some(page.target.as_str()) {
                    let loading = method == "Page.frameStartedLoading";
                    update(*tab, &mut |state| state.loading = loading);
                    // A page that painted before its cast began shows too.
                    if !loading {
                        still(&mut devtools, page, *tab)?;
                    }
                }
            }
            "Page.loadEventFired" | "Page.domContentEventFired" => {
                if let Some(tab) = tab_of(session) {
                    devtools.send(
                        session,
                        "Page.getNavigationHistory",
                        json!({}),
                        Pending::History { tab, offset: 0 },
                    )?;
                }
            }
            "Page.navigatedWithinDocument" => {
                let Some(tab) = tab_of(session) else {
                    continue;
                };
                let url = params["url"].as_str().unwrap_or_default().to_owned();
                update(tab, &mut |state| state.url = url.clone());
            }
            "Runtime.bindingCalled" if params["name"] == HEIGHT_BINDING => {
                let height = params["payload"]
                    .as_str()
                    .and_then(|p| p.parse::<f32>().ok())
                    .filter(|h| h.is_finite() && *h > 0.0);
                if let (Some(tab), Some(height)) = (tab_of(session), height) {
                    update(tab, &mut |state| state.content_height = Some(height));
                }
            }
            "Fetch.requestPaused" => {
                let Some(session) = session else {
                    continue;
                };
                let tab = tab_of(Some(session)).or_else(|| frames.tab(session));
                let Some((tab, page)) = tab.and_then(|tab| Some((tab, pages.get(&tab)?))) else {
                    continue;
                };
                let Some(reach) = page.reach.clone() else {
                    continue;
                };
                match frames.answer(&reach, &page.target, session, params) {
                    Answer::Now(method, answer) => {
                        devtools.send(Some(session), method, answer, Pending::Ignore)?;
                    }
                    Answer::WithBody(request) => {
                        let body = Pending::Body {
                            session: session.to_owned(),
                            reach,
                            paused: params.clone(),
                        };
                        devtools.send(Some(session), "Fetch.getResponseBody", request, body)?;
                    }
                    Answer::Leaves(url, nothing) => {
                        if let Some(link) = page.offered(&url) {
                            update(tab, &mut |state| state.links = vec![link.clone()]);
                        }
                        devtools.send(
                            Some(session),
                            "Fetch.fulfillRequest",
                            nothing,
                            Pending::Ignore,
                        )?;
                    }
                }
            }
            // Every page the browser opens, and each frame and worker of a render tab, waits here.
            "Target.attachedToTarget" => {
                let Some(attached) = params["sessionId"].as_str() else {
                    continue;
                };
                let info = &params["targetInfo"];
                let id = info["targetId"].as_str().unwrap_or_default();
                if let Some(parent) = session {
                    if let Some(tab) = tab_of(session).or_else(|| frames.tab(parent)) {
                        frames.attached(tab, parent, attached, id);
                        for (method, params) in holds() {
                            devtools.send(Some(attached), method, params, Pending::Ignore)?;
                        }
                    }
                    devtools.send(Some(attached), RESUME, json!({}), Pending::Ignore)?;
                    continue;
                }
                // Attached by `Target.attachToTarget`, which answers with the session.
                if params["waitingForDebugger"] != true {
                    continue;
                }
                if info["openerId"].as_str().is_none_or(str::is_empty) {
                    // A tab's own: it is set up once `Target.createTarget` answers.
                    arrived.insert(id.to_owned(), attached.to_owned());
                    continue;
                }
                let context = info["browserContextId"].as_str().unwrap_or_default();
                let mut held = contexts.values();
                let held = held.any(|of| matches!(of, Context::Ready(id) if id == context));
                if held {
                    // Left waiting, it would hold up the page that opened it: it goes on, unable to
                    // load, then closes.
                    let all = json!({"patterns": [{"urlPattern": "*"}]});
                    devtools.send(Some(attached), "Fetch.enable", all, Pending::Ignore)?;
                }
                devtools.send(Some(attached), RESUME, json!({}), Pending::Ignore)?;
                let (method, params) = if held {
                    ("Target.closeTarget", json!({"targetId": id}))
                } else {
                    // A window of a browser's tab: no one follows it.
                    ("Target.detachFromTarget", json!({"sessionId": attached}))
                };
                devtools.send(None, method, params, Pending::Ignore)?;
            }
            "Target.detachedFromTarget" => {
                if let Some(session) = params["sessionId"].as_str() {
                    frames.detached(session);
                }
            }
            "Page.windowOpen" => {
                let tab = tab_of(session).or_else(|| frames.tab(session.unwrap_or_default()));
                let page = tab.and_then(|tab| pages.get(&tab));
                if let (Some(tab), Some(page)) = (tab, page)
                    && page.reach.is_some()
                    && let Some(link) = params["url"].as_str().and_then(|url| page.offered(url))
                {
                    update(tab, &mut |state| state.links = vec![link.clone()]);
                }
            }
            "Runtime.bindingCalled" if params["name"] == APP_BINDING => {
                let message = params["payload"]
                    .as_str()
                    .and_then(|p| serde_json::from_str::<Value>(p).ok());
                if let (Some(tab), Some(message)) = (tab_of(session), message) {
                    update(tab, &mut |state| state.app_messages.push(message.clone()));
                    ctx.request_repaint();
                }
            }
            "Target.targetInfoChanged" => {
                let info = &params["targetInfo"];
                if let Some((tab, _)) = pages
                    .iter()
                    .find(|(_, p)| info["targetId"].as_str() == Some(p.target.as_str()))
                {
                    let title = info["title"].as_str().unwrap_or_default().to_owned();
                    let url = info["url"].as_str().unwrap_or_default().to_owned();
                    update(*tab, &mut |state| {
                        // A page without a title reports its URL.
                        state.title = if title == url {
                            String::new()
                        } else {
                            title.clone()
                        };
                    });
                }
            }
            "Inspector.targetCrashed" => {
                if let Some(tab) = tab_of(session) {
                    update(tab, &mut |state| {
                        state.error = Some("The page crashed".into())
                    });
                }
            }
            _ => {}
        }
    }
}

/// Starts or stops a page's screencast at its viewport size.
/// A JPEG frame from the browser, base64-encoded, as an image.
fn decode_frame(data: &str) -> Option<egui::ColorImage> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Whether a cast frame, by its metadata, shows a page of `size` CSS pixels.
fn same_size(metadata: &Value, size: (f32, f32)) -> bool {
    let near = |name: &str, side: f32| {
        metadata[name]
            .as_f64()
            .is_some_and(|given| (given as f32 - side).abs() < 1.0)
    };
    near("deviceWidth", size.0) && near("deviceHeight", size.1)
}

/// Asks for a still of a page that started casting (`Pending::Still`).
fn still(devtools: &mut Devtools, page: &Page, tab: u64) -> Result<(), String> {
    let Some(size) = page.size().filter(|_| page.casting) else {
        return Ok(());
    };
    let format = if page.reach.is_some() {
        json!({"format": "png"})
    } else {
        json!({"format": "jpeg", "quality": 90})
    };
    devtools.send(
        Some(&page.session),
        "Page.captureScreenshot",
        format,
        Pending::Still {
            tab,
            casts: page.casts,
            size,
        },
    )
}

fn cast(devtools: &mut Devtools, page: &mut Page, on: bool) -> Result<(), String> {
    let session = page.session.clone();
    if page.casting {
        devtools.send(
            Some(&session),
            "Page.stopScreencast",
            json!({}),
            Pending::Ignore,
        )?;
        page.casting = false;
    }
    if on
        && page.visible
        && let Some((width, height, scale)) = page.viewport
    {
        devtools.send(
            Some(&session),
            "Page.startScreencast",
            json!({
                // Text in a published page stays crisp; a browser tab
                // trades that for smaller frames.
                "format": if page.reach.is_some() { "png" } else { "jpeg" },
                "quality": 90,
                "maxWidth": (width as f32 * scale).round() as u32,
                "maxHeight": (height as f32 * scale).round() as u32,
                "everyNthFrame": 1,
            }),
            Pending::Ignore,
        )?;
        page.casting = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A browser found but unable to start leaves no profile behind.
    #[test]
    fn a_browser_that_cannot_start_leaves_no_profile() {
        let missing = std::path::Path::new("/nonexistent/pluto-test-chromium");
        let profile = Profile::create().expect("a profile");
        let path = profile.0.clone();
        assert!(start(missing, &[], profile).is_err());
        assert!(!path.exists());
    }

    /// A browser played by the test, at the other end of the pipes.
    struct Browser {
        requests: BufReader<File>,
        answers: File,
        preview: Preview,
    }

    impl Browser {
        /// A browser with the tab 1 open on a page.
        fn new() -> Self {
            let ctx = egui::Context::default();
            let (requests, pipe) = pipe().expect("a pipe");
            let (answers, written) = super::pipe().expect("a pipe");
            let (commands, inbox) = mpsc::channel();
            let tabs = Arc::<Mutex<HashMap<u64, TabState>>>::default();
            let (shared, browser) = (tabs.clone(), commands.clone());
            let engine = std::thread::spawn(move || {
                let _ = drive(
                    File::from(pipe),
                    File::from(answers),
                    inbox,
                    browser,
                    &shared,
                    &ctx,
                );
            });
            let mut browser = Self {
                requests: BufReader::new(File::from(requests)),
                answers: File::from(written),
                preview: Preview {
                    commands,
                    tabs,
                    failure: Arc::default(),
                    origin: None,
                    engine: Some(engine),
                },
            };
            browser.preview.open(1, Some("https://a.test".into()));
            let created = browser.until("Target.createTarget");
            browser.answer(&created, json!({"targetId": "main-frame"}));
            let attached = browser.until("Target.attachToTarget");
            browser.answer(&attached, json!({"sessionId": "session"}));
            // It goes nowhere before each of its settings is answered.
            loop {
                let request = browser.request();
                if request["method"] == "Page.navigate" {
                    return browser;
                }
                browser.answer(&request, json!({}));
            }
        }

        fn request(&mut self) -> Value {
            let mut chunk = Vec::new();
            self.requests.read_until(0, &mut chunk).expect("a request");
            chunk.pop();
            serde_json::from_slice(&chunk).expect("a message")
        }

        /// The next request of `method`, those before it passed over.
        fn until(&mut self, method: &str) -> Value {
            loop {
                let request = self.request();
                if request["method"] == method {
                    return request;
                }
            }
        }

        fn write(&mut self, message: Value) {
            let mut bytes = message.to_string().into_bytes();
            bytes.push(0);
            self.answers.write_all(&bytes).expect("the client reads");
        }

        fn answer(&mut self, request: &Value, result: Value) {
            self.write(json!({"id": request["id"], "result": result}));
        }

        fn refuse(&mut self, request: &Value, message: &str) {
            self.write(json!({"id": request["id"], "error": {"code": -32000, "message": message}}));
        }

        /// Casts a frame of `pixels` for a page that the browser says is `page` CSS pixels large.
        fn cast(&mut self, pixels: (u32, u32), page: (f64, f64)) {
            self.write(
                json!({"method": "Page.screencastFrame", "sessionId": "session", "params": {
                    "data": picture(pixels.0, pixels.1), "sessionId": 1,
                    "metadata": {"deviceWidth": page.0, "deviceHeight": page.1}}}),
            );
        }

        /// The tab once it shows its frame number `seq`.
        fn frame(&self, seq: u64) -> TabState {
            for _ in 0..500 {
                let tab = self.preview.tab(1).expect("the tab");
                if tab.frame_seq == seq {
                    return tab;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("no frame {seq}")
        }

        /// What the search `asked` found, once the client knows.
        fn found(&self, asked: u64) -> Found {
            for _ in 0..500 {
                let tab = self.preview.tab(1).expect("the tab");
                if let Some(found) = tab.found.filter(|found| found.asked == asked) {
                    return found;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("no answer to {asked}")
        }
    }

    /// A picture of a page, as the browser sends it.
    fn picture(width: u32, height: u32) -> String {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(width, height)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("a picture");
        base64::engine::general_purpose::STANDARD.encode(png.into_inner())
    }

    /// Chromium casts at the scale it was started with, whatever the page's: a frame may hold fewer
    /// pixels than the page has on the screen.
    #[test]
    fn a_frame_keeps_its_pages_size_whatever_its_pixels() {
        let mut browser = Browser::new();
        browser.preview.resize(1, 300, 200, 1.5);
        let still = browser.until("Page.captureScreenshot");
        browser.answer(&still, json!({"data": picture(450, 300)}));
        let shown = browser.frame(1);
        assert_eq!(shown.display_size, Some((300.0, 200.0)));

        browser.cast((300, 200), (300.0, 200.0));
        let shown = browser.frame(2);
        assert_eq!(shown.frame.expect("a frame").size, [300, 200]);
        assert_eq!(shown.display_size, Some((300.0, 200.0)));
    }

    /// A page given another size or scale first sends a frame of the former one: it must not pass
    /// for newer than the still asked for since.
    #[test]
    fn a_frame_of_the_former_size_does_not_replace_the_still() {
        let mut browser = Browser::new();
        browser.preview.resize(1, 300, 200, 1.0);
        let still = browser.until("Page.captureScreenshot");
        browser.cast((300, 200), (200.0, 133.0));
        browser.answer(&still, json!({"data": picture(301, 200)}));
        assert_eq!(browser.frame(1).frame.expect("a frame").size, [301, 200]);

        // With no still to come, a frame is shown whatever it says.
        browser.cast((300, 200), (200.0, 133.0));
        let shown = browser.frame(2);
        assert_eq!(shown.display_size, Some((300.0, 200.0)));
    }

    /// A window's edge dragged asks for stills faster than they come: the last one stays.
    #[test]
    fn the_last_still_asked_for_stays() {
        let mut browser = Browser::new();
        browser.preview.resize(1, 300, 200, 1.0);
        browser.preview.resize(1, 310, 200, 1.0);
        let first = browser.until("Page.captureScreenshot");
        let second = browser.until("Page.captureScreenshot");
        browser.answer(&first, json!({"data": picture(300, 200)}));
        browser.answer(&second, json!({"data": picture(310, 200)}));
        assert_eq!(browser.frame(2).display_size, Some((310.0, 200.0)));
    }

    #[test]
    fn the_browser_starts_at_the_windows_scale() {
        assert!(switches(1.5, "").contains(&"--force-device-scale-factor=1.5".to_owned()));
    }

    /// A page's own world never has the words, and cannot change what counts them.
    #[test]
    fn a_page_is_searched_in_a_world_of_the_clients_own() {
        let mut browser = Browser::new();
        browser.preview.find(1, 7, "secret words".into(), 2, 1);
        let asked = browser.request();
        assert_eq!(asked["method"], "Page.createIsolatedWorld", "{asked}");
        assert_eq!(asked["sessionId"], "session");
        assert_eq!(asked["params"]["frameId"], "main-frame");
        assert!(asked["params"]["grantUniveralAccess"].is_null());
        browser.answer(&asked, json!({"executionContextId": 41}));
        let search = browser.request();
        assert_eq!(search["method"], "Runtime.evaluate");
        assert_eq!(search["params"]["contextId"], 41);
        assert!(
            search["params"]["timeout"]
                .as_u64()
                .is_some_and(|ms| ms <= 2_000)
        );
        let expression = search["params"]["expression"].as_str().expect("a script");
        assert!(
            expression.ends_with(r#"("secret words",2,1)"#),
            "{expression}"
        );
        let value = json!({"active": 3, "matches": 5});
        browser.answer(
            &search,
            json!({"result": {"type": "object", "value": value}}),
        );
        let matches = Outcome::Matches {
            active: 3,
            matches: 5,
        };
        assert_eq!(browser.found(7).outcome, matches);

        // The next page has a world of its own, with another number.
        browser.write(
            json!({"method": "Page.frameNavigated", "sessionId": "session",
            "params": {"frame": {"id": "main-frame", "url": "https://b.test"}}}),
        );
        browser.until("Page.getNavigationHistory");
        browser.preview.find(1, 8, "secret words".into(), 0, 0);
        let asked = browser.until("Page.createIsolatedWorld");
        browser.answer(&asked, json!({"executionContextId": 58}));
        assert_eq!(browser.request()["params"]["contextId"], 58);
    }

    #[test]
    fn a_search_that_does_not_end_is_not_a_page_without_a_match() {
        let mut browser = Browser::new();
        browser.preview.find(1, 1, "a".into(), 0, 0);
        let asked = browser.request();
        browser.answer(&asked, json!({"executionContextId": 41}));
        let search = browser.request();
        browser.refuse(&search, "Execution was terminated");
        assert_eq!(browser.found(1).outcome, Outcome::Late);
        // The page left before it had its world, or before it was searched.
        browser.preview.find(1, 2, "a".into(), 0, 0);
        let asked = browser.request();
        browser.refuse(&asked, "No frame for given id found");
        assert_eq!(browser.found(2).outcome, Outcome::Failed);
        browser.preview.find(1, 3, "a".into(), 0, 0);
        let asked = browser.request();
        browser.answer(&asked, json!({"executionContextId": 41}));
        let search = browser.request();
        browser.refuse(&search, "Cannot find context with specified id");
        assert_eq!(browser.found(3).outcome, Outcome::Failed);
    }
}
