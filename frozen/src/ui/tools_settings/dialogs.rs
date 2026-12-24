//! The Tools page's dialogs: a server's form (T3's `McpServerDialog.tsx`), the removal
//! (`RemoveMcpServer`) and the sign-in, whose steps are those of the chat's notices.

use eframe::egui::{self, Id, Key, Pos2, Rect, Ui, Vec2};
use pluto_core::mcp_servers::{
    self as mcp, AgentServer, Draft, Problem, Transport, VariableDraft, VariableFault,
};
use serde_json::{Value, json};

use super::parts::{
    BUTTON, Fault, Heading, Look, PLAIN, Part, button, checkbox, dialog, fault, field,
    heading_line, icon_button, labelled, labelled_lines, paragraph,
};
use super::{Change, KEY};
use crate::app::App;
use crate::theme::{self, Weight, font};
use crate::ui::action_editor::{Kind as Tone, footer_button, footer_rect};
use crate::ui::chat::mcp_sign_in::{Act as SignInAct, Exchange};
use crate::ui::toasts::{Kind, Toast};
use crate::ui::usage::segmented;
use crate::ui::widgets;

/// `max-w-xl`.
const WIDTH: f32 = 576.0;
const NARROW: f32 = 448.0;
const SAVED: &str = "Saved. Type to replace it.";
/// For a value that this version cannot show.
const UNREAD: &str = "Kept as it is. Type to replace it.";
const WEB_ADDRESS: &str = "Enter an http:// or https:// URL.";

/// What is open over the page, one at a time.
pub(super) enum Dialog {
    Server(Box<ServerDialog>),
    Remove(Removal),
    SignIn(SignIn),
}

impl Dialog {
    /// The change it waits for.
    pub(super) fn job(&self) -> Option<u64> {
        match self {
            Self::Server(server) => server.job,
            Self::Remove(removal) => removal.job,
            Self::SignIn(_) => None,
        }
    }

    /// Nothing closes a removal that is under way: it signs out, then writes, and closing it would
    /// look like stopping it.
    fn is_locked(&self) -> bool {
        matches!(self, Self::Remove(removal) if removal.job.is_some())
    }
}

/// The form of a server.
pub(super) struct ServerDialog {
    /// Tells this form's fields from the last one's, whose undo history egui keeps.
    number: u64,
    mode: Mode,
    /// The settings that the form was read from, nothing for a new server.
    opened: Value,
    pub(super) draft: Draft,
    /// What stops a save is said once one was tried.
    attempted: bool,
    /// A save was just stopped or refused: why comes into view.
    reveal: bool,
    job: Option<u64>,
    failure: Option<String>,
    /// Another client removed the server. It stays so: one added since under the same name is
    /// another server, which a save would replace.
    gone: bool,
    /// The first field takes the keyboard.
    focus: bool,
}

#[derive(PartialEq)]
enum Mode {
    Add,
    Edit,
    /// From an agent's config, by the name it opened with, without the settings that are lost.
    Import {
        name: String,
        dropped: Vec<String>,
    },
}

pub(super) struct Removal {
    pub(super) server: String,
    pub(super) of: Owner,
    job: Option<u64>,
}

/// Whose configuration holds the server to remove.
#[derive(Clone, PartialEq)]
pub(super) enum Owner {
    Environment,
    Project {
        id: String,
        folder: String,
    },
    /// An agent's own, which is only left aside.
    Agent,
}

pub(super) struct SignIn {
    server: String,
    target: Target,
    pub(super) exchange: Exchange,
}

/// Who signs the server in.
#[derive(Clone)]
pub(super) enum Target {
    /// The server itself, for its gateway: one of the environment's servers, or of a project's.
    Gateway { project: Option<String> },
    /// The agent's session that reported that it needs one.
    Session {
        thread: String,
        provider_thread: String,
    },
}

impl Target {
    fn start(&self) -> &'static str {
        match self {
            Self::Gateway { .. } => "mcpGateway.signIn.start",
            Self::Session { .. } => "provider.mcpSignIn.start",
        }
    }

    fn complete(&self) -> &'static str {
        match self {
            Self::Gateway { .. } => "mcpGateway.signIn.complete",
            Self::Session { .. } => "provider.mcpSignIn.complete",
        }
    }

    fn payload(&self, server: &str) -> Value {
        match self {
            Self::Gateway { project } => gateway_input(server, project.as_deref()),
            Self::Session {
                thread,
                provider_thread,
            } => json!({"threadId": thread, "providerThreadId": provider_thread,
                "server": server}),
        }
    }
}

/// `McpGatewayServerInput`.
pub(super) fn gateway_input(server: &str, project: Option<&str>) -> Value {
    match project {
        Some(project) => json!({"server": server, "projectId": project}),
        None => json!({"server": server}),
    }
}

/// What the settings say, as a form opens and while it is open.
struct Now<'a> {
    settings: &'a Value,
}

impl Now<'_> {
    /// The names a server cannot take: the others'.
    fn problem(&self, form: &ServerDialog) -> Option<Problem> {
        let servers = mcp::environment_servers(self.settings);
        form.draft.problem(|name| {
            let own = form.mode == Mode::Edit && name == form.draft.name;
            !own && servers.is_some_and(|servers| servers.contains_key(name))
        })
    }

    /// The settings a save goes over.
    fn latest<'a>(&'a self, form: &'a ServerDialog) -> &'a Value {
        match form.mode {
            Mode::Edit => &self.settings["mcpServers"][&form.draft.name],
            Mode::Add | Mode::Import { .. } => &form.opened,
        }
    }
}

/// How the server that a form edits differs from what the form was read from.
#[derive(PartialEq)]
enum Since {
    Same,
    Changed,
    /// It is reached another way: the form has none of its fields.
    Replaced,
}

impl ServerDialog {
    fn new(number: u64, mode: Mode, name: &str, opened: Value) -> Box<Self> {
        Box::new(Self {
            number,
            draft: Draft::new(name, &opened),
            mode,
            opened,
            attempted: false,
            reveal: false,
            job: None,
            failure: None,
            gone: false,
            focus: true,
        })
    }

    fn since(&self, now: &Now) -> Since {
        let latest = now.latest(self);
        // Its own save changes it too.
        if self.job.is_some() || latest["transport"] == self.opened["transport"] {
            Since::Same
        } else if mcp::transport(latest) == mcp::transport(&self.opened) {
            Since::Changed
        } else {
            Since::Replaced
        }
    }
}

impl App {
    pub(super) fn add_tools_server(&mut self) {
        self.open_tools_form(Mode::Add, "", Value::Null);
    }

    pub(super) fn edit_tools_server(&mut self, name: &str) {
        let settings = &self.state.config["settings"];
        let entry = settings["mcpServers"][name].clone();
        self.open_tools_form(Mode::Edit, name, entry);
    }

    fn open_tools_form(&mut self, mode: Mode, name: &str, opened: Value) {
        let form = ServerDialog::new(self.tools.number(), mode, name, opened);
        self.tools.dialog = Some(Dialog::Server(form));
    }

    pub(super) fn import_tools_server(&mut self, found: &AgentServer) {
        let settings = &self.state.config["settings"];
        let servers = mcp::environment_servers(settings);
        let name = mcp::suggest_name(&found.name, |name| {
            servers.is_some_and(|servers| servers.contains_key(name))
        });
        let mode = Mode::Import {
            name: name.clone(),
            dropped: found.dropped.clone(),
        };
        self.open_tools_form(mode, &name, found.entry());
    }

    pub(super) fn ask_to_remove(&mut self, server: String, of: Owner) {
        self.tools.dialog = Some(Dialog::Remove(Removal {
            server,
            of,
            job: None,
        }));
    }

    /// Begins, or begins again: the server is asked for the page to approve on.
    pub(super) fn begin_tools_sign_in(&mut self, server: String, target: Target) {
        let number = self.tools.number();
        let (method, payload) = (target.start(), target.payload(&server));
        self.tools.dialog = Some(Dialog::SignIn(SignIn {
            server,
            target,
            exchange: Exchange::new(number),
        }));
        self.send_request(format!("{KEY}sign-in:{number}"), method, payload);
    }

    fn finish_tools_sign_in(&mut self) {
        let Some(Dialog::SignIn(sign_in)) = &mut self.tools.dialog else {
            return;
        };
        let Some(callback) = sign_in.exchange.finish() else {
            return;
        };
        let mut payload = sign_in.target.payload(&sign_in.server);
        payload["callbackUrl"] = callback.into();
        let key = format!("{KEY}sign-in:{}", sign_in.exchange.number());
        let method = sign_in.target.complete();
        self.send_request(key, method, payload);
    }

    pub(super) fn tools_sign_in_result(&mut self, number: u64, result: &Result<Value, String>) {
        if let Some(Dialog::SignIn(sign_in)) = &mut self.tools.dialog
            && sign_in.exchange.number() == number
            && sign_in.exchange.receive(result)
        {
            let title = format!("Signed in to {}", sign_in.server);
            self.toasts.add(Toast::new(Kind::Success, title));
            self.tools.dialog = None;
        }
        // Even of one given up meanwhile: the lists say who is signed in.
        if result
            .as_ref()
            .is_ok_and(|done| done["signedInAt"].is_string())
        {
            self.tools.check_again();
        }
    }

    /// A change was refused: the dialog it came from says so, with all that was typed, and the
    /// save can be tried again. Returns whether it does; a removal leaves it to a toast.
    pub(super) fn tools_dialog_refused(&mut self, number: u64, error: &str) -> bool {
        match &mut self.tools.dialog {
            Some(Dialog::Server(form)) if form.job == Some(number) => {
                form.job = None;
                form.failure = Some(error.to_owned());
                form.reveal = true;
                true
            }
            Some(Dialog::Remove(removal)) if removal.job == Some(number) => {
                self.tools.dialog = None;
                false
            }
            _ => false,
        }
    }

    fn save_tools_server(&mut self) {
        let now = Now {
            settings: &self.state.config["settings"],
        };
        let Some(Dialog::Server(form)) = &mut self.tools.dialog else {
            return;
        };
        form.attempted = true;
        if form.job.is_some() || form.gone || form.since(&now) == Since::Replaced {
            return;
        }
        if now.problem(form).is_some() {
            form.reveal = true;
            return;
        }
        let server = form.draft.name.trim().to_owned();
        let latest = now.latest(form);
        let config = mcp::config_of(&form.draft, &form.opened, latest);
        // The sign-in belongs to the address: a new one would leave it out of reach of "Sign out"
        // and "Remove", and coming back to the old one would revive it. So it goes first.
        let moved = form.mode == Mode::Edit
            && mcp::transport(latest) == Transport::Http
            && config["transport"]["url"] != latest["transport"]["url"];
        let change = Change::Save {
            server: server.clone(),
            added: form.mode != Mode::Edit,
            http: form.draft.http,
        };
        form.failure = None;
        let typed = form.draft.clone();
        let sign_out = moved.then(|| gateway_input(&server, None));
        let patch = mcp::server_patch(&server, Some(config));
        let number = self.start_tools_job(change, sign_out, Some(patch), Some(typed));
        if let Some(Dialog::Server(form)) = &mut self.tools.dialog {
            form.job = Some(number);
        }
    }

    fn remove_tools_server(&mut self) {
        let Some(Dialog::Remove(removal)) = &self.tools.dialog else {
            return;
        };
        if removal.job.is_some() {
            return;
        }
        let (server, of) = (removal.server.clone(), removal.of.clone());
        let settings = &self.state.config["settings"];
        let from = match &of {
            Owner::Project { id, .. } => Some(id),
            Owner::Environment | Owner::Agent => None,
        };
        let sign_out = holds_sign_in(settings, &server, &of)
            .then(|| json!({"server": server, "removingFrom": from}));
        let change = Change::Remove { server, of };
        let patch = self.tools_patch(&change);
        let number = self.start_tools_job(change, sign_out, patch, None);
        if let Some(Dialog::Remove(removal)) = &mut self.tools.dialog {
            removal.job = Some(number);
        }
    }

    /// What is open over the page.
    pub(crate) fn tools_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(mut open) = self.tools.dialog.take() else {
            return;
        };
        let mut act = match &mut open {
            Dialog::Server(form) => {
                let now = Now {
                    settings: &self.state.config["settings"],
                };
                server_form(ui, screen, form, &now)
            }
            Dialog::Remove(removal) => {
                let settings = &self.state.config["settings"];
                let signed = holds_sign_in(settings, &removal.server, &removal.of);
                removal_dialog(ui, screen, removal, signed)
            }
            Dialog::SignIn(sign_in) => sign_in_dialog(ui, screen, sign_in),
        };
        // A menu or a field over the dialog has taken its own Escape already.
        let escape = |i: &mut egui::InputState| i.consume_key(egui::Modifiers::NONE, Key::Escape);
        if ui.input_mut(escape) {
            act = Some(Act::Close);
        }
        if matches!(act, Some(Act::Close)) && !open.is_locked() {
            return;
        }
        self.tools.dialog = Some(open);
        match act {
            Some(Act::Save) => self.save_tools_server(),
            Some(Act::Remove) => self.remove_tools_server(),
            Some(Act::Finish) => self.finish_tools_sign_in(),
            Some(Act::Again) => {
                if let Some(Dialog::SignIn(sign_in)) = &self.tools.dialog {
                    let (server, target) = (sign_in.server.clone(), sign_in.target.clone());
                    self.begin_tools_sign_in(server, target);
                }
            }
            Some(Act::Close) | None => {}
        }
    }
}

enum Act {
    Close,
    Save,
    Remove,
    Finish,
    Again,
}

/// Whether removing the server signs it out: `of` reaches it at an address.
fn holds_sign_in(settings: &Value, server: &str, of: &Owner) -> bool {
    let entry = match of {
        Owner::Environment => settings["mcpServers"].get(server),
        Owner::Project { id, .. } => mcp::project_entry(settings, id, server),
        Owner::Agent => None,
    };
    entry.is_some_and(|entry| mcp::transport(entry) == Transport::Http)
}

/// "Cancel" and what the dialog is for, from the right of its last line. Each is faded and inert
/// when it cannot be used now.
fn footer(
    ui: &mut Ui,
    line: Rect,
    (label, tone): (&str, Tone),
    act: Option<Act>,
    closes: bool,
) -> Option<Act> {
    let next = footer_rect(ui, line.right(), line.top(), label);
    let cancel = footer_rect(ui, next.left() - 8.0, line.top(), "Cancel");
    let mut show = |rect: Rect, label: &str, tone: Tone, enabled: bool| {
        let place = egui::UiBuilder::new().max_rect(line).id_salt(label);
        let mut child = ui.new_child(place);
        if !enabled {
            child.disable();
        }
        footer_button(&child, rect, label, tone) && enabled
    };
    let cancelled = show(cancel, "Cancel", Tone::Outline, closes);
    if show(next, label, tone, act.is_some()) {
        return act;
    }
    cancelled.then_some(Act::Close)
}

fn sign_in_dialog(ui: &mut Ui, screen: Rect, sign_in: &mut SignIn) -> Option<Act> {
    let heading = Heading {
        title: &format!("Sign in to {}", sign_in.server),
        description: "",
        closes: true,
    };
    let mut act = None;
    let closed = dialog(ui, screen, WIDTH, &heading, false, |ui, part| {
        if let Part::Content = part {
            let width = ui.available_width();
            act = match sign_in.exchange.steps(ui, 0.0, width) {
                Some(SignInAct::Finish) => Some(Act::Finish),
                Some(SignInAct::Again) => Some(Act::Again),
                Some(SignInAct::Cancel) => Some(Act::Close),
                None => act.take(),
            };
        }
    });
    if closed { Some(Act::Close) } else { act }
}

fn removal_dialog(ui: &mut Ui, screen: Rect, removal: &Removal, http: bool) -> Option<Act> {
    let what = match &removal.of {
        Owner::Agent => {
            "Agents in Pluto will stop loading this server. The original config stays in place. \
             You can turn it back on under Found in your agents."
        }
        _ if http => "Pluto signs out unless another configuration uses this sign-in.",
        _ => "Agents stop getting it from Pluto.",
    };
    let waits = removal.job.is_none();
    let heading = Heading {
        title: &format!("Remove {}?", removal.server),
        description: "",
        closes: waits,
    };
    let mut act = None;
    let closed = dialog(ui, screen, NARROW, &heading, true, |ui, part| match part {
        Part::Content => {
            let muted = theme::muted_foreground();
            if let Owner::Project { folder, .. } = &removal.of {
                paragraph(ui, folder, 14.0, muted, 0.0);
            }
            paragraph(ui, what, 14.0, muted, 8.0);
        }
        Part::Footer(line) => {
            let next = ("Remove", Tone::DestructiveFill);
            act = footer(ui, line, next, waits.then_some(Act::Remove), waits);
        }
    });
    if closed { Some(Act::Close) } else { act }
}

/// `ProblemText`.
fn words(problem: Problem) -> &'static str {
    match problem {
        Problem::NameTaken => "Pluto already has a server with this name.",
        Problem::NameInvalid => "Use lowercase letters, digits, - and _, starting with a letter.",
        Problem::CommandMissing => "Enter the command that starts the server.",
        Problem::UrlMissing => "Enter the server's URL.",
        Problem::UrlInvalid | Problem::IssuerInvalid | Problem::TokenEndpointInvalid => WEB_ADDRESS,
        Problem::ClientIdMissing => "Enter the client ID you registered.",
        Problem::Variable(_, VariableFault::Name) => "Give it a name without spaces.",
        Problem::Variable(_, VariableFault::Duplicate) => "This name is already used above.",
        Problem::Variable(_, VariableFault::Value) => "Enter a value, or remove it.",
    }
}

fn server_form(ui: &mut Ui, screen: Rect, form: &mut ServerDialog, now: &Now) -> Option<Act> {
    if form.mode == Mode::Edit && now.latest(form).is_null() {
        form.gone = true;
    }
    let (title, description) = match &form.mode {
        Mode::Add => (
            "Add an MCP server".to_owned(),
            "Every agent in this environment gets it.",
        ),
        Mode::Edit => (
            format!("Edit {}", form.draft.name),
            "Every agent in this environment gets it.",
        ),
        Mode::Import { name, .. } => (
            format!("Add {name} to Pluto"),
            "Every agent gets it from Pluto. The agent's own config stays as it is.",
        ),
    };
    let heading = Heading {
        title: &title,
        description,
        closes: true,
    };
    let mut act = None;
    let closed = dialog(ui, screen, WIDTH, &heading, true, |ui, part| match part {
        Part::Content => {
            let problem = form.attempted.then(|| now.problem(form)).flatten();
            if server_fields(ui, form, problem) {
                act = Some(Act::Save);
            }
            server_warnings(ui, form, now);
            form.reveal = false;
        }
        Part::Footer(line) => {
            let label = if form.mode == Mode::Edit {
                "Save"
            } else {
                "Add server"
            };
            let stopped = form.job.is_some() || form.gone || form.since(now) == Since::Replaced;
            let save = (!stopped).then_some(Act::Save);
            let next = footer(ui, line, (label, Tone::Primary), save, true);
            act = next.or(act.take());
        }
    });
    if closed { Some(Act::Close) } else { act }
}

/// What the save would lose or keep, and what stops it.
fn server_warnings(ui: &mut Ui, form: &ServerDialog, now: &Now) {
    let muted = theme::muted_foreground();
    if let Mode::Import { dropped, .. } = &form.mode
        && !dropped.is_empty()
    {
        let lost = format!("Pluto doesn't keep these settings: {}.", dropped.join(", "));
        paragraph(ui, &lost, 12.0, muted, 12.0);
    }
    let unknown = mcp::unknown_fields(now.latest(form));
    if !unknown.is_empty() {
        let kept = format!(
            "This version of Pluto doesn't know these settings, and saving leaves them as they \
             are: {}.",
            unknown.join(", ")
        );
        paragraph(ui, &kept, 12.0, muted, 12.0);
    }
    let error = theme::error_foreground();
    if form.gone {
        paragraph(ui, "This MCP server no longer exists.", 14.0, error, 12.0);
    } else {
        match form.since(now) {
            Since::Same => {}
            Since::Changed => {
                let kept = "Another client changed this server meanwhile. Saving keeps its \
                    changes, except to what you changed here.";
                paragraph(ui, kept, 14.0, theme::warning_foreground(), 12.0);
            }
            Since::Replaced => {
                let replaced = "Another client replaced this server meanwhile. Close this and \
                    edit the new one.";
                paragraph(ui, replaced, 14.0, error, 12.0);
            }
        }
    }
    if let Some(failure) = &form.failure {
        let rect = paragraph(ui, failure, 14.0, error, 12.0);
        if form.reveal {
            ui.scroll_to_rect(rect, None);
        }
    }
}

/// The fields; returns whether Enter was pressed in one.
fn server_fields(ui: &mut Ui, form: &mut ServerDialog, problem: Option<Problem>) -> bool {
    let id = Id::new(("tools-server", form.number));
    let mut entered = false;
    // A field's problem, when it is the one that stops the save.
    let reveal = form.reveal;
    let wrong = |fields: &[Problem]| {
        let problem = problem.filter(|problem| fields.contains(problem));
        problem.map(|problem| Fault {
            words: words(problem),
            reveal,
        })
    };
    let mut enter = |ui: &Ui, response: &egui::Response| {
        entered |= response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    };
    let draft = &mut form.draft;

    let look = Look {
        enabled: form.mode != Mode::Edit,
        ..PLAIN
    };
    let fault = wrong(&[Problem::NameInvalid, Problem::NameTaken]);
    let name = labelled(ui, id.with("name"), "Name", &mut draft.name, fault, look);
    enter(ui, &name);
    if std::mem::take(&mut form.focus) && form.mode != Mode::Edit {
        name.request_focus();
    }

    if form.mode == Mode::Add {
        let line = heading_line(ui, "How Pluto reaches it", BUTTON);
        let labels = ["Command", "URL"];
        let active = usize::from(draft.http);
        let (right, top) = (line.right(), line.top());
        let (_, chosen) = segmented(ui, right, top, &labels, active, false, "tools-kind");
        if let Some(chosen) = chosen {
            draft.http = chosen == 1;
        }
        ui.add_space(16.0);
    }
    if draft.http {
        let look = Look {
            placeholder: "https://",
            ..PLAIN
        };
        let fault = wrong(&[Problem::UrlMissing, Problem::UrlInvalid]);
        let url = labelled(ui, id.with("url"), "URL", &mut draft.url, fault, look);
        enter(ui, &url);
    } else {
        let look = Look {
            placeholder: "npx",
            ..PLAIN
        };
        let fault = wrong(&[Problem::CommandMissing]);
        let text = &mut draft.command;
        let command = labelled(ui, id.with("command"), "Command", text, fault, look);
        enter(ui, &command);
        let name = "Arguments, one per line";
        let readable = !draft.args_unread;
        labelled_lines(ui, id.with("args"), name, &mut draft.args, readable);
    }

    let (name, add) = if draft.http {
        ("Headers", "Add header")
    } else {
        ("Environment variables", "Add variable")
    };
    let line = heading_line(ui, name, BUTTON);
    let width = widgets::outline_button_width(ui, true, add);
    let place = Rect::from_min_max(Pos2::new(line.right() - width, line.top()), line.max);
    let readable = !draft.variables_unread;
    if button(ui, place, Some("plus"), add, false, readable).clicked() {
        draft.add_variable();
    }
    ui.add_space(8.0);
    let mut removed = None;
    for variable in &mut draft.variables {
        let fault = match problem {
            Some(Problem::Variable(id, fault)) if id == variable.id => Some(fault),
            _ => None,
        };
        let (drop, name, value) = variable_row(ui, id, variable, draft.http, fault, reveal);
        enter(ui, &name);
        enter(ui, &value);
        if drop {
            removed = Some(variable.id);
        }
    }
    if let Some(id) = removed {
        draft.variables.retain(|variable| variable.id != id);
    }
    let how = "Write ${NAME} to read a value from the environment's variables instead of saving \
        it here.";
    paragraph(ui, how, 12.0, theme::muted_foreground(), 16.0);

    if draft.http {
        let line = heading_line(ui, "Client registration", BUTTON);
        let labels = ["Automatic", "Manual"];
        let active = usize::from(draft.oauth.manual);
        let (right, top) = (line.right(), line.top());
        let (_, chosen) = segmented(ui, right, top, &labels, active, false, "tools-client");
        if let Some(chosen) = chosen {
            draft.oauth.manual = chosen == 1;
        }
        ui.add_space(8.0);
        let how = if draft.oauth.manual {
            "Use a client you registered with the server, for servers such as Google's that \
             don't let Pluto register one."
        } else {
            "Pluto registers a client itself when the server signs in with OAuth and allows it."
        };
        paragraph(ui, how, 12.0, theme::muted_foreground(), 16.0);
        if draft.oauth.manual {
            let oauth = &mut draft.oauth;
            let fault = wrong(&[Problem::ClientIdMissing]);
            let text = &mut oauth.client_id;
            let client = labelled(ui, id.with("client"), "Client ID", text, fault, PLAIN);
            enter(ui, &client);
            let look = Look {
                placeholder: if oauth.secret_saved {
                    SAVED
                } else {
                    "Only if the client has one"
                },
                secret: true,
                ..PLAIN
            };
            let text = &mut *oauth.client_secret;
            let secret = labelled(ui, id.with("secret"), "Client secret", text, None, look);
            enter(ui, &secret);
            let look = Look {
                placeholder: "https://",
                ..PLAIN
            };
            for (key, name, text, problem) in [
                (
                    "issuer",
                    "Issuer, if not the server's own",
                    &mut oauth.issuer,
                    Problem::IssuerInvalid,
                ),
                (
                    "endpoint",
                    "Token endpoint, if not on the issuer's address",
                    &mut oauth.token_endpoint,
                    Problem::TokenEndpointInvalid,
                ),
            ] {
                let address = labelled(ui, id.with(key), name, text, wrong(&[problem]), look);
                enter(ui, &address);
            }
        }
    }
    entered
}

/// `VariableRow`: a name, a value, whether it is a secret, and its removal. Returns whether it is
/// removed, and its two fields.
fn variable_row(
    ui: &mut Ui,
    id: Id,
    variable: &mut VariableDraft,
    http: bool,
    problem: Option<VariableFault>,
    reveal: bool,
) -> (bool, egui::Response, egui::Response) {
    let room = Vec2::new(ui.available_width(), BUTTON);
    let (row, _) = ui.allocate_exact_size(room, egui::Sense::hover());
    let id = id.with(("variable", variable.id));
    ui.push_id(id, |ui| {
        let drop = Rect::from_min_max(Pos2::new(row.right() - BUTTON, row.top()), row.max);
        let label = "Secret";
        let label_width = widgets::text_width(ui, label, font(14.0, Weight::Regular)).ceil();
        let secret = Rect::from_min_max(
            Pos2::new(drop.left() - 8.0 - 24.0 - label_width, row.top()),
            Pos2::new(drop.left() - 8.0, row.bottom()),
        );
        let name = Rect::from_min_size(row.min, Vec2::new(176.0, BUTTON));
        let value = Rect::from_min_max(
            Pos2::new(name.right() + 8.0, row.top()),
            Pos2::new(secret.left() - 8.0, row.bottom()),
        );
        let look = Look {
            placeholder: if http { "Authorization" } else { "API_KEY" },
            invalid: matches!(
                problem,
                Some(VariableFault::Name | VariableFault::Duplicate)
            ),
            ..PLAIN
        };
        let name = field(ui, name, id.with("name"), &mut variable.name, look);
        let look = Look {
            placeholder: if variable.keeps_unread_value() {
                UNREAD
            } else if variable.keeps_saved_value() {
                SAVED
            } else {
                "Value"
            },
            secret: variable.sensitive,
            invalid: problem == Some(VariableFault::Value),
            enabled: true,
        };
        let value = field(ui, value, id.with("value"), &mut variable.value, look);
        // A saved secret becomes plain text only once its value is typed again.
        let saved = variable.keeps_saved_value() || variable.keeps_unread_value();
        if checkbox(ui, secret, label, variable.sensitive, !saved) {
            variable.sensitive = !variable.sensitive;
        }
        let what = if http {
            "Remove header"
        } else {
            "Remove variable"
        };
        let drop = icon_button(ui, drop, "x", what, true).clicked();
        let problem = problem.map(|fault| Fault {
            words: words(Problem::Variable(variable.id, fault)),
            reveal,
        });
        if problem.is_some() {
            fault(ui, problem);
        } else {
            ui.add_space(8.0);
        }
        (drop, name, value)
    })
    .inner
}
