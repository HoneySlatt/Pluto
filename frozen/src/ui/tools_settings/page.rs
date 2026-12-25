//! The Tools page: its sections, drawn from the settings and the server's answers alone. What the
//! user does comes back as `Act`s, which the client carries out once the page is drawn.

use std::collections::HashSet;

use eframe::egui::{
    Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use pluto_core::mcp_servers::{
    self as mcp, AgentServer, DefinedBy, Failure, GatewayOff, Group, Note, Row, Transport,
};
use serde_json::{Value, json};

use super::dialogs::{Owner, Target, gateway_input};
use super::parts::{BUTTON, button, icon_button, wrapped};
use super::{Change, Check, Found, MANAGE, ToolsSettings, WRITE};
use crate::app::App;
use crate::model::Project;
use crate::theme::{self, Weight, font};
use crate::ui::pickers::provider_icon;
use crate::ui::settings::{card_border, card_fill, row_divider, switch};
use crate::ui::widgets::{self, MenuEntry, MenuItem};

const PAD: f32 = 16.0;
/// `min-h-10.5`.
const ROW: f32 = 42.0;
/// `13rem`, the servers' names.
const NAME: f32 = 208.0;
/// The room from which a server is one line of a table (`@min-[42rem]`).
const WIDE: f32 = 672.0;
const GAP: f32 = 12.0;
/// The widest a note or the agents of a server are in the table.
const SIDE: f32 = 176.0;
const AGENT_MENU: &str = "tools-agent";
const ALL_AGENTS: &str = "All agents";
/// The rows that a search in the settings leads to.
pub(crate) const SERVERS_TARGET: &str = "mcp-servers";
pub(crate) const AGENTS_TARGET: &str = "agent-mcp-servers";

/// What the user asks for on the page.
enum Act {
    Add,
    Edit(String),
    Import(AgentServer),
    Remove(String, Owner),
    Switch {
        server: String,
        project: Option<String>,
        on: bool,
    },
    SignIn(String, Target),
    SignOut {
        server: String,
        project: Option<String>,
    },
    Check,
    Find,
    /// An agent's own server is loaded again.
    TurnOn(String),
    Gateway(bool),
    Revoke(Vec<Value>),
    OpenThread(String),
    ToggleApprovals,
    ToggleAgents,
}

/// What stands at the end of a row, from left to right.
enum Control {
    Button {
        label: &'static str,
        primary: bool,
        /// None when it cannot be used now.
        act: Option<Act>,
        /// What it is for, or why it cannot be used.
        tip: String,
    },
    Icon {
        icon: &'static str,
        name: String,
        act: Option<Act>,
    },
    Switch {
        on: bool,
        name: String,
        act: Option<Act>,
    },
    Text(Side),
}

/// A word or two about a server, whose tip says more.
#[derive(Clone)]
struct Side {
    dot: Option<Color32>,
    icons: Vec<(&'static str, Color32)>,
    label: String,
    tip: String,
}

/// A server's row.
struct Line {
    name: String,
    icon: &'static str,
    faded: bool,
    address: String,
    side: Option<Side>,
    /// What stands under it, in its whole width.
    more: Option<String>,
    controls: Vec<Control>,
}

/// The page as it is drawn, from the top down.
struct Page<'a> {
    settings: &'a Value,
    tools: &'a ToolsSettings,
    projects: &'a [Project],
    /// The project whose scope is open.
    project: Option<&'a Project>,
    /// The connection may change the servers, and the settings.
    manage: bool,
    write: bool,
    left: f32,
    width: f32,
    y: f32,
    /// The next row of the card is its first.
    first: bool,
    section: &'static str,
    /// The rows drawn, by their ids.
    rows: HashSet<Id>,
    acts: Vec<Act>,
}

impl App {
    /// The page, from `top`. Returns where its last card ends.
    pub(crate) fn tools_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        if !self.tools_available() {
            let muted = theme::muted_foreground();
            let why = "This server has no MCP servers to manage here: it is older than this \
                version of Pluto. Update it to see them.";
            let at = Pos2::new(left + PAD, top);
            return top + wrapped(ui, at, why, 14.0, muted, width - 2.0 * PAD);
        }
        let project = self.settings_project();
        let own = project.as_ref().filter(|project| {
            let settings = &self.state.config["settings"];
            !mcp::project_servers(settings, &project.id).is_empty()
        });
        let own = own.map(|project| project.id.clone());
        self.check_servers(None);
        if own.is_some() {
            self.check_servers(own.as_deref());
        }
        let failures = mcp::failures(&self.state.config);
        let mut page = Page {
            settings: &self.state.config["settings"],
            tools: &self.tools,
            projects: &self.state.projects,
            project: project.as_ref(),
            manage: self.tools.may(MANAGE),
            write: self.tools.may(WRITE),
            left,
            width,
            y: top,
            first: true,
            section: "",
            rows: HashSet::new(),
            acts: Vec::new(),
        };
        page.failures(ui, &failures);
        page.project_servers(ui);
        let servers = page.environment_servers(ui);
        page.gateway(ui);
        let agents = page.agent_servers(ui);
        page.approvals(ui);
        let sign_in_next = page.sign_in_next();
        let (bottom, acts) = (page.y - 32.0, page.acts);
        self.settings_target_row(ui, SERVERS_TARGET, servers);
        if let Some((card, filter)) = agents {
            self.settings_target_row(ui, AGENTS_TARGET, card);
            if let Some(filter) = filter {
                self.agent_filter_menu(ui, filter);
            }
        }
        for act in acts {
            self.do_in_tools(act);
        }
        // One time only, and not over what the user opened meanwhile.
        if let Some(offered) = sign_in_next {
            let server = self.tools.sign_in_next.take();
            if let Some(server) = server.filter(|_| offered && !self.tools.dialog_open()) {
                self.begin_tools_sign_in(server, Target::Gateway { project: None });
            }
        }
        bottom
    }

    fn do_in_tools(&mut self, act: Act) {
        match act {
            Act::Add => self.add_tools_server(),
            Act::Edit(server) => self.edit_tools_server(&server),
            Act::Import(server) => self.import_tools_server(&server),
            Act::Remove(server, of) => self.ask_to_remove(server, of),
            Act::Switch {
                server,
                project,
                on,
            } => self.write_tools(Change::Switch {
                server,
                project,
                on,
            }),
            Act::SignIn(server, target) => self.begin_tools_sign_in(server, target),
            Act::SignOut { server, project } => {
                let input = gateway_input(&server, project.as_deref());
                let change = Change::SignOut { server, project };
                self.start_tools_job(change, Some(input), None, None);
            }
            Act::Check => self.tools.check_again(),
            Act::Find => self.find_agent_servers(),
            Act::TurnOn(server) => self.write_tools(Change::Agent { server, on: true }),
            Act::Gateway(on) => self.write_tools(Change::Gateway(on)),
            Act::Revoke(approvals) => self.write_tools(Change::Revoke(approvals)),
            Act::OpenThread(thread) => {
                self.settings_page = None;
                self.select_thread(Some(thread));
            }
            Act::ToggleApprovals => self.tools.approvals_open = !self.tools.approvals_open,
            Act::ToggleAgents => {
                let open = self.open_menu.as_deref() == Some(AGENT_MENU);
                self.open_menu = (!open).then(|| AGENT_MENU.to_owned());
            }
        }
    }

    /// The agents to list the servers of.
    fn agent_filter_menu(&mut self, ui: &mut Ui, anchor: Rect) {
        let Found::Read(found) = &self.tools.found else {
            return;
        };
        let agents = agents_of(found);
        let chosen = self.tools.agent.as_deref();
        let mut entries = vec![MenuEntry::Item(MenuItem {
            selected: chosen.is_none(),
            ..MenuItem::new(ALL_AGENTS)
        })];
        entries.extend(agents.iter().map(|(driver, agent)| {
            MenuEntry::Item(MenuItem {
                selected: chosen == Some(driver),
                ..MenuItem::new(agent)
            })
        }));
        let open = &mut self.open_menu;
        if let Some(index) =
            widgets::menu_aligned(ui, open, AGENT_MENU, anchor, false, true, &entries)
        {
            let agent = index.checked_sub(1).and_then(|at| agents.get(at));
            self.tools.agent = agent.map(|(driver, _)| driver.clone());
        }
    }
}

/// The agents that name the servers, by driver and name, in the order they first appear.
fn agents_of(found: &[AgentServer]) -> Vec<(String, String)> {
    let mut agents: Vec<(String, String)> = Vec::new();
    for source in found.iter().flat_map(|server| &server.sources) {
        if !agents.iter().any(|(driver, _)| *driver == source.driver) {
            agents.push((source.driver.clone(), source.agent.clone()));
        }
    }
    agents
}

/// `mcpServerNoteCopy`, with the tone's dot.
fn note_side(note: &Note, project: bool, checking: bool) -> Side {
    let muted = theme::muted_foreground();
    let ready = theme::alpha(muted, 0.45);
    let quiet = theme::alpha(muted, 0.3);
    let (warning, error) = (theme::warning(), theme::error());
    let every = if project {
        "Every agent in this project gets it."
    } else {
        "Every agent gets it."
    };
    let held = "Pluto still holds its sign-in.";
    let plain = "Plain HTTP to another machine; Pluto won't send it a sign-in.";
    let (dot, label, tip) = match note {
        Note::SignedInTurnedOff => (
            warning,
            "Turned off",
            format!("Turned off in settings. {held}"),
        ),
        Note::SignedInLocal => (warning, "Local", format!("Runs on this machine. {held}")),
        Note::SignedInInsecure => (warning, "Plain HTTP", format!("{plain} {held}")),
        Note::Unreachable => (
            error,
            "Unreachable",
            "Couldn't reach it to check for a sign-in.".into(),
        ),
        Note::Headers => (
            ready,
            "Uses headers",
            format!("Uses the headers set here. {every}"),
        ),
        Note::NoSignIn => (ready, "No sign-in", format!("Needs no sign-in. {every}")),
        Note::Local => (
            ready,
            "Local",
            "Runs on this machine; agents start it themselves.".into(),
        ),
        Note::Insecure => (warning, "Plain HTTP", plain.into()),
        Note::TurnedOff => (quiet, "Turned off", "Turned off in settings.".into()),
        Note::Unchecked if checking => {
            (quiet, "Checking\u{2026}", "Checking for a sign-in.".into())
        }
        Note::Unchecked => (
            quiet,
            "Not checked",
            "The server said nothing of its sign-in.".into(),
        ),
        Note::UnknownTransport(kind) if kind.is_empty() => (
            warning,
            "Unknown transport",
            "Its settings don't say how it is reached. It can be turned off or removed.".into(),
        ),
        Note::UnknownTransport(kind) => (
            warning,
            "Unknown transport",
            format!(
                "Uses \"{kind}\", which this version of Pluto doesn't know. It can be turned off \
                 or removed."
            ),
        ),
        Note::UnknownState(state) => (
            warning,
            "Unknown state",
            format!("The server says \"{state}\", which this version of Pluto doesn't know."),
        ),
    };
    Side {
        dot: Some(dot),
        icons: Vec::new(),
        label: label.into(),
        tip,
    }
}

fn transport_icon(transport: Option<Transport>) -> &'static str {
    match transport {
        Some(Transport::Stdio) => "terminal",
        Some(Transport::Unknown(_)) => "circle-dashed",
        Some(Transport::Http) | None => "globe",
    }
}

impl<'a> Page<'a> {
    /// Why the environment's servers cannot be changed here, to those who could.
    fn stopped(&self) -> Option<&'static str> {
        if !self.manage {
            None
        } else if !self.write {
            Some("This connection lacks permission to change settings on the selected environment.")
        } else if self.project.is_some() {
            Some(
                "These servers apply to the whole environment: a switch here is for this project \
                 only. Select All projects to change them.",
            )
        } else {
            None
        }
    }

    /// Whether the environment's servers can be changed here.
    fn editable(&self) -> bool {
        self.manage && self.stopped().is_none()
    }

    /// The states of the environment's servers, or of the project's own.
    fn check(&self, project: Option<&str>) -> &'a Check {
        match project {
            Some(_) => &self.tools.project,
            None => &self.tools.environment,
        }
    }

    /// Whether the server that was just added takes a sign-in, once the list answered for the
    /// settings that hold it. One whose state it could not tell takes none: the sign-in would
    /// begin later, at another check that the user asks for.
    fn sign_in_next(&self) -> Option<bool> {
        let server = self.tools.sign_in_next.as_deref()?;
        let entry = self.settings["mcpServers"].get(server)?;
        let check = &self.tools.environment;
        if check.pending.is_some() || check.asked.is_none() {
            return None;
        }
        let answer = check.answer.as_ref().filter(|_| check.failure.is_none());
        let rows = mcp::rows(&[(server, entry)], answer);
        Some(
            rows.iter()
                .any(|row| row.name == server && row.offers_sign_in()),
        )
    }

    /// A heading, what it is about, then a card around what `rows` draws. Returns the heading's
    /// line and the card.
    fn section(
        &mut self,
        ui: &mut Ui,
        title: &'static str,
        about: &str,
        rows: impl FnOnce(&mut Self, &mut Ui),
    ) -> (Rect, Rect) {
        self.section = title;
        let line = Rect::from_min_size(
            Pos2::new(self.left + PAD, self.y),
            Vec2::new(self.width - PAD, BUTTON),
        );
        let color = theme::alpha(theme::foreground(), 0.7);
        widgets::text_in(ui, line, title, font(14.0, Weight::Regular), color);
        self.y += BUTTON;
        if !about.is_empty() {
            let at = Pos2::new(line.left(), self.y);
            let muted = theme::muted_foreground();
            self.y += wrapped(ui, at, about, 12.0, muted, self.width - 2.0 * PAD);
        }
        self.y += 10.0;
        // Painted last, under the rows, whose height decides it.
        let backdrop = ui.painter().add(Shape::Noop);
        let top = self.y;
        self.y += 1.0;
        self.first = true;
        rows(self, ui);
        let card = Rect::from_min_max(
            Pos2::new(self.left, top),
            Pos2::new(self.left + self.width, self.y + 1.0),
        );
        let stroke = Stroke::new(1.0, card_border());
        let radius = CornerRadius::same(14);
        let shape = eframe::egui::epaint::RectShape::new(
            card,
            radius,
            card_fill(),
            stroke,
            StrokeKind::Inside,
        );
        ui.painter().set(backdrop, shape);
        self.y = card.bottom() + 32.0;
        (line, card)
    }

    /// The hairline above every row but a card's first.
    fn divide(&mut self, ui: &Ui) {
        if !std::mem::take(&mut self.first) {
            let line = Rect::from_min_size(
                Pos2::new(self.left + 1.0, self.y),
                Vec2::new(self.width - 2.0, 1.0),
            );
            ui.painter().rect_filled(line, 0.0, row_divider());
            self.y += 1.0;
        }
    }

    /// A row of text in small print.
    fn notice(&mut self, ui: &mut Ui, text: &str, controls: Vec<Control>) {
        self.divide(ui);
        let end = controls_width(ui, &controls);
        let width = self.width - 2.0 * PAD - if end > 0.0 { end + GAP } else { 0.0 };
        let muted = theme::muted_foreground();
        let at = Pos2::new(self.left + PAD, self.y + 10.0);
        let text = wrapped(ui, at, text, 12.0, muted, width);
        let height = (text + 20.0).max(if end > 0.0 { ROW } else { 0.0 });
        let id = self.row_id("notice");
        self.controls(ui, id, self.y + height / 2.0, controls);
        self.y += height;
    }

    /// `SettingsRow`: a title, what it means, and its controls.
    fn row(&mut self, ui: &mut Ui, title: &str, about: &str, controls: Vec<Control>) {
        self.divide(ui);
        let end = controls_width(ui, &controls);
        let width = self.width - 2.0 * PAD - if end > 0.0 { end + GAP } else { 0.0 };
        let at = Pos2::new(self.left + PAD, self.y + 12.0);
        let line = Rect::from_min_size(at, Vec2::new(width, 20.0));
        let medium = font(14.0, Weight::Medium);
        let id = self.row_id(title);
        told(
            ui,
            line,
            id.with("title"),
            title,
            medium,
            theme::foreground(),
        );
        let mut height = 12.0 + 20.0 + 12.0;
        if !about.is_empty() {
            let muted = theme::muted_foreground();
            let at = at + Vec2::new(0.0, 22.0);
            height += 2.0 + wrapped(ui, at, about, 12.0, muted, width);
        }
        self.controls(ui, id, self.y + height / 2.0, controls);
        self.y += height;
    }

    /// The id of the section's row `name`. It is no place in a list: a press and its release must
    /// not fall on two servers when the rows move between them.
    fn row_id(&mut self, name: &str) -> Id {
        let mut id = Id::new((self.section, name));
        // Two agents may each have a server of this name.
        while !self.rows.insert(id) {
            id = id.with("next");
        }
        id
    }

    /// Lays `controls` out to the end of the row `id`, whose middle is `middle`.
    fn controls(&mut self, ui: &mut Ui, id: Id, middle: f32, controls: Vec<Control>) {
        let ui = &mut ui.new_child(UiBuilder::new().id_salt(id));
        let mut right = self.left + self.width - PAD;
        for control in controls.into_iter().rev() {
            let width = control_width(ui, &control);
            let place = Rect::from_center_size(
                Pos2::new(right - width / 2.0, middle.round()),
                Vec2::new(width, BUTTON),
            );
            right = place.left() - 6.0;
            match control {
                Control::Button {
                    label,
                    primary,
                    act,
                    tip,
                } => {
                    let response = button(ui, place, None, label, primary, act.is_some());
                    let clicked = response.clicked();
                    if !tip.is_empty() {
                        response.on_hover_text(&tip).on_disabled_hover_text(tip);
                    }
                    self.acts.extend(act.filter(|_| clicked));
                }
                Control::Icon { icon, name, act } => {
                    let response = icon_button(ui, place, icon, &name, act.is_some());
                    self.acts.extend(act.filter(|_| response.clicked()));
                }
                Control::Switch { on, name, act } => {
                    let mut child = ui.new_child(UiBuilder::new().max_rect(place));
                    if act.is_none() {
                        child.disable();
                    }
                    let at = place.right_center();
                    let clicked = switch(&child, at.x, at.y, on, "server", &name);
                    self.acts.extend(act.filter(|_| clicked));
                }
                Control::Text(side) => side.show(ui, place, id.with("text")),
            }
        }
    }

    /// The servers of a table, under their headings. In a narrow page each is a few lines.
    fn table(
        &mut self,
        ui: &mut Ui,
        headings: [&str; 3],
        groups: Vec<(Option<&'static str>, Vec<Line>)>,
    ) {
        let wide = self.width >= WIDE;
        let lines = || groups.iter().flat_map(|(_, lines)| lines);
        let widest = |widths: &mut dyn Iterator<Item = f32>| widths.fold(0.0, f32::max);
        let end = widest(&mut lines().map(|line| controls_width(ui, &line.controls)));
        let sides = lines().filter_map(|line| line.side.as_ref());
        let side = widest(&mut sides.map(|side| side.width(ui))).min(SIDE);
        let end = if end > 0.0 { end + GAP } else { 0.0 };
        let inner = Rect::from_min_max(
            Pos2::new(self.left + PAD, 0.0),
            Pos2::new(self.left + self.width - PAD - end, 0.0),
        );
        // Where the address and the note begin.
        let columns = [
            inner.left() + NAME + GAP,
            inner.right() - if side > 0.0 { side + GAP } else { 0.0 },
        ];
        if wide {
            self.divide(ui);
            let muted = theme::alpha(theme::muted_foreground(), 0.75);
            for (text, left) in headings.iter().zip([inner.left(), columns[0], columns[1]]) {
                let left = if left == columns[1] { left + GAP } else { left };
                let line = Rect::from_min_max(
                    Pos2::new(left, self.y),
                    Pos2::new(inner.right(), self.y + 32.0),
                );
                widgets::text_in(ui, line, text, font(12.0, Weight::Regular), muted);
            }
            self.y += 32.0;
        }
        for (group, lines) in groups {
            if let Some(group) = group {
                self.divide(ui);
                let line = Rect::from_min_size(
                    Pos2::new(inner.left(), self.y + 10.0),
                    Vec2::new(inner.width(), 16.0),
                );
                let medium = font(12.0, Weight::Medium);
                widgets::text_in(ui, line, group, medium, theme::muted_foreground());
                self.y += 30.0;
                self.first = true;
            }
            for line in lines {
                self.line(ui, line, wide, inner, columns);
            }
        }
    }

    fn line(&mut self, ui: &mut Ui, line: Line, wide: bool, inner: Rect, columns: [f32; 2]) {
        self.divide(ui);
        let muted = theme::muted_foreground();
        let top = self.y;
        // In a narrow page the note stands by the name, and the agents under the address.
        let stacked = line.side.as_ref().is_some_and(|side| side.dot.is_none());
        let height = if wide {
            ROW
        } else {
            let lines = 1 + u8::from(!line.address.is_empty()) + u8::from(stacked);
            (16.0 + 22.0 * f32::from(lines)).max(ROW)
        };
        let span = |left: f32, right: f32, y: f32, height: f32| {
            Rect::from_min_max(Pos2::new(left, y), Pos2::new(right, y + height))
        };
        let at = |lines: f32| top + 8.0 + 22.0 * lines;
        let (name, address, side) = if wide {
            let end = match line.side {
                Some(_) => columns[1],
                None => inner.right(),
            };
            (
                span(inner.left(), inner.left() + NAME, top, height),
                span(columns[0], end, top, height),
                span(columns[1] + GAP, inner.right(), top, height),
            )
        } else {
            let note = line.side.as_ref().filter(|_| !stacked);
            let note = note.map_or(0.0, |side| side.width(ui) + GAP);
            let title = 24.0 + widgets::text_width(ui, &line.name, font(14.0, Weight::Medium));
            let title = title.ceil().min((inner.width() - note).max(80.0));
            let under = inner.left() + 24.0;
            let y = if line.address.is_empty() && !stacked {
                top + (height - 22.0) / 2.0
            } else {
                at(0.0)
            };
            let name = span(inner.left(), inner.left() + title, y, 22.0);
            let address = span(under, inner.right(), at(1.0), 22.0);
            let side = if stacked {
                let row = 1.0 + f32::from(u8::from(!line.address.is_empty()));
                span(under, inner.right(), at(row), 22.0)
            } else {
                span(name.right() + GAP, inner.right(), y, 22.0)
            };
            (name, address, side)
        };
        let fade = if line.faded { 0.55 } else { 1.0 };
        let icon = Rect::from_min_size(name.min, Vec2::new(16.0, name.height()));
        theme::paint_icon(ui, line.icon, icon, 16.0, theme::alpha(muted, fade));
        let color = if line.faded {
            muted
        } else {
            theme::foreground()
        };
        let title = Rect::from_min_max(name.min + Vec2::new(24.0, 0.0), name.max);
        let id = self.row_id(&line.name);
        let medium = font(14.0, Weight::Medium);
        told(ui, title, id.with("name"), &line.name, medium, color);
        if !line.address.is_empty() {
            let mono = theme::mono(12.0);
            told(ui, address, id.with("address"), &line.address, mono, muted);
        }
        if let Some(shown) = &line.side {
            shown.show(ui, side, id.with("side"));
        }
        self.controls(ui, id, top + height / 2.0, line.controls);
        self.y = top + height;
        if let Some(more) = &line.more {
            let left = if wide {
                columns[0]
            } else {
                inner.left() + 24.0
            };
            let at = Pos2::new(left, self.y - 6.0);
            self.y += wrapped(ui, at, more, 12.0, muted, inner.right() - left);
        }
    }

    /// The rows of the servers in `entries`, and the notices above them.
    fn server_rows(&mut self, ui: &mut Ui, entries: &[(&str, &Value)], project: Option<&Project>) {
        let id = project.map(|project| project.id.as_str());
        let check = self.check(id);
        // An older server ignores the project, and lists the environment's servers.
        let answer = check.answer.as_ref().filter(|answer| {
            let of = answer["projectId"].as_str();
            id.is_none() || of == id
        });
        let checking = check.pending.is_some();
        let failure = check.failure.clone();
        let mut rows = mcp::rows(entries, answer);
        // One that only the last answer holds was removed since, until the next answer says not.
        rows.retain(|row| row.entry.is_some() || !checking);
        let (rows, headed) = mcp::grouped(rows);
        if self.settings["mcpGatewayEnabled"] != true
            && let Some(off) = mcp::gateway_off(&rows)
        {
            let text = match off {
                GatewayOff::SignIn => "The MCP gateway is off, so you can't sign in here.",
                GatewayOff::Use => "The MCP gateway is off, so agents don't use these sign-ins.",
                GatewayOff::Both => "The MCP gateway is off. Turn it on to use sign-ins here.",
            };
            self.notice(ui, text, Vec::new());
        }
        if project.is_none()
            && let Some(stopped) = self.stopped()
        {
            self.notice(ui, stopped, Vec::new());
        }
        if let Some(failure) = failure {
            let again = Control::Button {
                label: "Try again",
                primary: false,
                act: Some(Act::Check),
                tip: String::new(),
            };
            self.row(ui, "Couldn't check your MCP servers", &failure, vec![again]);
        }
        if rows.is_empty() {
            let about = if self.manage {
                "Add one here, or from the servers your agents use below."
            } else {
                "No MCP servers configured on this environment."
            };
            self.row(ui, "No MCP servers", about, Vec::new());
            return;
        }
        let mut groups: Vec<(Option<&'static str>, Vec<Line>)> = Vec::new();
        let mut last = None;
        for row in &rows {
            let group = row.group();
            if last.replace(group) != Some(group) {
                let heading = match group {
                    Group::SignedIn => "Signed in",
                    Group::NeedsSignIn => "Needs sign-in",
                    Group::Other => "Other servers",
                };
                groups.push((headed.then_some(heading), Vec::new()));
            }
            let line = self.server_line(row, project, checking);
            if let Some((_, lines)) = groups.last_mut() {
                lines.push(line);
            }
        }
        self.table(ui, ["Server", "Address or command", ""], groups);
    }

    fn server_line(&self, row: &Row, project: Option<&Project>, checking: bool) -> Line {
        let name = row.name.to_owned();
        let id = project.map(|project| project.id.clone());
        // One of the environment's servers, as the project whose scope is open has it.
        let scope = self.project.filter(|_| project.is_none());
        let switched = scope.and_then(|scope| mcp::project_entry(self.settings, &scope.id, &name));
        let replaced = switched.is_some_and(|entry| !entry["transport"].is_null());
        let of = scope.map(|scope| scope.id.clone()).or(id.clone());
        let turning = self.tools.job(|change| {
            matches!(change, Change::Switch { server, project, .. }
                if *server == name && *project == of)
        });
        let on = match (turning, switched.filter(|_| !replaced)) {
            (Some(Change::Switch { on, .. }), _) => *on,
            (_, Some(entry)) => mcp::is_on(entry),
            _ => row.is_on(),
        };
        let note = row.note();
        let side = if replaced {
            Some(Side {
                dot: Some(theme::alpha(theme::muted_foreground(), 0.3)),
                icons: Vec::new(),
                label: "Replaced".into(),
                tip: "This project has its own server with this name.".into(),
            })
        } else if let Some(entry) = switched {
            let on = mcp::is_on(entry);
            Some(Side {
                dot: Some(theme::alpha(theme::muted_foreground(), 0.45)),
                icons: Vec::new(),
                label: if on { "On here" } else { "Off here" }.into(),
                tip: format!(
                    "Turned {} for this project; the environment has it {}.",
                    if on { "on" } else { "off" },
                    if row.is_on() { "on" } else { "off" },
                ),
            })
        } else {
            let project = project.is_some();
            note.as_ref().map(|note| note_side(note, project, checking))
        };
        let unknown = row.entry.map(mcp::unknown_fields).unwrap_or_default();
        let transport = row.entry.map(mcp::transport);
        Line {
            icon: transport_icon(transport.clone()),
            faded: !on || replaced,
            address: row.summary.clone(),
            side,
            more: (!unknown.is_empty()).then(|| {
                let fields = unknown.join(", ");
                format!("Settings this version of Pluto doesn't know, kept as they are: {fields}")
            }),
            controls: if self.manage {
                self.server_controls(row, project, replaced, on, checking)
            } else {
                Vec::new()
            },
            name,
        }
    }

    fn server_controls(
        &self,
        row: &Row,
        project: Option<&Project>,
        replaced: bool,
        on: bool,
        checking: bool,
    ) -> Vec<Control> {
        let name = row.name.to_owned();
        let id = project.map(|project| project.id.clone());
        let mut controls = Vec::new();
        let button = |label, primary, act, tip: String| Control::Button {
            label,
            primary,
            act,
            tip,
        };
        if row.is_signed_in() {
            let leaving = self.tools.job(|change| {
                matches!(change, Change::SignOut { server, project }
                    if *server == name && *project == id)
            });
            let act = Act::SignOut {
                server: name.clone(),
                project: id.clone(),
            };
            controls.push(match leaving {
                Some(_) => button("Signing out\u{2026}", false, None, String::new()),
                None => button("Sign out", false, Some(act), format!("Sign out of {name}")),
            });
        } else if row.group() == Group::NeedsSignIn {
            let offered = row.offers_sign_in();
            let target = Target::Gateway {
                project: id.clone(),
            };
            let act = offered.then(|| Act::SignIn(name.clone(), target));
            let tip = if offered {
                format!("Sign in to {name}")
            } else {
                "Turn the MCP gateway on to sign in here.".into()
            };
            controls.push(button("Sign in", offered, act, tip));
        } else if row.note() == Some(Note::Unreachable) {
            let (label, act) = if checking {
                ("Checking\u{2026}", None)
            } else {
                ("Check again", Some(Act::Check))
            };
            controls.push(button(label, false, act, format!("Check {name} again")));
        }
        let Some(entry) = row.entry else {
            return controls;
        };
        // The scope of a project changes its own servers, and switches the environment's.
        let editable = if project.is_some() {
            self.write
        } else {
            self.editable()
        };
        let scoped = self.project.is_some();
        let known = !matches!(mcp::transport(entry), Transport::Unknown(_));
        // Each change goes over the settings as they are: the next waits for the last to be in them.
        let scope = self.project.map(|project| project.id.as_str());
        let busy = self.tools.job(|change| change.writes(&name, scope));
        let free = busy.is_none();
        if !scoped && known {
            controls.push(Control::Icon {
                icon: "pencil",
                name: format!("Edit {name}"),
                act: (editable && free).then(|| Act::Edit(name.clone())),
            });
        }
        if !scoped || project.is_some() {
            let of = match project {
                Some(project) => Owner::Project {
                    id: project.id.clone(),
                    folder: project.workspace_root.clone(),
                },
                None => Owner::Environment,
            };
            controls.push(Control::Icon {
                icon: "trash-2",
                name: format!("Remove {name} from Pluto"),
                act: (editable && free).then(|| Act::Remove(name.clone(), of)),
            });
        }
        if !replaced {
            let act = Act::Switch {
                server: name.clone(),
                project: self.project.map(|project| project.id.clone()),
                on: !on,
            };
            controls.push(Control::Switch {
                on,
                name,
                act: (self.write && free).then_some(act),
            });
        }
        controls
    }

    /// "Needs attention": the servers that did not start in an agent's latest session.
    fn failures(&mut self, ui: &mut Ui, failures: &[Failure]) {
        let here = |failure: &&Failure| match (&failure.project, self.project) {
            (Some(of), Some(project)) => *of == project.id,
            _ => true,
        };
        let failures: Vec<&Failure> = failures.iter().filter(here).collect();
        if !self.manage || failures.is_empty() {
            return;
        }
        self.section(ui, "Needs attention", "", |page, ui| {
            for failure in failures {
                page.failure(ui, failure);
            }
        });
    }

    fn failure(&mut self, ui: &mut Ui, failure: &Failure) {
        let Failure { name, provider, .. } = failure;
        let mut controls = Vec::new();
        if let Some((thread, provider_thread)) = &failure.sign_in {
            controls.push(Control::Button {
                label: "Open thread",
                primary: false,
                act: Some(Act::OpenThread(thread.clone())),
                tip: String::new(),
            });
            let target = Target::Session {
                thread: thread.clone(),
                provider_thread: provider_thread.clone(),
            };
            controls.push(Control::Button {
                label: "Sign in",
                primary: false,
                act: Some(Act::SignIn(name.clone(), target)),
                tip: format!("Sign in to {name}"),
            });
        }
        let of = match &failure.defined_by {
            DefinedBy::Environment => {
                let entry = self.settings["mcpServers"].get(name);
                entry.map(|_| (Owner::Environment, self.editable()))
            }
            DefinedBy::Project(id) => {
                let entry = mcp::project_entry(self.settings, id, name);
                let entry = entry.filter(|entry| !entry["transport"].is_null());
                let of = Owner::Project {
                    id: id.clone(),
                    folder: self.folder(id),
                };
                entry.map(|_| (of, self.write))
            }
            DefinedBy::Agent => {
                let own = mcp::is_own_server(self.settings, name);
                (failure.can_disable && !own).then(|| (Owner::Agent, self.editable()))
            }
            DefinedBy::Unknown => None,
        };
        if let Some((of, allowed)) = of {
            let scope = match &of {
                Owner::Project { id, .. } => Some(id.as_str()),
                Owner::Environment | Owner::Agent => None,
            };
            let agent = matches!(of, Owner::Agent);
            let busy = self.tools.job(|change| {
                change.writes(name, scope) || (agent && change.writes_agent_servers())
            });
            let allowed = allowed && busy.is_none();
            controls.push(Control::Button {
                label: "Remove",
                primary: false,
                act: allowed.then(|| Act::Remove(name.clone(), of)),
                tip: self
                    .stopped()
                    .filter(|_| !allowed)
                    .unwrap_or_default()
                    .into(),
            });
        }
        let title = match &failure.project {
            Some(id) => format!("{name} \u{b7} {}", self.project_title(id)),
            None => name.clone(),
        };
        let about = if failure.sign_in.is_some() {
            format!("{provider} needs a sign-in")
        } else {
            format!("Failed to start in {provider}")
        };
        self.row(ui, &title, &about, controls);
    }

    fn project_title(&self, id: &str) -> String {
        let project = self.projects.iter().find(|project| project.id == id);
        project.map_or(id, |project| &project.title).to_owned()
    }

    fn folder(&self, id: &str) -> String {
        let project = self.projects.iter().find(|project| project.id == id);
        project
            .map_or(id, |project| &project.workspace_root)
            .to_owned()
    }

    fn project_servers(&mut self, ui: &mut Ui) {
        let Some(project) = self.project else {
            return;
        };
        let own = mcp::project_servers(self.settings, &project.id);
        if own.is_empty() {
            return;
        }
        let about = "Only agents working in this project get these.";
        self.section(ui, "This project's servers", about, |page, ui| {
            page.server_rows(ui, &own, Some(project));
        });
    }

    /// The environment's servers; returns their card.
    fn environment_servers(&mut self, ui: &mut Ui) -> Rect {
        let servers = mcp::environment_servers(self.settings);
        let servers: Vec<(&str, &Value)> = servers
            .into_iter()
            .flatten()
            .map(|(name, entry)| (name.as_str(), entry))
            .collect();
        let (line, card) = self.section(ui, "MCP servers", "", |page, ui| {
            page.server_rows(ui, &servers, None);
        });
        if self.manage {
            let label = "Add server";
            let width = widgets::outline_button_width(ui, true, label);
            let place = Rect::from_min_max(
                Pos2::new(self.left + self.width - width, line.top()),
                Pos2::new(self.left + self.width, line.bottom()),
            );
            let editable = self.editable();
            let response = button(ui, place, Some("plus"), label, false, editable);
            if response.clicked() {
                self.acts.push(Act::Add);
            }
            if let Some(stopped) = self.stopped() {
                response.on_disabled_hover_text(stopped);
            }
        }
        card
    }

    /// The switch that sign-ins here need, which T3 keeps in its Labs.
    fn gateway(&mut self, ui: &mut Ui) {
        if !self.manage || !self.settings["mcpGatewayEnabled"].is_boolean() {
            return;
        }
        let turning = self
            .tools
            .job(|change| matches!(change, Change::Gateway(_)));
        let on = match turning {
            Some(Change::Gateway(on)) => *on,
            _ => self.settings["mcpGatewayEnabled"] == true,
        };
        let act = (self.write && turning.is_none()).then_some(Act::Gateway(!on));
        self.section(ui, "Sign-ins", "", |page, ui| {
            let about = "Agents reach HTTP MCP servers through Pluto, which signs them in and \
                keeps the sign-in out of the agent's config. Servers signed in elsewhere sign in \
                again here. Open threads switch over when their agent restarts.";
            let title = "MCP gateway";
            let name = title.to_owned();
            page.row(ui, title, about, vec![Control::Switch { on, name, act }]);
        });
    }

    /// "Found in your agents"; returns its card, and the place of the agents' menu if there is
    /// one.
    fn agent_servers(&mut self, ui: &mut Ui) -> Option<(Rect, Option<Rect>)> {
        if !self.manage {
            return None;
        }
        let about = "Servers from your agents' own configs. Adding one copies it to Pluto \
            without changing their files.";
        let (line, card) = self.section(ui, "Found in your agents", about, |page, ui| {
            page.found_rows(ui);
        });
        let Found::Read(found) = &self.tools.found else {
            return Some((card, None));
        };
        let agents = agents_of(found);
        if agents.len() < 2 {
            return Some((card, None));
        }
        let chosen = agents
            .iter()
            .find(|(driver, _)| self.tools.agent.as_ref() == Some(driver));
        let label = chosen.map_or(ALL_AGENTS, |(_, agent)| agent);
        let width = widgets::outline_button_width(ui, false, label) + 20.0;
        let place = Rect::from_min_max(
            Pos2::new(self.left + self.width - width, line.top()),
            Pos2::new(self.left + self.width, line.bottom()),
        );
        let response = button(ui, place, None, label, false, true);
        let chevron = Rect::from_min_max(Pos2::new(place.right() - 22.0, place.top()), place.max);
        theme::paint_icon(ui, "chevron-down", chevron, 14.0, theme::muted_foreground());
        if response.on_hover_text("Show servers from").clicked() {
            self.acts.push(Act::ToggleAgents);
        }
        Some((card, Some(place)))
    }

    fn found_rows(&mut self, ui: &mut Ui) {
        let find = |label| Control::Button {
            label,
            primary: false,
            act: Some(Act::Find),
            tip: String::new(),
        };
        let mut found: &[AgentServer] = &[];
        match &self.tools.found {
            Found::Unasked => {
                let about = "The server then reads the config files of Claude, Codex, Grok \
                    Build, Kiro, Antigravity and fx. Nothing reads them before you ask.";
                self.row(ui, "Look for servers", about, vec![find("Look")]);
            }
            Found::Reading(_) => {
                self.row(ui, "Reading your agents' configs\u{2026}", "", Vec::new());
            }
            Found::Failed(error) => {
                let title = "Couldn't read your agents' configs";
                self.row(ui, title, &error.clone(), vec![find("Try again")]);
            }
            Found::Read(servers) => found = servers,
        }
        let nothing = serde_json::Map::new();
        let servers = mcp::environment_servers(self.settings).unwrap_or(&nothing);
        let agents = agents_of(found);
        let chosen = self.tools.agent.as_ref();
        let chosen = chosen.filter(|agent| agents.iter().any(|(driver, _)| driver == *agent));
        let mut shown: Vec<AgentServer> = found
            .iter()
            .filter(|server| {
                chosen.is_none_or(|agent| server.sources.iter().any(|s| s.driver == *agent))
            })
            .cloned()
            .collect();
        mcp::sort_agent_servers(&mut shown, servers);
        let mut lines: Vec<Line> = shown
            .into_iter()
            .map(|server| self.found_line(server, servers))
            .collect();
        // One that is off may come from a file that the server does not read, such as a plugin's.
        if chosen.is_none() {
            for name in mcp::agent_servers_off(self.settings) {
                let listed = found.iter().any(|server| server.name == name);
                if !listed && mcp::is_agent_server_off(self.settings, &name) {
                    lines.push(Line {
                        controls: vec![self.turn_on(&name)],
                        name,
                        icon: "circle-dashed",
                        faded: true,
                        address: String::new(),
                        side: None,
                        more: None,
                    });
                }
            }
        }
        if !lines.is_empty() {
            let headings = ["Server", "Address or command", "From"];
            self.table(ui, headings, vec![(None, lines)]);
        } else if matches!(self.tools.found, Found::Read(_)) {
            let about = "None of Claude, Codex, Grok Build, Kiro, Antigravity or fx names one in its \
                 config.";
            self.row(ui, "No MCP servers found", about, Vec::new());
        }
    }

    fn found_line(&self, server: AgentServer, servers: &serde_json::Map<String, Value>) -> Line {
        let added = server.is_added(servers);
        let off = mcp::is_agent_server_off(self.settings, &server.name);
        let muted = theme::muted_foreground();
        let text = |icons, dot, label: &str, tip: String| {
            Control::Text(Side {
                dot,
                icons,
                label: label.into(),
                tip,
            })
        };
        let control = if off {
            self.turn_on(&server.name)
        } else if added {
            text(
                vec![("check", muted)],
                None,
                "Added",
                "Already in Pluto.".into(),
            )
        } else if let Some(uses) = &server.unsupported {
            let uses = match uses.as_str() {
                "sse" => "SSE",
                "" => "a transport",
                other => other,
            };
            let tip = format!("Uses {uses}, which Pluto doesn't support.");
            text(Vec::new(), Some(theme::warning()), "Unsupported", tip)
        } else {
            let editable = self.editable();
            let tip = match self.stopped() {
                Some(stopped) => stopped.into(),
                None => format!("Add {} to Pluto", server.name),
            };
            Control::Button {
                label: "Add",
                primary: false,
                act: editable.then(|| Act::Import(server.clone())),
                tip,
            }
        };
        let mut icons = Vec::new();
        for source in &server.sources {
            if let Some(icon) = provider_icon(&source.driver)
                && !icons.contains(&icon)
            {
                icons.push(icon);
            }
        }
        Line {
            icon: transport_icon(
                server
                    .transport
                    .as_ref()
                    .map(|transport| mcp::transport(&json!({"transport": transport}))),
            ),
            faded: off || added || server.unsupported.is_some(),
            address: match (&server.transport, server.unsupported.as_deref()) {
                (Some(transport), _) => mcp::summary(transport),
                (None, Some("sse")) => "SSE transport".into(),
                (None, _) => String::new(),
            },
            side: Some(Side {
                dot: None,
                icons,
                label: server.sources_compact(),
                tip: server.sources_detail(),
            }),
            more: None,
            controls: vec![control],
            name: server.name,
        }
    }

    /// "Turn on", for an agent's own server that sessions skip.
    fn turn_on(&self, name: &str) -> Control {
        let turning = self.tools.job(Change::writes_agent_servers);
        let allowed = self.editable() && turning.is_none();
        let tip = match self.stopped() {
            Some(stopped) => stopped.into(),
            None => format!("Turn {name} back on for agents in Pluto"),
        };
        Control::Button {
            label: "Turn on",
            primary: false,
            act: allowed.then(|| Act::TurnOn(name.to_owned())),
            tip,
        }
    }

    /// The server's own tools that an agent may always use, folded.
    fn approvals(&mut self, ui: &mut Ui) {
        let approvals = self.settings["codexMcpToolApprovals"].as_array();
        let here = |approval: &&Value| {
            let project = approval["projectId"].as_str();
            self.project.is_none_or(|open| project == Some(&open.id))
        };
        let approvals: Vec<Value> = approvals
            .into_iter()
            .flatten()
            .filter(here)
            .cloned()
            .collect();
        if approvals.is_empty() {
            return;
        }
        let open = self.tools.approvals_open;
        let revoking = self.tools.job(|change| matches!(change, Change::Revoke(_)));
        let allowed = self.write && revoking.is_none();
        let revoke = |label, approvals: Vec<Value>| Control::Button {
            label,
            primary: false,
            act: allowed.then_some(Act::Revoke(approvals)),
            tip: String::new(),
        };
        self.section(ui, "Pluto tools", "", |page, ui| {
            let count = format!("{} always allowed", approvals.len());
            let label = if open { "Hide" } else { "Show" };
            let fold = Control::Button {
                label,
                primary: false,
                act: Some(Act::ToggleApprovals),
                tip: String::new(),
            };
            page.row(ui, &count, "", vec![fold]);
            if !open {
                return;
            }
            for approval in &approvals {
                let text = |key: &str| approval[key].as_str().unwrap_or_default();
                let instance = text("instanceId");
                let named = &page.settings["providerInstances"][instance]["displayName"];
                let provider = match named.as_str() {
                    Some(name) => name,
                    None if instance == "codex" => "Codex",
                    None => instance,
                };
                let project = page.project_title(text("projectId"));
                let about = format!("{project} \u{b7} {provider}");
                let control = revoke("Revoke", vec![approval.clone()]);
                page.row(ui, text("tool"), &about, vec![control]);
            }
            let all = revoke("Reset all", approvals.clone());
            page.notice(ui, "", vec![all]);
        });
    }
}

/// Text on one line, whole in its tip when it is cut.
fn told(ui: &Ui, rect: Rect, id: Id, text: &str, size: eframe::egui::FontId, color: Color32) {
    let whole = widgets::text_width(ui, text, size.clone());
    widgets::text_in(ui, rect, text, size, color);
    if whole > rect.width() {
        ui.interact(rect, id, Sense::hover()).on_hover_text(text);
    }
}

fn control_width(ui: &Ui, control: &Control) -> f32 {
    match control {
        Control::Button { label, .. } => widgets::outline_button_width(ui, false, label),
        Control::Icon { .. } => BUTTON,
        Control::Switch { .. } => 30.0,
        Control::Text(side) => side.width(ui),
    }
}

fn controls_width(ui: &Ui, controls: &[Control]) -> f32 {
    let widths = controls.iter().map(|control| control_width(ui, control));
    let gaps = 6.0 * controls.len().saturating_sub(1) as f32;
    widths.sum::<f32>() + gaps
}

impl Side {
    fn width(&self, ui: &Ui) -> f32 {
        let text = widgets::text_width(ui, &self.label, font(12.0, Weight::Regular)).ceil();
        let dot = if self.dot.is_some() { 14.0 } else { 0.0 };
        dot + 18.0 * self.icons.len() as f32 + text + 1.0
    }

    fn show(&self, ui: &Ui, rect: Rect, id: Id) {
        let mut left = rect.left();
        let middle = rect.center().y;
        if let Some(dot) = self.dot {
            ui.painter()
                .circle_filled(Pos2::new(left + 4.0, middle), 4.0, dot);
            left += 14.0;
        }
        for (icon, tint) in &self.icons {
            let slot =
                Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(14.0, rect.height()));
            theme::paint_icon(ui, icon, slot, 14.0, *tint);
            left += 18.0;
        }
        let text = Rect::from_min_max(Pos2::new(left, rect.top()), rect.max);
        let regular = font(12.0, Weight::Regular);
        widgets::text_in(ui, text, &self.label, regular, theme::muted_foreground());
        ui.interact(rect, id, Sense::hover())
            .on_hover_text(&self.tip);
    }
}
