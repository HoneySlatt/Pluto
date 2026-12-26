//! The dialog that links a machine, for the page and for an agent's request, and the question
//! before one is forgotten.

use std::sync::Arc;

use eframe::egui::{
    self, CornerRadius, Id, Key, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use pluto_core::agent_requests::filled;
use pluto_core::peer_links::{
    self, ANSWER_REQUEST, Access, Asked, Health, LINK, Machine, Named, PairingLink, Target,
    access_label, asked, hinted, in_the_clear, is_loopback, origin, pairing_link, typed_origin,
};
use zeroize::Zeroizing;

use super::{Dialog, Job, Listing, What};
use crate::app::App;
use crate::model::TurnItem;
use crate::theme::{self, Weight, font};
use crate::ui::dialog_parts::{Row, radio_rows, say};
use crate::ui::secret_field::{forget_typing, forget_undo, take_pasted};
use crate::ui::settings_parts::{Go, Heading, Said, confirm, dialog, show_focus};
use crate::ui::{request_wait, widgets};

const ADDRESS: &str = "peer-link-address";
const CODE: &str = "peer-link-code";

/// The dialog's state.
pub(super) struct Form {
    purpose: Purpose,
    /// What was picked in the list of machines, where there is one.
    pick: Option<Pick>,
    /// None until something is typed: the field then holds the address the machine is known by.
    address: Option<String>,
    code: Zeroizing<String>,
    /// Where the code goes. It was typed for there, and never goes to another place. None before
    /// the first frame.
    code_for: Option<String>,
    /// A pairing link that was typed in a field, until the next frame takes it apart.
    link: Option<PairingLink>,
    access: Access,
    /// The key of the request on its way.
    pub(super) job: Option<String>,
    pub(super) failure: Option<String>,
}

enum Purpose {
    New,
    /// Links this machine again.
    Again(Named),
    Request(Arc<TurnItem>),
}

#[derive(Clone, PartialEq)]
enum Pick {
    Machine(Named),
    Address,
}

/// What the dialog is about to do.
enum Goal {
    /// The machines already linked are being asked for.
    Loading,
    /// No machine is chosen yet.
    Choose,
    /// The request is met by the link there is already.
    Existing(Named, String),
    New(New),
}

/// A link to make.
struct New {
    /// The machine that must answer, when it is known.
    expected: Option<Named>,
    /// Where the code goes. Empty until an address that leads somewhere is typed.
    urls: Vec<String>,
    /// What the field of the address holds, where there is one.
    field: Option<String>,
    /// The server knows `urls` as the machine's. Anything can answer at another address.
    known: bool,
}

impl New {
    /// What the code is typed for.
    fn place(&self) -> String {
        let machine = self.expected.as_ref().map_or("", |machine| &machine.id);
        format!("{machine}\n{}", self.urls.join("\n"))
    }

    /// The first of `urls`, when the server would send the code to none of them.
    fn refused(&self) -> Option<&String> {
        let first = self.urls.first()?;
        self.urls
            .iter()
            .all(|url| in_the_clear(url))
            .then_some(first)
    }
}

impl Form {
    fn new(purpose: Purpose) -> Self {
        Self {
            purpose,
            pick: None,
            address: None,
            code: Zeroizing::default(),
            code_for: None,
            link: None,
            access: Access::ReadOnly,
            job: None,
            failure: None,
        }
    }

    pub(super) fn request_of(item: Arc<TurnItem>) -> Self {
        Self::new(Purpose::Request(item))
    }

    pub(super) fn request(&self) -> Option<Arc<TurnItem>> {
        match &self.purpose {
            Purpose::Request(item) => Some(item.clone()),
            Purpose::New | Purpose::Again(_) => None,
        }
    }

    pub(super) fn job_is(&self, key: &str) -> bool {
        self.job.as_deref() == Some(key)
    }

    /// Whether the user picks the machine: the agent named none.
    fn picks(&self) -> bool {
        match &self.purpose {
            Purpose::Request(item) => asked(item, &[]) == Asked::Any,
            Purpose::New | Purpose::Again(_) => false,
        }
    }

    /// What is picked, or what the agent's hint points at until something is.
    fn picked(&self, machines: &[Machine]) -> Option<Pick> {
        let Purpose::Request(item) = &self.purpose else {
            return None;
        };
        let hint = || hinted(item, machines).map(|machine| Pick::Machine(machine.into()));
        let alone = machines.is_empty().then_some(Pick::Address);
        self.pick.clone().or_else(hint).or(alone)
    }

    /// `linkRequestTarget`. `machines` are those already linked, none while they are asked for.
    fn goal(&self, machines: Option<&[Machine]>, now: chrono::DateTime<chrono::Utc>) -> Goal {
        let typed = |address: &str, machine: Option<&Named>| {
            let leads_to = typed_origin(address);
            // The server refuses to expect a machine at an address of its own.
            let own = leads_to.as_deref().is_some_and(is_loopback);
            New {
                expected: machine.filter(|_| !own).cloned(),
                urls: leads_to.into_iter().collect(),
                field: Some(address.to_owned()),
                known: false,
            }
        };
        let address = self.address.as_deref();
        let known = machines.unwrap_or_default();
        let again = |machine: &Named| {
            let linked = known.iter().find(|linked| linked.id == machine.id);
            let own = linked.and_then(Machine::address).unwrap_or_default();
            let address = address.unwrap_or(&own);
            let urls = linked.map(Machine::addresses).unwrap_or_default();
            if urls.is_empty() || address != own {
                typed(address, Some(machine))
            } else {
                New {
                    expected: Some(machine.clone()),
                    urls,
                    field: Some(own),
                    known: true,
                }
            }
        };
        let item = match &self.purpose {
            Purpose::New => return Goal::New(typed(address.unwrap_or_default(), None)),
            Purpose::Again(machine) => return Goal::New(again(machine)),
            Purpose::Request(_) if machines.is_none() => return Goal::Loading,
            Purpose::Request(item) => item,
        };
        let machine = match asked(item, known) {
            Asked::Address(address) => {
                return Goal::New(New {
                    expected: None,
                    urls: origin(&address).into_iter().collect(),
                    field: None,
                    known: false,
                });
            }
            Asked::Machine(machine) => machine,
            Asked::Any => match self.picked(known) {
                None => return Goal::Choose,
                Some(Pick::Address) => {
                    return Goal::New(typed(address.unwrap_or_default(), None));
                }
                Some(Pick::Machine(machine)) => machine,
            },
        };
        match known.iter().find(|linked| linked.id == machine.id) {
            Some(linked) if linked.health(now) != Health::Expired => {
                Goal::Existing(machine, linked.access.clone())
            }
            _ => Goal::New(again(&machine)),
        }
    }

    /// Whether nothing is missing for `goal`, nor refused by the server before it is asked.
    fn is_ready(&self, goal: &Goal) -> bool {
        match goal {
            Goal::Loading | Goal::Choose => false,
            Goal::Existing(..) => true,
            Goal::New(new) => {
                !new.urls.is_empty() && new.refused().is_none() && !self.code.trim().is_empty()
            }
        }
    }

    /// Keeps `text` for the next frame to take apart when it is a pairing link, and says whether
    /// it is one. Its code is not to be seen beside its address.
    fn keep_link(&mut self, text: &str) -> bool {
        self.link = pairing_link(text);
        self.link.is_some()
    }
}

impl App {
    /// Opens the dialog that links a machine, or one of the list `again`.
    pub(super) fn link_machine(&mut self, again: Option<Named>) {
        let purpose = again.map_or(Purpose::New, Purpose::Again);
        self.links.dialog = Some(Dialog::Link(Box::new(Form::new(purpose))));
    }

    /// What is open over the window. Drawn before the rest, so that the keys it takes are gone
    /// for what stands behind.
    pub(crate) fn links_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        match self.links.dialog.take() {
            None => {}
            Some(Dialog::Forget(machine)) => {
                let label = &machine.label;
                let title = format!("Forget {label}?");
                let about = format!(
                    "Agents here stop working there, and their session on {label} ends too if it \
                     answers."
                );
                match confirm(ui, screen, &title, &about, "Forget") {
                    None => self.links.dialog = Some(Dialog::Forget(machine)),
                    Some(Said::Go) => self.forget_link(machine),
                    Some(Said::Close) => {}
                }
            }
            Some(Dialog::Link(form)) => self.link_form(ui, screen, form),
        }
    }

    fn link_form(&mut self, ui: &mut Ui, screen: Rect, mut form: Box<Form>) {
        let machines = self.links.machines.as_ref();
        let list = machines.map(|machines| machines.list.as_slice());
        // A list that cannot be had leaves an address to type.
        let coming = self.links.listing != Listing::Here
            && self.connected()
            && self.access.may(pluto_core::access::ACCESS_READ);
        let list = list.or((!coming).then_some(&[][..]));
        let busy = form.job.is_some();
        if form.code_for.is_none() {
            // Those of a dialog that was open before.
            forget_undo(ui.ctx(), Id::new(ADDRESS));
        }
        if !busy {
            take_pasted(ui, &[ADDRESS, CODE], |text| form.keep_link(text));
        }
        let mut goal = form.goal(list, self.now);
        let link = form.link.take();
        if let Some(link) = &link {
            if let Goal::New(New { field: Some(_), .. }) = &goal {
                form.address = Some(link.origin.clone().unwrap_or_default());
                goal = form.goal(list, self.now);
            }
            // The rest of a link typed by hand is its code.
            for field in [ADDRESS, CODE] {
                forget_undo(ui.ctx(), Id::new(field));
            }
            ui.memory_mut(|memory| memory.request_focus(Id::new(CODE)));
        }
        let place = match &goal {
            Goal::New(new) => new.place(),
            _ => String::new(),
        };
        if form.code_for.as_ref() != Some(&place) {
            form.code = Zeroizing::default();
            forget_undo(ui.ctx(), Id::new(CODE));
            form.code_for = Some(place);
        }
        if let (Some(link), Goal::New(new)) = (link, &goal) {
            let there = link.origin.unwrap_or_else(|| "another place".into());
            // Where there is a field, it holds the link's address by now.
            let fits = new.field.is_some() || new.urls.contains(&there);
            form.code = if fits {
                link.code
            } else {
                Zeroizing::default()
            };
            form.failure = (!fits).then(|| {
                let here = new.urls.join(", ");
                format!("This pairing link is for {there}, and the code goes to {here}.")
            });
        }

        let stopped = self.links_stopped();
        let source = self.state.config["environment"]["label"].as_str();
        let source = source.unwrap_or("this environment");
        let (title, about) = words(&form, &goal, source);
        let heading = Heading {
            title: &title,
            about: &about,
            closes: !busy,
        };
        // The click that opened it for an agent's request may be the first of two.
        let read = form.request().is_none_or(|item| {
            let shown = (&item.id, list.is_some());
            request_wait::takes_presses(ui.ctx(), "link-request-dialog", shown)
        });
        let go = Go {
            label: match (&goal, busy) {
                (_, true) => "Linking\u{2026}",
                (Goal::Existing(..), false) => "Use this link",
                _ => "Link",
            },
            enabled: read && !busy && stopped.is_none() && form.is_ready(&goal),
            danger: false,
        };
        let mut entered = false;
        let now = self.now;
        let said = dialog(ui, screen, 480.0, &heading, &go, |ui| {
            if busy {
                ui.disable();
            }
            let first;
            (first, entered) = content(ui, &mut form, &goal, list.unwrap_or_default(), now);
            let failure = form.failure.as_deref().unwrap_or_default();
            // The button waits, and says why.
            let waiting = stopped.filter(|_| !busy).unwrap_or_default();
            say(ui, failure, theme::error_foreground());
            say(ui, waiting, theme::muted_foreground());
            first
        });
        let said = said.or((entered && go.enabled).then_some(Said::Go));
        match said {
            Some(Said::Close) => {}
            Some(Said::Go) => self.send_link(form, goal),
            None => self.links.dialog = Some(Dialog::Link(form)),
        }
    }

    /// Asks for the link. The dialog stays until the answer, which it shows when it is a refusal.
    fn send_link(&mut self, mut form: Box<Form>, goal: Goal) {
        form.failure = None;
        let request = form.request();
        let (label, payload) = match (goal, &request) {
            (Goal::New(new), _) => {
                let known = new.expected.as_ref().map(|machine| machine.label.clone());
                let first = new.urls.first().cloned().unwrap_or_default();
                let target = Target {
                    urls: new.urls,
                    expected: new.expected,
                };
                let payload = match &request {
                    Some(item) => {
                        peer_links::accept_with_link(item, &target, &form.code, form.access)
                    }
                    None => peer_links::link(&target, &form.code, form.access),
                };
                (known.unwrap_or(first), payload)
            }
            (Goal::Existing(machine, _), Some(item)) => {
                let payload = peer_links::accept_with_existing(item, &machine.id);
                (machine.label, payload)
            }
            // Nothing can be asked for: `is_ready` keeps the button off.
            _ => {
                self.links.dialog = Some(Dialog::Link(form));
                return;
            }
        };
        let key = self.links.next_key("link");
        form.job = Some(key.clone());
        let (method, what) = match request {
            Some(item) => (ANSWER_REQUEST, What::Accept(item)),
            None => (LINK, What::Link),
        };
        let code = form.code.clone();
        self.links.dialog = Some(Dialog::Link(form));
        self.links
            .jobs
            .insert(key.clone(), Job { what, label, code });
        self.send_request(key, method, payload);
    }
}

/// The dialog's title, and what the link is for.
fn words(form: &Form, goal: &Goal, source: &str) -> (String, String) {
    let access = match goal {
        Goal::Existing(_, access) => access,
        _ => form.access.key(),
    };
    let gives = if access == Access::ReadOnly.key() {
        "Agents here can then read projects and threads there."
    } else {
        "Agents here can then launch, message and wait on threads there."
    };
    match &form.purpose {
        Purpose::Request(_) => {
            let title = match goal {
                // The same whatever is picked: a dialog under another title is another one, where
                // the keyboard and the scroll bar begin again.
                _ if form.picks() => "Link a machine".into(),
                Goal::Existing(machine, _) => format!("Link {}", machine.label),
                Goal::New(New {
                    expected: Some(machine),
                    ..
                }) => format!("Link {}", machine.label),
                Goal::New(New {
                    urls, field: None, ..
                }) if !urls.is_empty() => format!("Link {}", urls[0]),
                _ => "Link a machine".into(),
            };
            let about = format!(
                "{gives} It can be revoked in that machine's settings, under Authorized clients. \
                 Your answer wakes the agent that asked."
            );
            (title, about)
        }
        Purpose::New => (
            format!("Link {source} to another machine"),
            format!(
                "{gives} It appears in that environment's settings, under Authorized clients, \
                 where it can be revoked."
            ),
        ),
        Purpose::Again(machine) => (
            format!("Link {} again", machine.label),
            "It is linked already. Linking it again renews the link, with the access you pick."
                .into(),
        ),
    }
}

/// What the dialog asks. Returns its first control, and whether Enter was pressed in the code's
/// field.
fn content(
    ui: &mut Ui,
    form: &mut Form,
    goal: &Goal,
    machines: &[Machine],
    now: chrono::DateTime<chrono::Utc>,
) -> (Option<Id>, bool) {
    let muted = theme::muted_foreground();
    let mut first = None;
    if form.picks() && !matches!(goal, Goal::Loading) {
        ui.add_space(16.0);
        first = pick_machine(ui, form, machines, now);
    }
    let new = match goal {
        Goal::Loading => {
            say(ui, "Asking linked machines\u{2026}", muted);
            return (None, false);
        }
        Goal::Choose => return (first, false),
        Goal::Existing(machine, access) => {
            let words = format!(
                "This environment is already linked to {}, with this access: {}. The agent can \
                 use that link as it is; change its access in Settings \u{2192} Connections.",
                machine.label,
                access_label(access)
            );
            say(ui, &words, muted);
            return (first, false);
        }
        Goal::New(new) => new,
    };
    if let Some(held) = &new.field {
        ui.add_space(16.0);
        let hint = "https://box.example.ts.net";
        let mut address = Zeroizing::new(held.clone());
        let shown = field(ui, ADDRESS, "Address", hint, false, &mut address);
        if shown.changed() {
            if form.keep_link(&address) {
                // Typed by hand. This frame, which has the first letter of its code, is not shown.
                ui.ctx().request_discard("a pairing link was typed");
            } else {
                form.address = Some(address.to_string());
            }
        }
        // Filled in already, it leaves the keyboard to the code.
        if form.address.is_some() || held.is_empty() {
            first = first.or(Some(shown.id));
        }
    }
    destination(ui, new);
    ui.add_space(16.0);
    let hint = "From Authorized clients there, or t3 pair";
    let code = field(ui, CODE, "Pairing code", hint, true, &mut form.code);
    forget_typing(ui.ctx(), code.id);
    if code.changed() {
        let typed = form.code.clone();
        form.keep_link(&typed);
    }
    first = first.or(Some(code.id));
    let entered = code.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

    ui.add_space(16.0);
    let rows = Access::ALL.map(|access| Row {
        icon: Some(access_icon(access)),
        title: access.label(),
        about: access.about(),
        warning: access.warning(),
        on: access == form.access,
        enabled: true,
    });
    let drawn = radio_rows(ui, "What agents here may do there", &rows);
    if let Some(index) = drawn.chosen {
        form.access = Access::ALL[index];
    }
    if let Purpose::Request(item) = &form.purpose
        && let Some(wanted) = filled(item, "requestedAccess")
    {
        let words = format!("The agent asks for: {}.", access_label(wanted));
        say(ui, &words, theme::foreground());
    }
    say(
        ui,
        "An agent never gets more access there than its own mode here. Below full access, it can \
         change only threads this link started, not that machine's own threads, projects or \
         settings.",
        muted,
    );
    (first, entered)
}

/// The machines already linked, and another one by its address.
fn pick_machine(
    ui: &mut Ui,
    form: &mut Form,
    machines: &[Machine],
    now: chrono::DateTime<chrono::Utc>,
) -> Option<Id> {
    let picked = form.picked(machines);
    let abouts: Vec<_> = machines
        .iter()
        .map(|machine| {
            let access = access_label(&machine.access);
            format!("{access} \u{b7} {}", machine.health(now).text())
        })
        .collect();
    let is_picked = |id: &str| matches!(&picked, Some(Pick::Machine(named)) if named.id == id);
    let mut rows: Vec<_> = machines
        .iter()
        .zip(&abouts)
        .map(|(machine, about)| Row {
            icon: Some("server"),
            title: &machine.label,
            about,
            warning: None,
            on: is_picked(&machine.id),
            enabled: true,
        })
        .collect();
    rows.push(Row {
        icon: Some("link"),
        title: "Another address\u{2026}",
        about: "A machine that is not linked yet.",
        warning: None,
        on: picked == Some(Pick::Address),
        enabled: true,
    });
    let drawn = radio_rows(ui, "Machine", &rows);
    if let Some(index) = drawn.chosen {
        let machine = machines.get(index);
        let pick = machine.map_or(Pick::Address, |machine| Pick::Machine(machine.into()));
        if picked.as_ref() != Some(&pick) {
            // The address typed was another machine's.
            form.address = None;
        }
        form.pick = Some(pick);
    }
    drawn.first
}

/// Where the code goes, and what is not known of who answers there.
fn destination(ui: &mut Ui, new: &New) {
    let (muted, amber) = (theme::muted_foreground(), theme::warning_foreground());
    if new.urls.is_empty() {
        let words = match &new.field {
            None => "The agent's address leads nowhere: this request can only be declined.",
            Some(typed) if typed.trim().is_empty() => "",
            Some(_) => "Enter an address that begins with https:// or http://.",
        };
        say(ui, words, theme::error_foreground());
        return;
    }
    if let Some(refused) = new.refused() {
        let words = format!(
            "{refused} is plain http, which would send the link's credentials unencrypted. Use \
             its https address, or its Tailscale address."
        );
        say(ui, &words, theme::error_foreground());
        return;
    }
    say(
        ui,
        &format!("The code goes to {}", new.urls.join(", ")),
        muted,
    );
    if !new.known {
        say(
            ui,
            "Check this address. Pluto cannot confirm that it is one of your machines, and the \
             pairing code you paste is sent there.",
            amber,
        );
    }
}

/// `accessConfig`'s icons.
fn access_icon(access: Access) -> &'static str {
    match access {
        Access::ReadOnly => "eye",
        Access::Supervised => "lock",
        Access::AcceptEdits => "pencil",
        Access::Auto => "shield",
        Access::Full => "lock-open",
    }
}

/// A text field under its name.
fn field(
    ui: &mut Ui,
    id: &str,
    name: &str,
    hint: &str,
    secret: bool,
    text: &mut String,
) -> Response {
    let width = ui.available_width();
    let (title, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let line = Rect::from_min_size(title.min, Vec2::new(width, 16.0));
    let medium = font(12.0, Weight::Medium);
    widgets::text_in(ui, line, name, medium, theme::foreground());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let edge = Stroke::new(1.0, theme::input());
    let fill = theme::control_surface();
    ui.painter()
        .rect(rect, CornerRadius::same(10), fill, edge, StrokeKind::Inside);
    let inner = rect.shrink2(Vec2::new(11.0, 1.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let regular = font(14.0, Weight::Regular);
    let response = child.add(
        egui::TextEdit::singleline(text)
            .id(Id::new(id))
            .password(secret)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(regular.clone())
            .text_color(theme::foreground())
            .vertical_align(egui::Align::Center)
            .desired_width(inner.width())
            .min_size(Vec2::new(0.0, inner.height())),
    );
    if text.is_empty() {
        let muted = theme::muted_foreground();
        widgets::text_in(ui, inner, hint, regular, muted);
    }
    // A screen reader hears the words above the field.
    let named = |node: &mut egui::accesskit::Node| node.set_label(name);
    ui.ctx().accesskit_node_builder(response.id, named);
    show_focus(ui, &response, rect, 10);
    response
}
